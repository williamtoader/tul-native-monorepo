use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::dap::{DapClient, DapTraceEntry};
use super::{
    Breakpoint, DebugConsoleCategory, DebugEvent, DebugScope, DebugStackFrame, DebugThread,
    DebugVariable,
};

pub struct DebugSession {
    client: Arc<DapClient>,
    project_root: PathBuf,
    event_rx: async_channel::Receiver<DebugEvent>,
}

impl DebugSession {
    pub fn launch(
        adapter_path: &Path,
        program: &Path,
        args: &[String],
        cwd: &Path,
        project_root: &Path,
        breakpoints_by_file: &HashMap<PathBuf, Vec<Breakpoint>>,
        stop_on_entry: bool,
        env: &[(String, String)],
    ) -> Result<Arc<Self>, String> {
        let mut launch_args = json!({
            "program": program.to_string_lossy(),
            "args": args,
            "cwd": cwd.to_string_lossy(),
            "stopOnEntry": stop_on_entry,
            "runInTerminal": false
        });
        if !env.is_empty() {
            let mut env_map = serde_json::Map::new();
            for (k, v) in env {
                env_map.insert(k.clone(), Value::String(v.clone()));
            }
            launch_args["env"] = Value::Object(env_map);
        }
        Self::start_with_request(
            adapter_path,
            &[],
            "lldb-dap",
            cwd,
            project_root,
            breakpoints_by_file,
            "launch",
            launch_args,
        )
    }

    pub fn launch_with_adapter(
        adapter_path: &Path,
        adapter_args: &[String],
        adapter_id: &str,
        launch_args: Value,
        cwd: &Path,
        project_root: &Path,
        breakpoints_by_file: &HashMap<PathBuf, Vec<Breakpoint>>,
    ) -> Result<Arc<Self>, String> {
        Self::start_with_request(
            adapter_path,
            adapter_args,
            adapter_id,
            cwd,
            project_root,
            breakpoints_by_file,
            "launch",
            launch_args,
        )
    }

    pub fn attach(
        adapter_path: &Path,
        pid: u32,
        cwd: &Path,
        project_root: &Path,
        breakpoints_by_file: &HashMap<PathBuf, Vec<Breakpoint>>,
    ) -> Result<Arc<Self>, String> {
        Self::start_with_request(
            adapter_path,
            &[],
            "lldb-dap",
            cwd,
            project_root,
            breakpoints_by_file,
            "attach",
            json!({ "pid": pid }),
        )
    }

    fn start_with_request(
        adapter_path: &Path,
        adapter_args: &[String],
        adapter_id: &str,
        cwd: &Path,
        project_root: &Path,
        breakpoints_by_file: &HashMap<PathBuf, Vec<Breakpoint>>,
        start_command: &str,
        start_args: Value,
    ) -> Result<Arc<Self>, String> {
        let (raw_tx, raw_rx) = async_channel::unbounded::<Value>();
        let (ev_tx, ev_rx) = async_channel::unbounded::<DebugEvent>();
        let initialized = Arc::new(AtomicBool::new(false));
        let init_flag = Arc::clone(&initialized);

        std::thread::Builder::new()
            .name("dap-event-router".to_string())
            .spawn(move || {
                while let Ok(msg) = raw_rx.recv_blocking() {
                    let event_name = msg.get("event").and_then(|v| v.as_str()).unwrap_or("");
                    let body = msg.get("body").cloned().unwrap_or(Value::Null);
                    match event_name {
                        "initialized" => {
                            init_flag.store(true, Ordering::Release);
                        }
                        "stopped" => {
                            let thread_id = body.get("threadId").and_then(|v| v.as_i64()).unwrap_or(1);
                            let reason = body
                                .get("reason")
                                .and_then(|v| v.as_str())
                                .unwrap_or("stopped")
                                .to_string();
                            let _ = ev_tx.send_blocking(DebugEvent::Stopped { thread_id, reason });
                        }
                        "continued" => {
                            let thread_id = body.get("threadId").and_then(|v| v.as_i64()).unwrap_or(1);
                            let _ = ev_tx.send_blocking(DebugEvent::Continued { thread_id });
                        }
                        "output" => {
                            let cat_str = body
                                .get("category")
                                .and_then(|v| v.as_str())
                                .unwrap_or("console");
                            let category = match cat_str {
                                "stdout" => DebugConsoleCategory::Stdout,
                                "stderr" => DebugConsoleCategory::Stderr,
                                _ => DebugConsoleCategory::Console,
                            };
                            let text = body
                                .get("output")
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .to_string();
                            if !text.is_empty() {
                                let _ = ev_tx.send_blocking(DebugEvent::Output { category, text });
                            }
                        }
                        "breakpoint" => {
                            if let Some(bp) = body.get("breakpoint") {
                                let verified =
                                    bp.get("verified").and_then(|v| v.as_bool()).unwrap_or(false);
                                let line = bp
                                    .get("line")
                                    .and_then(|v| v.as_u64())
                                    .map(|l| l as u32);
                                let path = bp
                                    .get("source")
                                    .and_then(|s| s.get("path"))
                                    .and_then(|p| p.as_str())
                                    .map(PathBuf::from);
                                let message = bp
                                    .get("message")
                                    .and_then(|v| v.as_str())
                                    .map(str::to_string);
                                let _ = ev_tx.send_blocking(DebugEvent::BreakpointVerified {
                                    path,
                                    line,
                                    verified,
                                    message,
                                });
                            }
                        }
                        "exited" => {
                            let exit_code = body.get("exitCode").and_then(|v| v.as_i64());
                            let _ = ev_tx.send_blocking(DebugEvent::Exited { exit_code });
                        }
                        "terminated" => {
                            let _ = ev_tx.send_blocking(DebugEvent::Terminated);
                        }
                        _ => {}
                    }
                }
            })
            .map_err(|e| format!("Failed to spawn DAP event router: {e}"))?;

        let is_delve = adapter_id.eq_ignore_ascii_case("dlv");
        let client = if is_delve {
            DapClient::spawn_tcp_client_addr(adapter_path, adapter_args, cwd, raw_tx)?
        } else {
            DapClient::spawn_with_args(adapter_path, adapter_args, cwd, raw_tx)?
        };

        client.request(
            "initialize",
            json!({
                "clientID": "tul-studio",
                "clientName": "TulStudio",
                "adapterID": adapter_id,
                "linesStartAt1": true,
                "columnsStartAt1": true,
                "pathFormat": "path",
                "supportsVariableType": true,
                "supportsRunInTerminalRequest": false
            }),
            Duration::from_secs(10),
        )?;

        let launch_handle = if is_delve {
            let c = Arc::clone(&client);
            let cmd = start_command.to_string();
            let args_clone = start_args.clone();
            Some(std::thread::spawn(move || {
                c.request(&cmd, args_clone, Duration::from_secs(30))
            }))
        } else {
            client.request(start_command, start_args, Duration::from_secs(15))?;
            None
        };

        // Wait briefly for `initialized` event before sending breakpoints.
        let wait_start = Instant::now();
        let max_wait = if is_delve {
            Duration::from_millis(2000)
        } else {
            Duration::from_millis(400)
        };
        while !initialized.load(Ordering::Acquire) && wait_start.elapsed() < max_wait {
            std::thread::sleep(Duration::from_millis(15));
        }

        let session = Arc::new(Self {
            client,
            project_root: project_root.to_path_buf(),
            event_rx: ev_rx,
        });

        for (path, bps) in breakpoints_by_file {
            let _ = session.set_breakpoints_for_file(path, bps);
        }

        session
            .client
            .request("configurationDone", json!({}), Duration::from_secs(10))?;

        if let Some(handle) = launch_handle {
            handle
                .join()
                .map_err(|_| "Delve launch thread panicked".to_string())??;
        }

        Ok(session)
    }

    pub fn dap_trace(&self) -> Vec<DapTraceEntry> {
        self.client.trace_entries()
    }

    pub async fn recv_event(&self) -> Result<DebugEvent, async_channel::RecvError> {
        self.event_rx.recv().await
    }

    pub fn drain_events(&self) -> Vec<DebugEvent> {
        let mut out = Vec::new();
        while let Ok(ev) = self.event_rx.try_recv() {
            out.push(ev);
        }
        out
    }

    pub fn set_breakpoints_for_file(
        &self,
        path: &Path,
        breakpoints: &[Breakpoint],
    ) -> Result<Vec<(u32, bool, Option<String>)>, String> {
        let dap_bps: Vec<Value> = breakpoints
            .iter()
            .filter(|bp| bp.enabled)
            .map(|bp| {
                let mut obj = json!({ "line": bp.line });
                if let Some(ref cond) = bp.condition {
                    if !cond.trim().is_empty() {
                        obj["condition"] = json!(cond);
                    }
                }
                obj
            })
            .collect();

        let body = self.client.request(
            "setBreakpoints",
            json!({
                "source": {
                    "name": path.file_name().and_then(|n| n.to_str()).unwrap_or(""),
                    "path": path.to_string_lossy(),
                },
                "breakpoints": dap_bps,
                "sourceModified": false,
            }),
            Duration::from_secs(5),
        )?;

        let mut results = Vec::new();
        if let Some(arr) = body.get("breakpoints").and_then(|v| v.as_array()) {
            for item in arr {
                let line = item.get("line").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                let verified = item
                    .get("verified")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                let message = item
                    .get("message")
                    .and_then(|v| v.as_str())
                    .map(str::to_string);
                results.push((line, verified, message));
            }
        }
        Ok(results)
    }

    pub fn continue_exec(&self, thread_id: i64) -> Result<(), String> {
        let _ = self.client.request(
            "continue",
            json!({ "threadId": thread_id }),
            Duration::from_secs(5),
        )?;
        Ok(())
    }

    pub fn pause(&self, thread_id: i64) -> Result<(), String> {
        let _ = self.client.request(
            "pause",
            json!({ "threadId": thread_id }),
            Duration::from_secs(5),
        )?;
        Ok(())
    }

    pub fn step_over(&self, thread_id: i64) -> Result<(), String> {
        let _ = self.client.request(
            "next",
            json!({ "threadId": thread_id }),
            Duration::from_secs(5),
        )?;
        Ok(())
    }

    pub fn step_into(&self, thread_id: i64) -> Result<(), String> {
        let _ = self.client.request(
            "stepIn",
            json!({ "threadId": thread_id }),
            Duration::from_secs(5),
        )?;
        Ok(())
    }

    pub fn step_out(&self, thread_id: i64) -> Result<(), String> {
        let _ = self.client.request(
            "stepOut",
            json!({ "threadId": thread_id }),
            Duration::from_secs(5),
        )?;
        Ok(())
    }

    pub fn threads(&self) -> Result<Vec<DebugThread>, String> {
        let body = self
            .client
            .request("threads", Value::Null, Duration::from_secs(5))?;
        let mut out = Vec::new();
        if let Some(arr) = body.get("threads").and_then(|v| v.as_array()) {
            for t in arr {
                let id = t.get("id").and_then(|v| v.as_i64()).unwrap_or(0);
                let name = t
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("thread")
                    .to_string();
                out.push(DebugThread { id, name });
            }
        }
        Ok(out)
    }

    pub fn stack_trace(&self, thread_id: i64) -> Result<Vec<DebugStackFrame>, String> {
        let body = self.client.request(
            "stackTrace",
            json!({ "threadId": thread_id, "startFrame": 0, "levels": 40 }),
            Duration::from_secs(5),
        )?;
        let mut out = Vec::new();
        if let Some(arr) = body.get("stackFrames").and_then(|v| v.as_array()) {
            for f in arr {
                let id = f.get("id").and_then(|v| v.as_i64()).unwrap_or(0);
                let name = f
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("<frame>")
                    .to_string();
                let source_path = f
                    .get("source")
                    .and_then(|s| s.get("path"))
                    .and_then(|p| p.as_str())
                    .map(PathBuf::from);
                let source_name = f
                    .get("source")
                    .and_then(|s| s.get("name"))
                    .and_then(|n| n.as_str())
                    .map(str::to_string)
                    .or_else(|| {
                        source_path
                            .as_ref()
                            .and_then(|p| p.file_name())
                            .map(|n| n.to_string_lossy().into_owned())
                    });
                let line = f.get("line").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                let column = f.get("column").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                let is_library = is_library_frame(source_path.as_deref(), &self.project_root);
                out.push(DebugStackFrame {
                    id,
                    name,
                    source_path,
                    source_name,
                    line,
                    column,
                    is_library,
                });
            }
        }
        Ok(out)
    }

    pub fn scopes(&self, frame_id: i64) -> Result<Vec<DebugScope>, String> {
        let body = self.client.request(
            "scopes",
            json!({ "frameId": frame_id }),
            Duration::from_secs(5),
        )?;
        let mut out = Vec::new();
        if let Some(arr) = body.get("scopes").and_then(|v| v.as_array()) {
            for s in arr {
                let name = s
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Scope")
                    .to_string();
                let variables_reference = s
                    .get("variablesReference")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0);
                let variables = if variables_reference > 0 && name != "Registers" {
                    self.variables(variables_reference).unwrap_or_default()
                } else {
                    Vec::new()
                };
                out.push(DebugScope {
                    name,
                    variables_reference,
                    variables,
                });
            }
        }
        Ok(out)
    }

    pub fn variables(&self, variables_reference: i64) -> Result<Vec<DebugVariable>, String> {
        if variables_reference <= 0 {
            return Ok(Vec::new());
        }
        let body = self.client.request(
            "variables",
            json!({ "variablesReference": variables_reference }),
            Duration::from_secs(5),
        )?;
        Ok(parse_dap_variables(&body))
    }

    pub fn evaluate(
        &self,
        expression: &str,
        frame_id: Option<i64>,
        context: &str,
    ) -> Result<(String, Option<String>, i64), String> {
        let mut args = json!({
            "expression": expression,
            "context": context,
        });
        if let Some(fid) = frame_id {
            args["frameId"] = json!(fid);
        }
        let body = self
            .client
            .request("evaluate", args, Duration::from_secs(5))?;
        Ok(parse_dap_evaluate(&body))
    }

    pub fn disconnect(&self) {
        let _ = self.client.request(
            "disconnect",
            json!({ "terminateDebuggee": true }),
            Duration::from_millis(600),
        );
        self.client.kill();
    }
}

fn is_library_frame(source_path: Option<&Path>, project_root: &Path) -> bool {
    let Some(p) = source_path else {
        return true;
    };
    let s = p.to_string_lossy();
    if s.contains("/.cargo/registry")
        || s.contains("/.rustup/")
        || s.contains("/rustc/")
        || s.contains("/usr/lib/")
    {
        return true;
    }
    !p.starts_with(project_root)
}

pub fn parse_dap_variables(body: &Value) -> Vec<DebugVariable> {
    let mut out = Vec::new();
    if let Some(arr) = body.get("variables").and_then(|v| v.as_array()) {
        for v in arr {
            let name = v
                .get("name")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            let value = v
                .get("value")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            let ty = v
                .get("type")
                .and_then(|x| x.as_str())
                .map(str::to_string);
            let var_ref = v
                .get("variablesReference")
                .and_then(|x| x.as_i64())
                .unwrap_or(0);
            let evaluate_name = v
                .get("evaluateName")
                .and_then(|x| x.as_str())
                .map(str::to_string);
            out.push(DebugVariable {
                name,
                value,
                ty,
                variables_reference: var_ref,
                evaluate_name,
                expanded: false,
                children: Vec::new(),
                children_loaded: false,
            });
        }
    }
    out
}

pub fn parse_dap_evaluate(body: &Value) -> (String, Option<String>, i64) {
    let result = body
        .get("result")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let ty = body
        .get("type")
        .and_then(|v| v.as_str())
        .map(str::to_string);
    let var_ref = body
        .get("variablesReference")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    (result, ty, var_ref)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_dap_variables_and_evaluate_preserve_references() {
        let body = json!({
            "variables": [
                {
                    "name": "s",
                    "value": "0x0000000c951f52c0",
                    "type": "gpui_base::color_picker::ColorPickerState *",
                    "variablesReference": 1001,
                    "evaluateName": "s"
                },
                {
                    "name": "",
                    "value": "42",
                    "variablesReference": 0
                }
            ]
        });
        let vars = parse_dap_variables(&body);
        assert_eq!(vars.len(), 2);
        assert_eq!(vars[0].name, "s");
        assert_eq!(vars[0].variables_reference, 1001);
        assert!(!vars[0].expanded);
        assert!(!vars[0].children_loaded);
        assert_eq!(vars[1].name, "");
        assert_eq!(vars[1].ty, None);
        assert_eq!(vars[1].variables_reference, 0);

        let eval_body = json!({
            "result": "Bounds { ... }",
            "type": "gpui::geometry::Bounds<gpui::geometry::Pixels>",
            "variablesReference": 2048
        });
        let (val, ty, var_ref) = parse_dap_evaluate(&eval_body);
        assert_eq!(val, "Bounds { ... }");
        assert_eq!(
            ty.as_deref(),
            Some("gpui::geometry::Bounds<gpui::geometry::Pixels>")
        );
        assert_eq!(var_ref, 2048);
    }

    #[test]
    fn delve_dap_debugs_go_add_program_and_inspects_variables() {
        let dlv_path = std::env::var_os("HOME")
            .map(|h| PathBuf::from(h).join("go/bin/dlv"))
            .filter(|p| p.is_file())
            .or_else(|| {
                std::env::var_os("PATH").and_then(|pv| {
                    std::env::split_paths(&pv)
                        .map(|d| d.join("dlv"))
                        .find(|p| p.is_file())
                })
            });
        let Some(dlv) = dlv_path else {
            eprintln!("Skipping delve_dap_debugs_go_add_program_and_inspects_variables: dlv not installed");
            return;
        };

        let go_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/go-add")
            .canonicalize()
            .expect("examples/go-add should exist");
        let main_go = go_dir.join("main.go");

        let mut bps = HashMap::new();
        bps.insert(
            main_go.clone(),
            vec![Breakpoint {
                id: 1,
                path: main_go.clone(),
                line: 13, // sum := add(a, b)
                enabled: true,
                condition: None,
                verified: false,
                message: None,
            }],
        );

        let launch_args = json!({
            "request": "launch",
            "mode": "debug",
            "program": main_go.to_string_lossy(),
            "args": [],
            "cwd": go_dir.to_string_lossy(),
            "stopOnEntry": false,
        });

        let session = DebugSession::launch_with_adapter(
            &dlv,
            &["dap".to_string()],
            "dlv",
            launch_args,
            &go_dir,
            &go_dir,
            &bps,
        )
        .expect("Delve DAP launch should succeed");

        let wait_stopped = |sess: &DebugSession| -> i64 {
            let start = Instant::now();
            while start.elapsed() < Duration::from_secs(15) {
                for ev in sess.drain_events() {
                    if let DebugEvent::Stopped { thread_id, .. } = ev {
                        return thread_id;
                    }
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            panic!("Timed out waiting for Stopped event from Delve DAP");
        };

        let tid = wait_stopped(&session);
        let frames = session.stack_trace(tid).expect("stack_trace");
        assert!(!frames.is_empty());
        let scopes = session.scopes(frames[0].id).expect("scopes");
        assert!(!scopes.is_empty());
        let vars = session
            .variables(scopes[0].variables_reference)
            .expect("variables");
        assert_eq!(
            vars.iter().find(|v| v.name == "a").map(|v| v.value.as_str()),
            Some("17")
        );
        assert_eq!(
            vars.iter().find(|v| v.name == "b").map(|v| v.value.as_str()),
            Some("25")
        );

        session.step_over(tid).expect("step_over");
        let tid2 = wait_stopped(&session);
        let frames2 = session.stack_trace(tid2).expect("stack_trace after step");
        let scopes2 = session.scopes(frames2[0].id).expect("scopes after step");
        let vars2 = session
            .variables(scopes2[0].variables_reference)
            .expect("variables after step");
        assert_eq!(
            vars2
                .iter()
                .find(|v| v.name == "sum")
                .map(|v| v.value.as_str()),
            Some("42")
        );

        session.continue_exec(tid2).expect("continue");
        let end_start = Instant::now();
        let mut exited = false;
        while end_start.elapsed() < Duration::from_secs(10) {
            for ev in session.drain_events() {
                if matches!(ev, DebugEvent::Exited { .. } | DebugEvent::Terminated) {
                    exited = true;
                }
            }
            if exited {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        assert!(exited, "Expected Delve DAP session to exit cleanly");
        session.disconnect();
    }
}
