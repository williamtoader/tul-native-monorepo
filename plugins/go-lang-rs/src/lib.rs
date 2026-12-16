use serde::{Deserialize, Serialize};
use tul_plugin_sdk::host::tools::{PollChunk, ToolHandle};
use tul_plugin_sdk::prelude::*;

const KV_SETTINGS_KEY: &str = "go_settings_v1";

#[derive(Clone, Serialize, Deserialize)]
struct GoPluginSettings {
    package_dir: String,
    test_flags: String,
    dlv_mode: String,
    dlv_listen: String,
}

impl Default for GoPluginSettings {
    fn default() -> Self {
        Self {
            package_dir: ".".to_string(),
            test_flags: "-v".to_string(),
            dlv_mode: "debug".to_string(),
            dlv_listen: "127.0.0.1:2345".to_string(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TaskKind {
    ProbeGo,
    ProbeGopls,
    ProbeDlv,
    GoTool,
    DlvDap,
}

struct RunningTask {
    handle: ToolHandle,
    kind: TaskKind,
    label: String,
    buffer: String,
}

pub struct GoLangPlugin {
    settings: GoPluginSettings,
    go_status: String,
    gopls_status: String,
    dlv_status: String,
    dlv_handle: Option<ToolHandle>,
    tasks: Vec<RunningTask>,
    logs: Vec<String>,
}

impl Default for GoLangPlugin {
    fn default() -> Self {
        Self {
            settings: GoPluginSettings::default(),
            go_status: "Checking…".to_string(),
            gopls_status: "Checking…".to_string(),
            dlv_status: "Checking…".to_string(),
            dlv_handle: None,
            tasks: Vec::new(),
            logs: vec!["Go Language & Debugger plugin (Rust WASM) ready.".to_string()],
        }
    }
}

impl GoLangPlugin {
    fn workspace_root() -> Option<String> {
        host::context::active()
            .ok()
            .map(|c| c.workspace_root)
            .filter(|s| !s.trim().is_empty())
    }

    fn save_settings(&self) {
        let _ = host::kv::set_json(KV_SETTINGS_KEY, &self.settings);
    }

    fn push_log(&mut self, line: impl Into<String>) {
        self.logs.push(line.into());
        if self.logs.len() > 80 {
            let excess = self.logs.len() - 80;
            self.logs.drain(..excess);
        }
    }

    fn probe_toolchain(&mut self) {
        let cwd = Self::workspace_root();
        self.go_status = "Checking…".to_string();
        self.gopls_status = "Checking…".to_string();
        self.dlv_status = "Checking…".to_string();

        for (prog, kind, fallback) in [
            ("go", TaskKind::ProbeGo, "Not found"),
            ("gopls", TaskKind::ProbeGopls, "Not found"),
            (
                "dlv",
                TaskKind::ProbeDlv,
                "Not installed (go install github.com/go-delve/delve/cmd/dlv@latest)",
            ),
        ] {
            match host::tools::spawn(prog, vec!["version".into()], cwd.clone()) {
                Ok(handle) => self.tasks.push(RunningTask {
                    handle,
                    kind,
                    label: format!("{prog} version"),
                    buffer: String::new(),
                }),
                Err(_) => match kind {
                    TaskKind::ProbeGo => self.go_status = fallback.to_string(),
                    TaskKind::ProbeGopls => self.gopls_status = fallback.to_string(),
                    TaskKind::ProbeDlv => self.dlv_status = fallback.to_string(),
                    _ => {}
                },
            }
        }
    }

    fn start_go_subcommand(&mut self, subcmd: &str) {
        let cwd = Self::workspace_root();
        let pkg = if self.settings.package_dir.trim().is_empty() {
            "."
        } else {
            self.settings.package_dir.trim()
        };
        let mut args = vec![subcmd.to_string()];
        if subcmd == "test" && !self.settings.test_flags.trim().is_empty() {
            args.extend(
                self.settings
                    .test_flags
                    .split_whitespace()
                    .map(ToString::to_string),
            );
        }
        args.push(pkg.to_string());

        match host::tools::spawn("go", args.clone(), cwd) {
            Ok(handle) => {
                self.push_log(format!("$ go {}", args.join(" ")));
                self.tasks.push(RunningTask {
                    handle,
                    kind: TaskKind::GoTool,
                    label: format!("go {subcmd}"),
                    buffer: String::new(),
                });
            }
            Err(err) => {
                self.push_log(format!("Failed to launch `go {subcmd}`: {err}"));
            }
        }
    }

    fn start_dlv_dap(&mut self) {
        if let Some(old) = self.dlv_handle.take() {
            let _ = old.kill();
        }
        let cwd = Self::workspace_root();
        let listen = if self.settings.dlv_listen.trim().is_empty() {
            "127.0.0.1:2345"
        } else {
            self.settings.dlv_listen.trim()
        };
        let args = vec!["dap".into(), "--listen".into(), listen.to_string()];
        match host::tools::spawn("dlv", args, cwd) {
            Ok(handle) => {
                self.dlv_handle = Some(handle);
                self.dlv_status = format!("DAP listening on {listen}");
                self.push_log(format!(
                    "Started Delve DAP server (`dlv dap --listen {listen}`)"
                ));
                self.tasks.push(RunningTask {
                    handle,
                    kind: TaskKind::DlvDap,
                    label: "dlv dap".to_string(),
                    buffer: String::new(),
                });
            }
            Err(err) => {
                self.dlv_status = format!("Unavailable: {err}");
                self.push_log(format!("Delve (`dlv`) failed to start: {err}"));
            }
        }
    }

    fn stop_dlv_dap(&mut self) {
        if let Some(h) = self.dlv_handle.take() {
            let _ = h.kill();
            self.tasks.retain(|t| t.handle != h);
            self.dlv_status = "Stopped".to_string();
            self.push_log("Stopped Delve DAP server.");
        }
    }
}

impl Plugin for GoLangPlugin {
    fn init(&mut self) {
        self.settings = host::kv::get_json(KV_SETTINGS_KEY).unwrap_or_default();
        self.probe_toolchain();
        host::log_info("go-lang-rs (Go LSP + Delve DAP) initialized via tul-plugin-sdk");
    }

    fn render(&self, _panel_id: &str) -> UiNode {
        let dlv_running = self.dlv_handle.is_some();
        let log_text = if self.logs.is_empty() {
            "No output yet.".to_string()
        } else {
            self.logs.join("\n")
        };

        UiNode::column(
            8.0,
            8.0,
            vec![
                UiNode::toolbar(vec![
                    UiNode::button("check-tools", "Check Tools"),
                    UiNode::primary_button("run-test", "go test"),
                    UiNode::button("run-vet", "go vet"),
                    UiNode::button("run-build", "go build"),
                    UiNode::button("clear-log", "Clear"),
                ]),
                UiNode::card(
                    8.0,
                    6.0,
                    vec![
                        UiNode::bold_text("GO TOOLCHAIN & LSP / DAP"),
                        UiNode::row(
                            6.0,
                            vec![
                                UiNode::badge(format!("go: {}", self.go_status)),
                                UiNode::badge(format!("LSP (gopls): {}", self.gopls_status)),
                            ],
                        ),
                        UiNode::row(
                            6.0,
                            vec![UiNode::badge(format!("DAP (dlv): {}", self.dlv_status))],
                        ),
                    ],
                ),
                UiNode::card(
                    8.0,
                    6.0,
                    vec![
                        UiNode::bold_text("DELVE GO DEBUGGER (DAP)"),
                        UiNode::row(
                            6.0,
                            vec![
                                UiNode::Button {
                                    id: "dlv-mode-debug".into(),
                                    label: "Mode: debug".into(),
                                    primary: self.settings.dlv_mode == "debug",
                                    disabled: false,
                                },
                                UiNode::Button {
                                    id: "dlv-mode-test".into(),
                                    label: "Mode: test".into(),
                                    primary: self.settings.dlv_mode == "test",
                                    disabled: false,
                                },
                                if dlv_running {
                                    UiNode::primary_button("dlv-stop", "Stop dlv dap")
                                } else {
                                    UiNode::primary_button("dlv-start", "Start dlv dap")
                                },
                            ],
                        ),
                        UiNode::text_input(
                            "go-pkg-input",
                            &self.settings.package_dir,
                            "Go package or file (e.g. . or ./cmd/app)",
                            Some("Run Test"),
                        ),
                    ],
                ),
                UiNode::scroll_column(
                    "go-output-scroll",
                    4.0,
                    vec![UiNode::code_block("go-output-log", log_text, "bash")],
                ),
            ],
        )
    }

    fn on_event(&mut self, event: UiEvent) -> bool {
        match event {
            UiEvent::Click { id } => match id.as_str() {
                "check-tools" => self.probe_toolchain(),
                "run-test" => self.start_go_subcommand("test"),
                "run-vet" => self.start_go_subcommand("vet"),
                "run-build" => self.start_go_subcommand("build"),
                "clear-log" => self.logs.clear(),
                "dlv-mode-debug" => {
                    self.settings.dlv_mode = "debug".to_string();
                    self.save_settings();
                }
                "dlv-mode-test" => {
                    self.settings.dlv_mode = "test".to_string();
                    self.save_settings();
                }
                "dlv-start" => self.start_dlv_dap(),
                "dlv-stop" => self.stop_dlv_dap(),
                _ => return false,
            },
            UiEvent::InputChange { id, value } if id == "go-pkg-input" => {
                self.settings.package_dir = value;
                self.save_settings();
            }
            UiEvent::InputSubmit { id, value } if id == "go-pkg-input" => {
                self.settings.package_dir = value;
                self.save_settings();
                self.start_go_subcommand("test");
            }
            _ => return false,
        }
        true
    }

    fn poll_tick(&mut self) -> bool {
        if self.tasks.is_empty() {
            return false;
        }
        let mut dirty = false;
        let mut completed = Vec::new();
        let mut updates: Vec<(TaskKind, String)> = Vec::new();
        let mut new_logs: Vec<String> = Vec::new();

        for idx in 0..self.tasks.len() {
            let handle = self.tasks[idx].handle;
            match handle.poll_read() {
                Ok(PollChunk::Data(bytes)) => {
                    dirty = true;
                    let chunk = String::from_utf8_lossy(&bytes);
                    self.tasks[idx].buffer.push_str(&chunk);
                    if matches!(self.tasks[idx].kind, TaskKind::GoTool | TaskKind::DlvDap) {
                        for line in chunk.lines() {
                            let trimmed = line.trim_end();
                            if !trimmed.is_empty() {
                                new_logs.push(trimmed.to_string());
                            }
                        }
                    }
                }
                Ok(PollChunk::Pending) => {}
                Ok(PollChunk::Eof) | Err(_) => {
                    dirty = true;
                    completed.push(idx);
                    let out = self.tasks[idx].buffer.trim().to_string();
                    let kind = self.tasks[idx].kind;
                    let label = self.tasks[idx].label.clone();
                    match kind {
                        TaskKind::ProbeGo | TaskKind::ProbeGopls => {
                            let summary =
                                out.lines().next().unwrap_or("Not found").trim().to_string();
                            updates.push((kind, summary));
                        }
                        TaskKind::ProbeDlv => {
                            let summary = out
                                .lines()
                                .find(|l| l.contains("Version:"))
                                .or_else(|| out.lines().next())
                                .unwrap_or("Not installed")
                                .trim()
                                .to_string();
                            updates.push((kind, summary));
                        }
                        TaskKind::GoTool => new_logs.push(format!("[done] {label}")),
                        TaskKind::DlvDap => {
                            updates.push((kind, "Exited".to_string()));
                            new_logs.push("[done] dlv dap exited".to_string());
                        }
                    }
                }
            }
        }

        for idx in completed.into_iter().rev() {
            let t = self.tasks.remove(idx);
            if self.dlv_handle == Some(t.handle) {
                self.dlv_handle = None;
            }
        }
        for (kind, summary) in updates {
            match kind {
                TaskKind::ProbeGo => self.go_status = summary,
                TaskKind::ProbeGopls => self.gopls_status = summary,
                TaskKind::ProbeDlv | TaskKind::DlvDap => self.dlv_status = summary,
                TaskKind::GoTool => {}
            }
        }
        for line in new_logs {
            self.push_log(line);
        }
        dirty
    }
}

export_plugin!(GoLangPlugin);
