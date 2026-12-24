use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::process::{Child, Command};

use serde_json::{json, Value};

#[derive(Default)]
pub struct SessionGuard {
    pub sessions: Vec<String>,
    children: Vec<Child>,
}

impl SessionGuard {
    pub fn track_session(&mut self, name: String) {
        if !self.sessions.contains(&name) {
            self.sessions.push(name);
        }
    }

    pub fn untrack_session(&mut self, name: &str) {
        self.sessions.retain(|s| s != name);
    }

    pub fn teardown(&mut self) {
        for mut child in self.children.drain(..) {
            let _ = child.kill();
            let _ = child.wait();
        }
        let bin = resolve_tul_ctl_bin();
        for name in self.sessions.drain(..) {
            let _ = Command::new(&bin).args(["stop", "--name", &name]).output();
        }
    }
}

impl Drop for SessionGuard {
    fn drop(&mut self) {
        self.teardown();
    }
}

fn resolve_tul_ctl_bin() -> PathBuf {
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let sibling = dir.join("tul-ctl");
        if sibling.is_file() {
            return sibling;
        }
    }
    PathBuf::from("tul-ctl")
}

fn run_tul_ctl(args: &[String]) -> Result<String, String> {
    let bin = resolve_tul_ctl_bin();
    let out = Command::new(&bin)
        .args(args)
        .output()
        .map_err(|e| format!("Failed to execute {}: {e}", bin.display()))?;
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    if out.status.success() {
        Ok(if stdout.trim().is_empty() {
            stderr
        } else {
            stdout
        })
    } else {
        Err(format!(
            "tul-ctl failed ({}): {}",
            out.status,
            if stderr.trim().is_empty() {
                stdout.trim()
            } else {
                stderr.trim()
            }
        ))
    }
}

fn tool_definitions() -> Value {
    json!([
        {
            "name": "doctor",
            "description": "Check tul-native environment health (lldb-dap, rust-analyzer, DEVELOPER_DIR)",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "binary": { "type": "string" }
                }
            }
        },
        {
            "name": "list_sessions",
            "description": "List active tul-ctl broker sessions",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "launch_target",
            "description": "Launch a tul-gpui target under a tracked session with RAII teardown",
            "inputSchema": {
                "type": "object",
                "required": ["binary"],
                "properties": {
                    "binary": { "type": "string" },
                    "name": { "type": "string" },
                    "viewport": { "type": "string" }
                }
            }
        },
        {
            "name": "stop_session",
            "description": "Stop a running tul-ctl session",
            "inputSchema": {
                "type": "object",
                "properties": { "name": { "type": "string" } }
            }
        },
        {
            "name": "audit_and_annotate",
            "description": "Run tul-ctl audit (optionally with --contrast and --format sarif|json)",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": { "type": "string" },
                    "contrast": { "type": "boolean" },
                    "format": { "type": "string" }
                }
            }
        },
        {
            "name": "eval_js",
            "description": "Evaluate JavaScript in the target's DevTools V8 REPL",
            "inputSchema": {
                "type": "object",
                "required": ["code"],
                "properties": {
                    "name": { "type": "string" },
                    "code": { "type": "string" },
                    "reset": { "type": "boolean" }
                }
            }
        },
        {
            "name": "replay_trace",
            "description": "Replay an NDJSON DAP trace with optional fault injection",
            "inputSchema": {
                "type": "object",
                "required": ["ndjson"],
                "properties": {
                    "ndjson": { "type": "string" },
                    "fault": { "type": "string" }
                }
            }
        },
        {
            "name": "reload_plugin",
            "description": "Hot-reload one or all WASM plugins in a running tul-studio session without restarting the app",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": { "type": "string", "description": "Session name (default: 'default')" },
                    "plugin_id": { "type": "string", "description": "Optional plugin ID to reload; omit to reload all plugins" },
                    "reset_state": { "type": "boolean", "description": "Clear persisted plugin KV/settings state on reload" }
                }
            }
        }
    ])
}

fn call_tool(name: &str, args: &Value, guard: &mut SessionGuard) -> Result<String, String> {
    match name {
        "doctor" => {
            let mut cmd_args = vec!["doctor".to_string(), "--json".to_string()];
            if let Some(bin) = args.get("binary").and_then(Value::as_str) {
                cmd_args.push("--binary".to_string());
                cmd_args.push(bin.to_string());
            }
            run_tul_ctl(&cmd_args)
        }
        "list_sessions" => run_tul_ctl(&["list".to_string()]),
        "launch_target" => {
            let binary = args
                .get("binary")
                .and_then(Value::as_str)
                .ok_or("Missing required `binary`")?;
            let session = args
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("default")
                .to_string();
            let mut cmd_args = vec![
                "start".to_string(),
                binary.to_string(),
                "--name".to_string(),
                session.clone(),
            ];
            if let Some(vp) = args.get("viewport").and_then(Value::as_str) {
                cmd_args.push("--viewport".to_string());
                cmd_args.push(vp.to_string());
            }
            let res = run_tul_ctl(&cmd_args)?;
            guard.track_session(session);
            Ok(res)
        }
        "stop_session" => {
            let session = args
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("default");
            let res = run_tul_ctl(&["stop".to_string(), "--name".to_string(), session.to_string()])?;
            guard.untrack_session(session);
            Ok(res)
        }
        "audit_and_annotate" => {
            let session = args
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("default");
            let mut cmd_args = vec![
                "audit".to_string(),
                "--name".to_string(),
                session.to_string(),
            ];
            if args.get("contrast").and_then(Value::as_bool) == Some(true) {
                cmd_args.push("--contrast".to_string());
            }
            if let Some(fmt) = args.get("format").and_then(Value::as_str) {
                cmd_args.push("--format".to_string());
                cmd_args.push(fmt.to_string());
            }
            run_tul_ctl(&cmd_args)
        }
        "eval_js" => {
            let code = args
                .get("code")
                .and_then(Value::as_str)
                .ok_or("Missing required `code`")?;
            let session = args
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("default");
            let mut cmd_args = vec![
                "eval".to_string(),
                "--name".to_string(),
                session.to_string(),
                "--json".to_string(),
            ];
            if args.get("reset").and_then(Value::as_bool) == Some(true) {
                cmd_args.push("--reset".to_string());
            }
            cmd_args.push(code.to_string());
            run_tul_ctl(&cmd_args)
        }
        "replay_trace" => {
            let ndjson = args
                .get("ndjson")
                .and_then(Value::as_str)
                .ok_or("Missing required `ndjson`")?;
            let fault = tul_dap::FaultMode::parse(
                args.get("fault").and_then(Value::as_str).unwrap_or("none"),
            )?;
            let frames = tul_dap::parse_ndjson_trace(ndjson)?;
            let report = tul_dap::replay_frames_with_fault(&frames, fault);
            serde_json::to_string_pretty(&report).map_err(|e| e.to_string())
        }
        "reload_plugin" => {
            let session = args
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("default");
            let mut cmd_args = vec![
                "reload-plugin".to_string(),
                "--name".to_string(),
                session.to_string(),
            ];
            if let Some(pid) = args
                .get("plugin_id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                cmd_args.push(pid.to_string());
            }
            if args.get("reset_state").and_then(Value::as_bool) == Some(true) {
                cmd_args.push("--reset-state".to_string());
            }
            run_tul_ctl(&cmd_args)
        }
        other => Err(format!("Unknown tool: {other}")),
    }
}

pub fn handle_jsonrpc_line(line: &str, guard: &mut SessionGuard) -> Option<Value> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    let req: Value = match serde_json::from_str(trimmed) {
        Ok(v) => v,
        Err(e) => {
            return Some(json!({
                "jsonrpc": "2.0",
                "id": Value::Null,
                "error": { "code": -32700, "message": format!("Parse error: {e}") }
            }));
        }
    };

    let id = req.get("id").cloned();
    let method = req.get("method").and_then(Value::as_str).unwrap_or("");
    if method.starts_with("notifications/") || id.is_none() {
        return None;
    }
    let id = id.unwrap_or(Value::Null);

    match method {
        "initialize" => Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "protocolVersion": "2024-11-05",
                "capabilities": { "tools": {} },
                "serverInfo": {
                    "name": "tul-mcp",
                    "version": env!("CARGO_PKG_VERSION")
                }
            }
        })),
        "tools/list" => Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": { "tools": tool_definitions() }
        })),
        "tools/call" => {
            let params = req.get("params").cloned().unwrap_or(json!({}));
            let tool_name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            match call_tool(tool_name, &args, guard) {
                Ok(text) => Some(json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {
                        "content": [{ "type": "text", "text": text }],
                        "isError": false
                    }
                })),
                Err(err) => Some(json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {
                        "content": [{ "type": "text", "text": err }],
                        "isError": true
                    }
                })),
            }
        }
        other => Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": -32601, "message": format!("Method not found: {other}") }
        })),
    }
}

fn main() {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = stdout.lock();
    let mut guard = SessionGuard::default();

    for line in stdin.lock().lines() {
        let Ok(line) = line else {
            break;
        };
        if let Some(resp) = handle_jsonrpc_line(&line, &mut guard) {
            let _ = serde_json::to_writer(&mut out, &resp);
            let _ = out.write_all(b"\n");
            let _ = out.flush();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mcp_initialize_and_tools_list_roundtrip() {
        let mut guard = SessionGuard::default();
        let init = handle_jsonrpc_line(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
            &mut guard,
        )
        .unwrap();
        assert_eq!(init["result"]["serverInfo"]["name"], "tul-mcp");

        assert!(handle_jsonrpc_line(
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            &mut guard,
        )
        .is_none());

        let list = handle_jsonrpc_line(
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
            &mut guard,
        )
        .unwrap();
        let tools = list["result"]["tools"].as_array().unwrap();
        assert!(tools.iter().any(|t| t["name"] == "replay_trace"));
        assert!(tools.iter().any(|t| t["name"] == "audit_and_annotate"));
        assert!(tools.iter().any(|t| t["name"] == "reload_plugin"));
    }

    #[test]
    fn mcp_tools_call_replay_trace_and_unknown_tool() {
        let mut guard = SessionGuard::default();
        let ok_req = json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "replay_trace",
                "arguments": {
                    "ndjson": "{\"direction\":\"rx\",\"payload\":{\"seq\":1}}\n",
                    "fault": "oversized-frame"
                }
            }
        })
        .to_string();
        let resp = handle_jsonrpc_line(&ok_req, &mut guard).unwrap();
        assert_eq!(resp["result"]["isError"], false);
        let text = resp["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("\"replayed_frames\": 1"));
        assert!(text.contains("\"rejected_frames\": 1"));

        let bad_req = r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"nope"}}"#;
        let bad_resp = handle_jsonrpc_line(bad_req, &mut guard).unwrap();
        assert_eq!(bad_resp["result"]["isError"], true);
    }

    #[test]
    fn session_guard_drop_clears_tracked_sessions() {
        let mut guard = SessionGuard::default();
        guard.track_session("s1".into());
        guard.track_session("s1".into());
        assert_eq!(guard.sessions.len(), 1);
        guard.untrack_session("s1");
        assert!(guard.sessions.is_empty());
    }
}
