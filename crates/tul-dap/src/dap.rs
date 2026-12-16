use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use serde_json::{json, Value};

const MAX_DAP_TRACE: usize = 200;

#[derive(Clone, Debug, Serialize)]
pub struct DapTraceEntry {
    pub timestamp_ms: u64,
    pub direction: &'static str,
    pub kind: String,
    pub seq: Option<u64>,
    pub ok: Option<bool>,
    pub payload: Value,
}

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

fn record_trace(trace: &Mutex<VecDeque<DapTraceEntry>>, entry: DapTraceEntry) {
    if let Ok(mut buf) = trace.lock() {
        buf.push_back(entry);
        while buf.len() > MAX_DAP_TRACE {
            buf.pop_front();
        }
    }
}

fn find_in_path(bin: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(bin);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

pub fn discover_lldb_dap() -> Option<PathBuf> {
    for name in ["lldb-dap", "lldb-vscode", "codelldb"] {
        if let Some(p) = find_in_path(name) {
            return Some(p);
        }
    }
    let known = [
        "/Applications/Xcode.app/Contents/Developer/usr/bin/lldb-dap",
        "/Library/Developer/CommandLineTools/usr/bin/lldb-dap",
        "/opt/homebrew/opt/llvm/bin/lldb-dap",
        "/usr/local/opt/llvm/bin/lldb-dap",
    ];
    for path in known {
        let p = PathBuf::from(path);
        if p.is_file() {
            return Some(p);
        }
    }
    if let Ok(out) = Command::new("xcrun").args(["--find", "lldb-dap"]).output() {
        if out.status.success() {
            let p = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

pub fn write_dap_message<W: Write>(writer: &mut W, msg: &Value) -> std::io::Result<()> {
    let body = serde_json::to_vec(msg)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    write!(writer, "Content-Length: {}\r\n\r\n", body.len())?;
    writer.write_all(&body)?;
    writer.flush()
}

pub const MAX_DAP_HEADER_LINE_BYTES: usize = 8 * 1024;
pub const MAX_DAP_HEADERS: usize = 32;
pub const MAX_DAP_CONTENT_LENGTH: usize = 16 * 1024 * 1024;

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
                    "DAP header line exceeds 8 KiB limit",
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
                    "DAP header line exceeds 8 KiB limit",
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

pub fn read_dap_message<R: BufRead>(reader: &mut R) -> std::io::Result<Option<Value>> {
    let mut content_length: Option<usize> = None;
    let mut line = String::new();
    let mut header_count = 0usize;
    loop {
        let n = read_bounded_line(reader, &mut line, MAX_DAP_HEADER_LINE_BYTES)?;
        if n == 0 {
            return Ok(None);
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        header_count += 1;
        if header_count > MAX_DAP_HEADERS {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "DAP header count exceeds limit",
            ));
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                if let Ok(len) = v.trim().parse::<usize>() {
                    if len > MAX_DAP_CONTENT_LENGTH {
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::InvalidData,
                            format!("DAP Content-Length {len} exceeds 16 MiB limit"),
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

pub struct DapClient {
    child: Mutex<Option<Child>>,
    next_seq: AtomicU64,
    out_tx: mpsc::Sender<Value>,
    pending: PendingMap,
    trace: Arc<Mutex<VecDeque<DapTraceEntry>>>,
}

impl DapClient {
    pub fn spawn(
        adapter_path: &Path,
        cwd: &Path,
        event_tx: async_channel::Sender<Value>,
    ) -> Result<Arc<Self>, String> {
        Self::spawn_with_args(adapter_path, &[], cwd, event_tx)
    }

    pub fn spawn_with_args(
        adapter_path: &Path,
        adapter_args: &[String],
        cwd: &Path,
        event_tx: async_channel::Sender<Value>,
    ) -> Result<Arc<Self>, String> {
        let mut child = Command::new(adapter_path)
            .args(adapter_args)
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Failed to spawn {}: {e}", adapter_path.display()))?;

        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| "Missing DAP stdin".to_string())?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "Missing DAP stdout".to_string())?;
        let stderr = child.stderr.take();
        Self::from_transport(child, stdout, stdin, stderr, event_tx)
    }

    pub fn spawn_tcp_client_addr(
        adapter_path: &Path,
        adapter_args: &[String],
        cwd: &Path,
        event_tx: async_channel::Sender<Value>,
    ) -> Result<Arc<Self>, String> {
        let listener = std::net::TcpListener::bind("127.0.0.1:0")
            .map_err(|e| format!("Failed to bind DAP TCP listener: {e}"))?;
        let addr = listener
            .local_addr()
            .map_err(|e| format!("Failed to read DAP listener addr: {e}"))?;
        listener
            .set_nonblocking(true)
            .map_err(|e| format!("Failed setting nonblocking DAP listener: {e}"))?;

        let mut child = Command::new(adapter_path)
            .args(adapter_args)
            .arg("--client-addr")
            .arg(addr.to_string())
            .current_dir(cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Failed to spawn {}: {e}", adapter_path.display()))?;

        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        let stream = loop {
            match listener.accept() {
                Ok((stream, _)) => break stream,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    if let Ok(Some(status)) = child.try_wait() {
                        return Err(format!(
                            "{} exited early with status {status} before connecting to DAP listener",
                            adapter_path.display()
                        ));
                    }
                    if std::time::Instant::now() >= deadline {
                        let _ = child.kill();
                        return Err(format!(
                            "Timed out waiting for {} to connect to DAP listener at {addr}",
                            adapter_path.display()
                        ));
                    }
                    std::thread::sleep(Duration::from_millis(15));
                }
                Err(e) => {
                    let _ = child.kill();
                    return Err(format!("DAP TCP accept failed: {e}"));
                }
            }
        };

        stream
            .set_nonblocking(false)
            .map_err(|e| format!("Failed configuring DAP TCP stream: {e}"))?;
        let stream_writer = stream
            .try_clone()
            .map_err(|e| format!("Failed cloning DAP TCP stream: {e}"))?;
        let stderr = child.stderr.take();
        Self::from_transport(child, stream, stream_writer, stderr, event_tx)
    }

    fn from_transport<R: Read + Send + 'static, W: Write + Send + 'static>(
        child: Child,
        reader_stream: R,
        writer_stream: W,
        stderr: Option<std::process::ChildStderr>,
        event_tx: async_channel::Sender<Value>,
    ) -> Result<Arc<Self>, String> {
        let (out_tx, out_rx) = mpsc::channel::<Value>();
        let pending: PendingMap = Arc::new(Mutex::new(HashMap::new()));
        let trace: Arc<Mutex<VecDeque<DapTraceEntry>>> =
            Arc::new(Mutex::new(VecDeque::with_capacity(MAX_DAP_TRACE)));

        std::thread::Builder::new()
            .name("dap-writer".to_string())
            .spawn(move || {
                let mut writer = std::io::BufWriter::new(writer_stream);
                while let Ok(msg) = out_rx.recv() {
                    if write_dap_message(&mut writer, &msg).is_err() {
                        break;
                    }
                }
            })
            .map_err(|e| format!("Failed to spawn DAP writer: {e}"))?;

        if let Some(stderr) = stderr {
            let err_event_tx = event_tx.clone();
            std::thread::Builder::new()
                .name("dap-stderr".to_string())
                .spawn(move || {
                    let mut reader = BufReader::new(stderr);
                    let mut line = String::new();
                    while let Ok(n) = reader.read_line(&mut line) {
                        if n == 0 {
                            break;
                        }
                        let trimmed = line.trim_end();
                        if !trimmed.is_empty() {
                            let _ = err_event_tx.send_blocking(json!({
                                "type": "event",
                                "event": "output",
                                "body": {
                                    "category": "stderr",
                                    "output": format!("{trimmed}\n")
                                }
                            }));
                        }
                        line.clear();
                    }
                })
                .ok();
        }

        let pending_reader = Arc::clone(&pending);
        let trace_reader = Arc::clone(&trace);
        std::thread::Builder::new()
            .name("dap-reader".to_string())
            .spawn(move || {
                let mut reader = BufReader::new(reader_stream);
                while let Ok(Some(msg)) = read_dap_message(&mut reader) {
                    let msg_type = msg.get("type").and_then(|v| v.as_str()).unwrap_or("");
                    match msg_type {
                        "response" => {
                            let req_seq_opt = msg.get("request_seq").and_then(|v| v.as_u64());
                            let success =
                                msg.get("success").and_then(|v| v.as_bool()).unwrap_or(false);
                            let cmd = msg
                                .get("command")
                                .and_then(|v| v.as_str())
                                .unwrap_or("response")
                                .to_string();
                            let payload = if success {
                                msg.get("body").cloned().unwrap_or(Value::Null)
                            } else {
                                json!({
                                    "message": msg.get("message").and_then(|v| v.as_str()).unwrap_or("DAP request failed")
                                })
                            };
                            record_trace(
                                &trace_reader,
                                DapTraceEntry {
                                    timestamp_ms: now_epoch_ms(),
                                    direction: "res",
                                    kind: cmd,
                                    seq: req_seq_opt,
                                    ok: Some(success),
                                    payload: payload.clone(),
                                },
                            );
                            if let Some(req_seq) = req_seq_opt {
                                if let Some(tx) = pending_reader.lock().unwrap_or_else(|e| e.into_inner()).remove(&req_seq) {
                                    if success {
                                        let _ = tx.send(Ok(payload));
                                    } else {
                                        let err_msg = msg
                                            .get("message")
                                            .and_then(|v| v.as_str())
                                            .unwrap_or("DAP request failed")
                                            .to_string();
                                        let _ = tx.send(Err(err_msg));
                                    }
                                }
                            }
                        }
                        "event" => {
                            let ev_name = msg
                                .get("event")
                                .and_then(|v| v.as_str())
                                .unwrap_or("event")
                                .to_string();
                            let seq = msg.get("seq").and_then(|v| v.as_u64());
                            let body = msg.get("body").cloned().unwrap_or(Value::Null);
                            record_trace(
                                &trace_reader,
                                DapTraceEntry {
                                    timestamp_ms: now_epoch_ms(),
                                    direction: "event",
                                    kind: ev_name,
                                    seq,
                                    ok: None,
                                    payload: body,
                                },
                            );
                            let _ = event_tx.send_blocking(msg);
                        }
                        _ => {}
                    }
                }
                let mut map = pending_reader.lock().unwrap_or_else(|e| e.into_inner());
                for (_, tx) in map.drain() {
                    let _ = tx.send(Err("DAP adapter exited".to_string()));
                }
                let _ = event_tx.send_blocking(json!({
                    "type": "event",
                    "event": "terminated"
                }));
            })
            .map_err(|e| format!("Failed to spawn DAP reader: {e}"))?;

        Ok(Arc::new(Self {
            child: Mutex::new(Some(child)),
            next_seq: AtomicU64::new(1),
            out_tx,
            pending,
            trace,
        }))
    }

    pub fn trace_entries(&self) -> Vec<DapTraceEntry> {
        self.trace
            .lock()
            .map(|buf| buf.iter().cloned().collect())
            .unwrap_or_default()
    }

    pub fn request(&self, command: &str, arguments: Value, timeout: Duration) -> Result<Value, String> {
        let seq = self.next_seq.fetch_add(1, Ordering::Relaxed);
        record_trace(
            &self.trace,
            DapTraceEntry {
                timestamp_ms: now_epoch_ms(),
                direction: "req",
                kind: command.to_string(),
                seq: Some(seq),
                ok: None,
                payload: arguments.clone(),
            },
        );
        let (tx, rx) = mpsc::sync_channel(1);
        self.pending.lock().unwrap_or_else(|e| e.into_inner()).insert(seq, tx);

        let mut payload = json!({
            "seq": seq,
            "type": "request",
            "command": command,
        });
        if !arguments.is_null() {
            payload["arguments"] = arguments;
        }
        if self.out_tx.send(payload).is_err() {
            self.pending.lock().unwrap_or_else(|e| e.into_inner()).remove(&seq);
            return Err("DAP writer channel closed".to_string());
        }

        match rx.recv_timeout(timeout) {
            Ok(res) => res,
            Err(_) => {
                self.pending.lock().unwrap_or_else(|e| e.into_inner()).remove(&seq);
                Err(format!("DAP `{command}` timed out"))
            }
        }
    }

    pub fn kill(&self) {
        if let Some(mut child) = self.child.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for DapClient {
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
    fn read_dap_message_rejects_oversized_content_length() {
        let raw = b"Content-Length: 999999999\r\n\r\n{}";
        let mut cursor = Cursor::new(raw);
        let err = read_dap_message(&mut cursor).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
    }

    #[test]
    fn dap_message_roundtrip_and_eof() {
        let mut buf = Vec::new();
        let msg = json!({"seq": 1, "type": "request", "command": "threads"});
        write_dap_message(&mut buf, &msg).unwrap();
        let mut cursor = Cursor::new(buf);
        let decoded = read_dap_message(&mut cursor).unwrap().unwrap();
        assert_eq!(decoded, msg);
        assert!(read_dap_message(&mut cursor).unwrap().is_none());
    }

    #[test]
    fn read_dap_message_rejects_oversized_header_line() {
        let long_line = format!("X-Pad: {}\r\n\r\n", "a".repeat(MAX_DAP_HEADER_LINE_BYTES + 16));
        let mut cursor = Cursor::new(long_line.into_bytes());
        let err = read_dap_message(&mut cursor).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
    }

    #[test]
    fn read_dap_message_rejects_excessive_header_count() {
        let mut raw = String::new();
        for i in 0..=MAX_DAP_HEADERS {
            raw.push_str(&format!("X-H-{i}: 1\r\n"));
        }
        raw.push_str("\r\n");
        let mut cursor = Cursor::new(raw.into_bytes());
        let err = read_dap_message(&mut cursor).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
    }
}
