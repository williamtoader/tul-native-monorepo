use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};

use super::{path_to_uri, uri_to_path, LspKind, LspNotification};

/// Write one JSON-RPC message framed with `Content-Length`.
pub fn write_lsp_message<W: Write>(writer: &mut W, msg: &Value) -> std::io::Result<()> {
    let body = serde_json::to_vec(msg)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    write!(writer, "Content-Length: {}\r\n\r\n", body.len())?;
    writer.write_all(&body)?;
    writer.flush()
}

pub const MAX_LSP_HEADER_LINE_BYTES: usize = 8 * 1024;
pub const MAX_LSP_HEADERS: usize = 32;
pub const MAX_LSP_CONTENT_LENGTH: usize = 16 * 1024 * 1024;

fn read_bounded_line<R: BufRead>(
    reader: &mut R,
    out: &mut String,
    max_bytes: usize,
) -> std::io::Result<usize> {
    out.clear();
    let mut buf = Vec::new();
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            break;
        }
        if let Some(pos) = available.iter().position(|&b| b == b'\n') {
            let take = pos + 1;
            if buf.len() + take > max_bytes {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "LSP header line exceeds 8 KiB limit",
                ));
            }
            buf.extend_from_slice(&available[..take]);
            reader.consume(take);
            break;
        } else {
            let take = available.len();
            if buf.len() + take > max_bytes {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "LSP header line exceeds 8 KiB limit",
                ));
            }
            buf.extend_from_slice(available);
            reader.consume(take);
        }
    }
    let s = std::str::from_utf8(&buf)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    out.push_str(s);
    Ok(buf.len())
}

/// Read one `Content-Length`-framed JSON-RPC message. Returns `Ok(None)` on EOF.
pub fn read_lsp_message<R: BufRead>(reader: &mut R) -> std::io::Result<Option<Value>> {
    let mut content_length: Option<usize> = None;
    let mut line = String::new();
    let mut header_count = 0usize;
    loop {
        let n = read_bounded_line(reader, &mut line, MAX_LSP_HEADER_LINE_BYTES)?;
        if n == 0 {
            return Ok(None);
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        header_count += 1;
        if header_count > MAX_LSP_HEADERS {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "LSP header count exceeds limit",
            ));
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                if let Ok(len) = v.trim().parse::<usize>() {
                    if len > MAX_LSP_CONTENT_LENGTH {
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::InvalidData,
                            format!("LSP Content-Length {len} exceeds 16 MiB limit"),
                        ));
                    }
                    content_length = Some(len);
                }
            }
        }
    }
    let len = content_length.ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::InvalidData, "missing Content-Length header")
    })?;
    let mut buf = vec![0u8; len];
    reader.read_exact(&mut buf)?;
    let val: Value = serde_json::from_slice(&buf)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    Ok(Some(val))
}

type PendingMap = Arc<Mutex<HashMap<u64, mpsc::SyncSender<Result<Value, String>>>>>;

pub struct LspClient {
    kind: LspKind,
    server_name: String,
    child: Mutex<Option<Child>>,
    next_id: AtomicU64,
    out_tx: mpsc::Sender<Value>,
    pending: PendingMap,
}

impl LspClient {
    pub fn spawn(
        kind: LspKind,
        server_name: String,
        bin: &Path,
        args: &[String],
        cwd: &Path,
        notif_tx: async_channel::Sender<LspNotification>,
    ) -> Result<Arc<Self>, String> {
        let mut child = Command::new(bin)
            .args(args)
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Failed to spawn {}: {e}", bin.display()))?;

        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| "Missing LSP stdin pipe".to_string())?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "Missing LSP stdout pipe".to_string())?;
        let stderr_tail = Arc::new(Mutex::new(String::new()));
        if let Some(stderr) = child.stderr.take() {
            let tail_buf = Arc::clone(&stderr_tail);
            std::thread::Builder::new()
                .name(format!("lsp-stderr-{}", kind.label()))
                .spawn(move || {
                    let mut reader = BufReader::new(stderr);
                    let mut line = String::new();
                    while let Ok(n) = reader.read_line(&mut line) {
                        if n == 0 {
                            break;
                        }
                        let mut guard = tail_buf.lock().unwrap_or_else(|e| e.into_inner());
                        guard.push_str(&line);
                        if guard.len() > 4096 {
                            let trim_at = guard.len() - 4096;
                            let mut idx = trim_at;
                            while !guard.is_char_boundary(idx) && idx < guard.len() {
                                idx += 1;
                            }
                            guard.drain(..idx);
                        }
                        line.clear();
                    }
                })
                .ok();
        }

        let (out_tx, out_rx) = mpsc::channel::<Value>();
        let pending: PendingMap = Arc::new(Mutex::new(HashMap::new()));

        std::thread::Builder::new()
            .name(format!("lsp-writer-{}", kind.label()))
            .spawn(move || {
                let mut writer = std::io::BufWriter::new(stdin);
                while let Ok(msg) = out_rx.recv() {
                    if write_lsp_message(&mut writer, &msg).is_err() {
                        break;
                    }
                }
            })
            .map_err(|e| format!("Failed to spawn LSP writer thread: {e}"))?;

        let pending_reader = Arc::clone(&pending);
        let out_tx_reader = out_tx.clone();
        let stderr_reader = Arc::clone(&stderr_tail);
        std::thread::Builder::new()
            .name(format!("lsp-reader-{}", kind.label()))
            .spawn(move || {
                let mut reader = BufReader::new(stdout);
                while let Ok(Some(msg)) = read_lsp_message(&mut reader) {
                    let raw_id = msg.get("id").filter(|v| !v.is_null()).cloned();
                    let method = msg.get("method").and_then(|v| v.as_str());

                    match (raw_id, method) {
                        (Some(id_val), None) => {
                            if let Some(id) = id_val.as_u64() {
                                if let Some(tx) = pending_reader.lock().unwrap_or_else(|e| e.into_inner()).remove(&id) {
                                    if let Some(err) = msg.get("error") {
                                        let _ = tx.send(Err(err.to_string()));
                                    } else {
                                        let res = msg.get("result").cloned().unwrap_or(Value::Null);
                                        let _ = tx.send(Ok(res));
                                    }
                                }
                            }
                        }
                        (Some(id_val), Some(req_method)) => {
                            // Reply to server->client requests (workspace/configuration, etc.).
                            let result = if req_method == "workspace/configuration" {
                                let count = msg
                                    .get("params")
                                    .and_then(|p| p.get("items"))
                                    .and_then(|i| i.as_array())
                                    .map_or(0, Vec::len);
                                Value::Array(vec![Value::Null; count])
                            } else {
                                Value::Null
                            };
                            let reply = json!({
                                "jsonrpc": "2.0",
                                "id": id_val,
                                "result": result,
                            });
                            let _ = out_tx_reader.send(reply);
                        }
                        (None, Some("textDocument/publishDiagnostics")) => {
                            if let Some(params) = msg.get("params") {
                                if let Ok(diag_params) =
                                    serde_json::from_value::<lsp_types::PublishDiagnosticsParams>(
                                        params.clone(),
                                    )
                                {
                                    if let Some(path) = uri_to_path(&diag_params.uri) {
                                        let _ = notif_tx.send_blocking(
                                            LspNotification::Diagnostics {
                                                path,
                                                diagnostics: diag_params.diagnostics,
                                            },
                                        );
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
                let stderr_msg = stderr_reader.lock().unwrap_or_else(|e| e.into_inner()).trim().to_string();
                let close_err = if stderr_msg.is_empty() {
                    "LSP server closed stdout".to_string()
                } else {
                    format!("LSP server closed stdout: {stderr_msg}")
                };
                let mut map = pending_reader.lock().unwrap_or_else(|e| e.into_inner());
                for (_, tx) in map.drain() {
                    let _ = tx.send(Err(close_err.clone()));
                }
            })
            .map_err(|e| format!("Failed to spawn LSP reader thread: {e}"))?;

        Ok(Arc::new(Self {
            kind,
            server_name,
            child: Mutex::new(Some(child)),
            next_id: AtomicU64::new(1),
            out_tx,
            pending,
        }))
    }

    pub fn server_name(&self) -> &str {
        &self.server_name
    }

    pub fn kind(&self) -> LspKind {
        self.kind.clone()
    }

    pub fn request(&self, method: &str, params: Value, timeout: Duration) -> Result<Value, String> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = mpsc::sync_channel(1);
        self.pending.lock().unwrap_or_else(|e| e.into_inner()).insert(id, tx);

        let payload = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        if self.out_tx.send(payload).is_err() {
            self.pending.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
            return Err("LSP writer channel closed".to_string());
        }

        match rx.recv_timeout(timeout) {
            Ok(res) => res,
            Err(_) => {
                self.pending.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
                Err(format!("LSP request `{method}` timed out"))
            }
        }
    }

    pub fn notify(&self, method: &str, params: Value) -> Result<(), String> {
        let payload = json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params,
        });
        self.out_tx
            .send(payload)
            .map_err(|_| "LSP writer channel closed".to_string())
    }

    pub fn initialize(&self, root_path: &Path) -> Result<(), String> {
        let root_uri = path_to_uri(root_path).map_err(|e| e.to_string())?;
        let folder_name = root_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("workspace")
            .to_string();

        let params = json!({
            "processId": std::process::id(),
            "rootUri": root_uri,
            "workspaceFolders": [{
                "uri": root_uri,
                "name": folder_name,
            }],
            "capabilities": {
                "textDocument": {
                    "synchronization": {
                        "dynamicRegistration": false,
                        "willSave": false,
                        "willSaveWaitUntil": false,
                        "didSave": true
                    },
                    "completion": {
                        "completionItem": {
                            "snippetSupport": false,
                            "insertReplaceSupport": true,
                            "documentationFormat": ["markdown", "plaintext"]
                        }
                    },
                    "hover": {
                        "contentFormat": ["markdown", "plaintext"]
                    },
                    "definition": {
                        "linkSupport": true
                    },
                    "publishDiagnostics": {
                        "relatedInformation": true
                    }
                },
                "workspace": {
                    "workspaceFolders": true
                }
            }
        });

        let _ = self.request("initialize", params, Duration::from_secs(20))?;
        self.notify("initialized", json!({}))?;
        Ok(())
    }

    pub fn shutdown(&self) {
        let _ = self.request("shutdown", Value::Null, Duration::from_millis(500));
        let _ = self.notify("exit", Value::Null);
        if let Some(mut child) = self.child.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    pub fn inlay_hints(
        &self,
        uri: &str,
        start_line: u32,
        end_line: u32,
    ) -> Result<Vec<LspInlayHint>, String> {
        let params = serde_json::json!({
            "textDocument": { "uri": uri },
            "range": {
                "start": { "line": start_line, "character": 0 },
                "end": { "line": end_line, "character": 0 }
            }
        });
        let val = self.request("textDocument/inlayHint", params, Duration::from_millis(800))?;
        Ok(serde_json::from_value(val).unwrap_or_default())
    }

    pub fn code_actions(
        &self,
        uri: &str,
        start_line: u32,
        end_line: u32,
    ) -> Result<Vec<LspCodeAction>, String> {
        let params = serde_json::json!({
            "textDocument": { "uri": uri },
            "range": {
                "start": { "line": start_line, "character": 0 },
                "end": { "line": end_line, "character": 0 }
            },
            "context": { "diagnostics": [] }
        });
        let val = self.request("textDocument/codeAction", params, Duration::from_millis(800))?;
        Ok(serde_json::from_value(val).unwrap_or_default())
    }
}

#[derive(Clone, Debug, Default, serde::Deserialize)]
pub struct LspInlayHint {
    pub position: LspPos,
    #[serde(default)]
    pub label: Value,
}

#[derive(Clone, Debug, Default, serde::Deserialize)]
pub struct LspPos {
    pub line: u32,
    pub character: u32,
}

#[derive(Clone, Debug, Default, serde::Deserialize)]
pub struct LspRange {
    pub start: LspPos,
    pub end: LspPos,
}

#[derive(Clone, Debug, Default, serde::Deserialize)]
pub struct LspTextEdit {
    pub range: LspRange,
    #[serde(rename = "newText", default)]
    pub new_text: String,
}

#[derive(Clone, Debug, Default, serde::Deserialize)]
pub struct LspCodeAction {
    pub title: String,
    #[serde(default)]
    pub kind: Option<String>,
}

pub fn apply_text_edits(source: &str, edits: &[LspTextEdit]) -> String {
    let mut lines: Vec<String> = source.lines().map(ToString::to_string).collect();
    let mut sorted = edits.to_vec();
    sorted.sort_by(|a, b| {
        b.range
            .start
            .line
            .cmp(&a.range.start.line)
            .then(b.range.start.character.cmp(&a.range.start.character))
    });
    for ed in sorted {
        let sl = ed.range.start.line as usize;
        let el = (ed.range.end.line as usize).min(lines.len().saturating_sub(1));
        if sl < lines.len() && sl == el {
            let line = &lines[sl];
            let sc = (ed.range.start.character as usize).min(line.len());
            let ec = (ed.range.end.character as usize).min(line.len());
            let mut updated = String::new();
            updated.push_str(&line[..sc]);
            updated.push_str(&ed.new_text);
            updated.push_str(&line[ec..]);
            lines[sl] = updated;
        }
    }
    lines.join("\n")
}

impl Drop for LspClient {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn read_lsp_message_rejects_oversized_content_length() {
        let raw = b"Content-Length: 999999999\r\n\r\n{}";
        let mut cursor = Cursor::new(raw);
        let err = read_lsp_message(&mut cursor).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
    }

    #[test]
    fn lsp_message_roundtrip_and_eof() {
        let mut buf = Vec::new();
        let msg = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize"});
        write_lsp_message(&mut buf, &msg).unwrap();
        let mut cursor = Cursor::new(buf);
        let decoded = read_lsp_message(&mut cursor).unwrap().unwrap();
        assert_eq!(decoded, msg);
        assert!(read_lsp_message(&mut cursor).unwrap().is_none());
    }

    #[test]
    fn read_lsp_message_rejects_oversized_header_line() {
        let long_line = format!("X-Pad: {}\r\n\r\n", "a".repeat(MAX_LSP_HEADER_LINE_BYTES + 16));
        let mut cursor = Cursor::new(long_line.into_bytes());
        let err = read_lsp_message(&mut cursor).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
    }

    #[test]
    fn read_lsp_message_rejects_excessive_header_count() {
        let mut raw = String::new();
        for i in 0..=MAX_LSP_HEADERS {
            raw.push_str(&format!("X-H-{i}: 1\r\n"));
        }
        raw.push_str("\r\n");
        let mut cursor = Cursor::new(raw.into_bytes());
        let err = read_lsp_message(&mut cursor).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
    }
}
