use std::collections::{BTreeMap, VecDeque};
use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tul_plugin_abi::{PluginManifest, SettingKind, ToolSpawnRequest, UiEvent, UiNode};

use crate::{save_kv_to_disk, HostState, MAX_KV_BYTES};

pub const MAX_DEBUG_TRACE_ENTRIES: usize = 500;
const MAX_SUMMARY_CHARS: usize = 256;

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn truncate_summary(raw: &str) -> String {
    if raw.chars().count() <= MAX_SUMMARY_CHARS {
        raw.to_string()
    } else {
        let mut s: String = raw.chars().take(MAX_SUMMARY_CHARS).collect();
        s.push('…');
        s
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TraceKind {
    ExportCall,
    HostImport,
    Trap,
    Lifecycle,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostCallTrace {
    pub seq: u64,
    pub timestamp_ms: u64,
    pub kind: TraceKind,
    pub name: String,
    pub summary: String,
    pub result_code: i32,
    pub fuel_used: u64,
    pub duration_us: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginFuelStats {
    pub total_calls: u64,
    pub total_fuel_used: u64,
    pub last_call_fuel: u64,
    pub peak_call_fuel: u64,
    pub total_traps: u64,
}

#[derive(Clone, Debug, Default)]
pub struct PluginDebugState {
    pub debug_enabled: bool,
    pub break_on_host_error: bool,
    pub record_events: bool,
    pub next_seq: u64,
    pub traces: VecDeque<HostCallTrace>,
    pub recorded_events: Vec<UiEvent>,
    pub last_ui_tree: Option<UiNode>,
    pub last_error: Option<String>,
    pub paused_on_error: Option<HostCallTrace>,
    pub fuel_stats: PluginFuelStats,
}

impl PluginDebugState {
    pub fn record_trace(
        &mut self,
        kind: TraceKind,
        name: impl Into<String>,
        summary: impl AsRef<str>,
        result_code: i32,
        fuel_used: u64,
        duration_us: u64,
    ) {
        if !self.debug_enabled && !matches!(kind, TraceKind::Trap) {
            return;
        }
        self.next_seq += 1;
        let entry = HostCallTrace {
            seq: self.next_seq,
            timestamp_ms: now_ms(),
            kind,
            name: name.into(),
            summary: truncate_summary(summary.as_ref()),
            result_code,
            fuel_used,
            duration_us,
        };
        if matches!(kind, TraceKind::HostImport) && result_code < 0 && self.break_on_host_error {
            self.paused_on_error = Some(entry.clone());
        }
        if self.traces.len() >= MAX_DEBUG_TRACE_ENTRIES {
            self.traces.pop_front();
        }
        self.traces.push_back(entry);
    }

    pub fn record_export_fuel(&mut self, fuel_used: u64, trapped: bool) {
        self.fuel_stats.total_calls += 1;
        self.fuel_stats.total_fuel_used = self.fuel_stats.total_fuel_used.saturating_add(fuel_used);
        self.fuel_stats.last_call_fuel = fuel_used;
        if fuel_used > self.fuel_stats.peak_call_fuel {
            self.fuel_stats.peak_call_fuel = fuel_used;
        }
        if trapped {
            self.fuel_stats.total_traps += 1;
        }
    }

    pub fn clear_traces(&mut self) {
        self.traces.clear();
        self.paused_on_error = None;
    }

    pub fn snapshot_from(&self, state: &HostState) -> PluginDebugSnapshot {
        let mut settings_view = BTreeMap::new();
        for (k, v) in &state.settings {
            let is_secret = state
                .manifest
                .settings
                .iter()
                .any(|s| s.key == *k && matches!(s.kind, SettingKind::Secret));
            if is_secret {
                settings_view.insert(k.clone(), Value::String("***REDACTED***".into()));
            } else {
                settings_view.insert(k.clone(), v.clone());
            }
        }
        let kv_view: BTreeMap<String, String> = state
            .kv
            .iter()
            .map(|(k, v)| {
                let text = match std::str::from_utf8(v) {
                    Ok(s) => truncate_summary(s),
                    Err(_) => format!("<{} binary bytes>", v.len()),
                };
                (k.clone(), text)
            })
            .collect();

        PluginDebugSnapshot {
            manifest: state.manifest.clone(),
            debug_enabled: self.debug_enabled,
            break_on_host_error: self.break_on_host_error,
            record_events: self.record_events,
            kv: kv_view,
            settings: settings_view,
            logs: state.logs.iter().rev().take(100).rev().cloned().collect(),
            last_ui_tree: self.last_ui_tree.clone(),
            last_error: self.last_error.clone(),
            paused_on_error: self.paused_on_error.clone(),
            fuel_stats: self.fuel_stats.clone(),
            recent_traces: self.traces.iter().cloned().collect(),
            recorded_events: self.recorded_events.clone(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PluginDebugSnapshot {
    pub manifest: PluginManifest,
    pub debug_enabled: bool,
    pub break_on_host_error: bool,
    pub record_events: bool,
    pub kv: BTreeMap<String, String>,
    pub settings: BTreeMap<String, Value>,
    pub logs: Vec<(String, String)>,
    pub last_ui_tree: Option<UiNode>,
    pub last_error: Option<String>,
    pub paused_on_error: Option<HostCallTrace>,
    pub fuel_stats: PluginFuelStats,
    pub recent_traces: Vec<HostCallTrace>,
    pub recorded_events: Vec<UiEvent>,
}

/// Tier 2 Native Debug Host Proxy:
/// Listens on `127.0.0.1:<port>` and serves newline-delimited JSON-RPC host calls
/// from a natively compiled plugin binary (running under `lldb-dap` or `dlv dap`),
/// executing them against a real `HostState`.
pub struct PluginDebugProxyServer {
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    state: Arc<Mutex<HostState>>,
}

impl PluginDebugProxyServer {
    pub fn start(state: Arc<Mutex<HostState>>) -> Result<Self, String> {
        let listener =
            TcpListener::bind("127.0.0.1:0").map_err(|e| format!("Failed to bind proxy: {e}"))?;
        let addr = listener
            .local_addr()
            .map_err(|e| format!("Failed to read proxy addr: {e}"))?;
        listener
            .set_nonblocking(true)
            .map_err(|e| format!("Failed to configure proxy listener: {e}"))?;

        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = Arc::clone(&stop);
        let state_bg = Arc::clone(&state);

        std::thread::Builder::new()
            .name("tul-plugin-debug-proxy".to_string())
            .spawn(move || {
                while !stop_bg.load(Ordering::Acquire) {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            let st = Arc::clone(&state_bg);
                            let stop_conn = Arc::clone(&stop_bg);
                            std::thread::Builder::new()
                                .name("tul-plugin-debug-conn".to_string())
                                .spawn(move || handle_proxy_connection(stream, st, stop_conn))
                                .ok();
                        }
                        Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::sleep(std::time::Duration::from_millis(15));
                        }
                        Err(_) => break,
                    }
                }
            })
            .map_err(|e| format!("Failed to spawn proxy thread: {e}"))?;

        Ok(Self { addr, stop, state })
    }

    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    pub fn host_state(&self) -> Arc<Mutex<HostState>> {
        Arc::clone(&self.state)
    }

    pub fn shutdown(&self) {
        self.stop.store(true, Ordering::Release);
    }

    pub fn push_ui_event(&self, event: UiEvent, active_ctx: tul_plugin_abi::ActiveContext) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.active_context = active_ctx;
        guard.pending_ui_events.push_back(event);
    }

    pub fn poll_ui_update(
        &self,
        last_rev: u64,
        active_ctx: tul_plugin_abi::ActiveContext,
    ) -> Option<(u64, UiNode, Option<String>, Vec<(String, String)>)> {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.active_context = active_ctx;
        let (rev, tree) = guard.native_ui_tree.as_ref()?;
        if *rev <= last_rev {
            return None;
        }
        let rev = *rev;
        let tree = tree.clone();
        let clipboard = guard.clipboard.take();
        let toasts = std::mem::take(&mut guard.toasts);
        Some((rev, tree, clipboard, toasts))
    }
}

impl Drop for PluginDebugProxyServer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn handle_proxy_connection(
    stream: TcpStream,
    state: Arc<Mutex<HostState>>,
    stop: Arc<AtomicBool>,
) {
    let _ = stream.set_nonblocking(false);
    let Ok(mut writer) = stream.try_clone() else {
        return;
    };
    let reader = BufReader::new(stream);
    for line in reader.lines() {
        if stop.load(Ordering::Acquire) {
            break;
        }
        let Ok(raw) = line else {
            break;
        };
        if raw.trim().is_empty() {
            continue;
        }
        let resp = match serde_json::from_str::<Value>(&raw) {
            Ok(req) => dispatch_proxy_request(&state, &req),
            Err(e) => json!({ "ok": false, "code": -6, "error": format!("Invalid JSON: {e}") }),
        };
        if let Ok(mut encoded) = serde_json::to_string(&resp) {
            encoded.push('\n');
            if writer.write_all(encoded.as_bytes()).is_err() {
                break;
            }
            let _ = writer.flush();
        }
    }
}

pub fn dispatch_proxy_request(state: &Arc<Mutex<HostState>>, req: &Value) -> Value {
    let op = req.get("op").and_then(Value::as_str).unwrap_or("");
    let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
    match op {
        "host_log" => {
            let level = req.get("level").and_then(Value::as_str).unwrap_or("info");
            let msg = req.get("message").and_then(Value::as_str).unwrap_or("");
            guard.logs.push((level.to_string(), msg.to_string()));
            guard.debug.record_trace(
                TraceKind::HostImport,
                "host_log",
                format!("{level}: {msg}"),
                0,
                0,
                0,
            );
            json!({ "ok": true, "code": 0 })
        }
        "host_toast" => {
            let kind = req.get("kind").and_then(Value::as_str).unwrap_or("info");
            let msg = req.get("message").and_then(Value::as_str).unwrap_or("");
            guard.toasts.push((kind.to_string(), msg.to_string()));
            guard.debug.record_trace(
                TraceKind::HostImport,
                "host_toast",
                format!("{kind}: {msg}"),
                0,
                0,
                0,
            );
            json!({ "ok": true, "code": 0 })
        }
        "host_get_setting" => {
            if !guard.manifest.permissions.settings {
                return json!({ "ok": false, "code": -1, "error": "permission denied" });
            }
            let key = req.get("key").and_then(Value::as_str).unwrap_or("");
            match guard.settings.get(key).cloned() {
                Some(v) => json!({ "ok": true, "code": 0, "value": v }),
                None => json!({ "ok": false, "code": -5, "error": "not found" }),
            }
        }
        "host_set_setting" => {
            if !guard.manifest.permissions.settings {
                return json!({ "ok": false, "code": -1, "error": "permission denied" });
            }
            let key = req.get("key").and_then(Value::as_str).unwrap_or("").to_string();
            let val = req.get("value").cloned().unwrap_or(Value::Null);
            guard.settings.insert(key, val);
            json!({ "ok": true, "code": 0 })
        }
        "host_kv_get" => {
            if !guard.manifest.permissions.storage {
                return json!({ "ok": false, "code": -1, "error": "permission denied" });
            }
            let key = req.get("key").and_then(Value::as_str).unwrap_or("");
            match guard.kv.get(key).cloned() {
                Some(bytes) => {
                    let text = String::from_utf8_lossy(&bytes).into_owned();
                    json!({ "ok": true, "code": 0, "value": text })
                }
                None => json!({ "ok": false, "code": -5, "error": "not found" }),
            }
        }
        "host_kv_set" => {
            if !guard.manifest.permissions.storage {
                return json!({ "ok": false, "code": -1, "error": "permission denied" });
            }
            let key = req.get("key").and_then(Value::as_str).unwrap_or("").to_string();
            let val = req
                .get("value")
                .and_then(Value::as_str)
                .unwrap_or("")
                .as_bytes()
                .to_vec();
            let total: usize = guard.kv.values().map(Vec::len).sum();
            if total + val.len() > MAX_KV_BYTES {
                return json!({ "ok": false, "code": -7, "error": "quota exceeded" });
            }
            guard.kv.insert(key.clone(), val);
            if let Some(path) = guard.kv_storage_path.clone() {
                save_kv_to_disk(&path, &guard.kv);
            }
            guard.debug.record_trace(
                TraceKind::HostImport,
                "host_kv_set",
                format!("key={key}"),
                0,
                0,
                0,
            );
            json!({ "ok": true, "code": 0 })
        }
        "host_clipboard_write" => {
            if !guard.manifest.permissions.clipboard {
                return json!({ "ok": false, "code": -1, "error": "permission denied" });
            }
            let text = req.get("text").and_then(Value::as_str).unwrap_or("").to_string();
            guard.clipboard = Some(text);
            json!({ "ok": true, "code": 0 })
        }
        "host_get_active_context" => {
            if !guard.manifest.permissions.workspace_read {
                return json!({ "ok": false, "code": -1, "error": "permission denied" });
            }
            let mut ctx = guard.active_context.clone();
            if !guard.tool_allowed("agy") {
                ctx.mcp_servers.clear();
            }
            if ctx
                .active_file
                .as_deref()
                .is_some_and(tul_plugin_abi::is_secret_path)
            {
                ctx.selection_snippet = None;
            }
            json!({ "ok": true, "code": 0, "value": ctx })
        }
        "host_capture_snapshot" => {
            if !guard.manifest.permissions.devtools_read {
                return json!({ "ok": false, "code": -1, "error": "permission denied" });
            }
            let want_shot = req
                .get("include_screenshot")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let prev = guard.pending_snapshot_request.unwrap_or(false);
            guard.pending_snapshot_request = Some(prev || want_shot);
            json!({ "ok": true, "code": 0 })
        }
        "host_agent_handoff" => {
            if !guard.manifest.permissions.clipboard {
                return json!({ "ok": false, "code": -1, "error": "permission denied" });
            }
            let Ok(handoff) = serde_json::from_value::<tul_plugin_abi::AgentHandoffRequest>(
                req.get("request").cloned().unwrap_or(Value::Null),
            ) else {
                return json!({ "ok": false, "code": -3, "error": "invalid agent handoff request" });
            };
            if handoff.prompt.trim().is_empty() {
                return json!({ "ok": false, "code": -3, "error": "empty prompt" });
            }
            guard.pending_agent_handoff = Some(handoff);
            json!({ "ok": true, "code": 0 })
        }
        "host_tool_spawn" => {
            let Ok(spawn_req) = serde_json::from_value::<ToolSpawnRequest>(
                req.get("request").cloned().unwrap_or(Value::Null),
            ) else {
                return json!({ "ok": false, "code": -6, "error": "invalid tool request" });
            };
            if !guard.tool_allowed(&spawn_req.program) {
                return json!({ "ok": false, "code": -1, "error": "tool not allowed" });
            }
            match guard
                .tools
                .spawn(&spawn_req.program, &spawn_req.args, spawn_req.cwd.as_deref())
            {
                Ok(handle) => json!({ "ok": true, "code": handle, "handle": handle }),
                Err(e) => json!({ "ok": false, "code": -8, "error": e }),
            }
        }
        "host_tool_write" => {
            let handle = req.get("handle").and_then(Value::as_i64).unwrap_or(-1) as i32;
            let data = req.get("data").and_then(Value::as_str).unwrap_or("");
            match guard.tools.write_stdin(handle, data.as_bytes()) {
                Ok(n) => json!({ "ok": true, "code": n as i32 }),
                Err(e) => json!({ "ok": false, "code": -8, "error": e }),
            }
        }
        "host_tool_poll_read" => {
            let handle = req.get("handle").and_then(Value::as_i64).unwrap_or(-1) as i32;
            match guard.tools.poll_read(handle, 512 * 1024) {
                Ok(crate::tools::ToolPoll::Data(bytes)) => json!({
                    "ok": true,
                    "code": bytes.len() as i32,
                    "data": String::from_utf8_lossy(&bytes).into_owned()
                }),
                Ok(crate::tools::ToolPoll::Eof) => json!({
                    "ok": true,
                    "code": 0,
                    "data": ""
                }),
                Ok(crate::tools::ToolPoll::Pending) => json!({
                    "ok": true,
                    "code": -9,
                    "data": ""
                }),
                Err(e) => json!({ "ok": false, "code": -5, "error": e }),
            }
        }
        "host_tool_kill" => {
            let handle = req.get("handle").and_then(Value::as_i64).unwrap_or(-1) as i32;
            match guard.tools.kill(handle) {
                Ok(()) => json!({ "ok": true, "code": 0 }),
                Err(e) => json!({ "ok": false, "code": -8, "error": e }),
            }
        }
        "host_editor_set_layer" => {
            if !guard.manifest.permissions.editor_decorate {
                return json!({ "ok": false, "code": -1, "error": "permission denied" });
            }
            let Ok(mut update) = serde_json::from_value::<tul_plugin_abi::EditorLayerUpdate>(
                req.get("update").cloned().unwrap_or(Value::Null),
            ) else {
                return json!({ "ok": false, "code": -3, "error": "invalid layer update" });
            };
            if update.decorations.len() > 2000 {
                update.decorations.truncate(2000);
            }
            let key = (update.file_path, update.layer_id);
            if update.decorations.is_empty() {
                guard.editor_layers.remove(&key);
            } else {
                guard.editor_layers.insert(key, update.decorations);
            }
            json!({ "ok": true, "code": 0 })
        }
        "host_open_file" => {
            if !guard.manifest.permissions.workspace_read && !guard.manifest.permissions.editor_decorate {
                return json!({ "ok": false, "code": -1, "error": "permission denied" });
            }
            let Ok(req_open) = serde_json::from_value::<tul_plugin_abi::OpenFileRequest>(
                req.get("request").cloned().unwrap_or(Value::Null),
            ) else {
                return json!({ "ok": false, "code": -3, "error": "invalid open file request" });
            };
            guard.pending_open_files.push(req_open);
            json!({ "ok": true, "code": 0 })
        }
        "host_poll_ui_event" => {
            let ev = guard.pending_ui_events.pop_front();
            json!({ "ok": true, "code": 0, "event": ev })
        }
        "host_push_ui_tree" => {
            let Ok(tree) = serde_json::from_value::<UiNode>(
                req.get("tree").cloned().unwrap_or(Value::Null),
            ) else {
                return json!({ "ok": false, "code": -6, "error": "invalid ui tree" });
            };
            guard.native_ui_revision += 1;
            let rev = guard.native_ui_revision;
            guard.native_ui_tree = Some((rev, tree));
            json!({ "ok": true, "code": 0, "revision": rev })
        }
        other => json!({ "ok": false, "code": -6, "error": format!("unknown op: {other}") }),
    }
}
