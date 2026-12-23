use serde::{Deserialize, Serialize};
use tul_plugin_sdk::host::tools::{PollChunk, ToolHandle};
use tul_plugin_sdk::prelude::*;

const KV_SETTINGS_KEY: &str = "rust_settings_v1";

#[derive(Clone, Serialize, Deserialize)]
struct RustPluginSettings {
    cargo_package: String,
    cargo_extra_args: String,
    rust_backtrace: String,
}

impl Default for RustPluginSettings {
    fn default() -> Self {
        Self {
            cargo_package: String::new(),
            cargo_extra_args: String::new(),
            rust_backtrace: "1".to_string(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TaskKind {
    ProbeRustc,
    ProbeCargo,
    ProbeAnalyzer,
    ProbeLldb,
    CargoTool,
    RustupInstall,
}

struct RunningTask {
    handle: ToolHandle,
    kind: TaskKind,
    label: String,
    buffer: String,
}

pub struct RustLangPlugin {
    settings: RustPluginSettings,
    rustc_status: String,
    cargo_status: String,
    analyzer_status: String,
    lldb_status: String,
    tasks: Vec<RunningTask>,
    logs: Vec<String>,
}

impl Default for RustLangPlugin {
    fn default() -> Self {
        Self {
            settings: RustPluginSettings::default(),
            rustc_status: "Checking…".to_string(),
            cargo_status: "Checking…".to_string(),
            analyzer_status: "Checking…".to_string(),
            lldb_status: "Checking…".to_string(),
            tasks: Vec::new(),
            logs: vec!["Rust Language & Debugger plugin (Rust WASM) ready.".to_string()],
        }
    }
}

impl RustLangPlugin {
    fn workspace_root() -> Option<String> {
        host::context::active()
            .ok()
            .map(|c| c.workspace_root)
            .filter(|s| !s.trim().is_empty())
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
        for (prog, kind, fallback) in [
            ("rustc", TaskKind::ProbeRustc, "Not found"),
            ("cargo", TaskKind::ProbeCargo, "Not found"),
            (
                "rust-analyzer",
                TaskKind::ProbeAnalyzer,
                "Not installed (rustup component add rust-analyzer)",
            ),
            ("lldb-dap", TaskKind::ProbeLldb, "Not found"),
        ] {
            match host::tools::spawn(prog, vec!["--version".into()], cwd.clone()) {
                Ok(handle) => self.tasks.push(RunningTask {
                    handle,
                    kind,
                    label: format!("{prog} --version"),
                    buffer: String::new(),
                }),
                Err(_) => match kind {
                    TaskKind::ProbeRustc => self.rustc_status = fallback.to_string(),
                    TaskKind::ProbeCargo => self.cargo_status = fallback.to_string(),
                    TaskKind::ProbeAnalyzer => self.analyzer_status = fallback.to_string(),
                    TaskKind::ProbeLldb => self.lldb_status = fallback.to_string(),
                    _ => {}
                },
            }
        }
    }

    fn start_cargo_subcommand(&mut self, subcmd: &str) {
        let cwd = Self::workspace_root();
        let mut args = vec![subcmd.to_string()];
        if !self.settings.cargo_package.trim().is_empty() {
            args.push("-p".to_string());
            args.push(self.settings.cargo_package.trim().to_string());
        }
        if !self.settings.cargo_extra_args.trim().is_empty() {
            args.extend(
                self.settings
                    .cargo_extra_args
                    .split_whitespace()
                    .map(ToString::to_string),
            );
        }
        match host::tools::spawn("cargo", args.clone(), cwd) {
            Ok(handle) => {
                self.push_log(format!("$ cargo {}", args.join(" ")));
                self.tasks.push(RunningTask {
                    handle,
                    kind: TaskKind::CargoTool,
                    label: format!("cargo {subcmd}"),
                    buffer: String::new(),
                });
            }
            Err(err) => {
                self.push_log(format!("Failed to launch `cargo {subcmd}`: {err}"));
            }
        }
    }

    fn start_install_rust_analyzer(&mut self) {
        let cwd = Self::workspace_root();
        let args = vec!["component".into(), "add".into(), "rust-analyzer".into()];
        match host::tools::spawn("rustup", args, cwd) {
            Ok(handle) => {
                self.push_log("$ rustup component add rust-analyzer");
                self.tasks.push(RunningTask {
                    handle,
                    kind: TaskKind::RustupInstall,
                    label: "rustup component add rust-analyzer".to_string(),
                    buffer: String::new(),
                });
            }
            Err(err) => {
                self.push_log(format!("Failed to run rustup: {err}"));
            }
        }
    }
}

impl Plugin for RustLangPlugin {
    fn init(&mut self) {
        self.settings = host::kv::get_json(KV_SETTINGS_KEY).unwrap_or_default();
        self.probe_toolchain();
        host::log_info("rust-lang-rs (Rust LSP + LLDB DAP) initialized via tul-plugin-sdk");
    }

    fn on_command(&mut self, command: &str) -> bool {
        match command {
            "rust.check" => {
                self.start_cargo_subcommand("check");
                let _ = host::toast_info("Running `cargo check`…");
                true
            }
            "rust.test" => {
                self.start_cargo_subcommand("test");
                let _ = host::toast_info("Running `cargo test`…");
                true
            }
            "rust.clippy" => {
                self.start_cargo_subcommand("clippy");
                let _ = host::toast_info("Running `cargo clippy`…");
                true
            }
            "rust.build" => {
                self.start_cargo_subcommand("build");
                let _ = host::toast_info("Running `cargo build`…");
                true
            }
            "rust.install_analyzer" => {
                self.start_install_rust_analyzer();
                let _ = host::toast_info("Installing rust-analyzer via rustup…");
                true
            }
            _ => false,
        }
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
                    if matches!(self.tasks[idx].kind, TaskKind::CargoTool | TaskKind::RustupInstall)
                    {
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
                        TaskKind::ProbeRustc
                        | TaskKind::ProbeCargo
                        | TaskKind::ProbeAnalyzer
                        | TaskKind::ProbeLldb => {
                            let summary =
                                out.lines().next().unwrap_or("Not found").trim().to_string();
                            updates.push((kind, summary));
                        }
                        TaskKind::CargoTool | TaskKind::RustupInstall => {
                            new_logs.push(format!("[done] {label}"));
                        }
                    }
                }
            }
        }

        for idx in completed.into_iter().rev() {
            self.tasks.remove(idx);
        }
        for (kind, summary) in updates {
            match kind {
                TaskKind::ProbeRustc => self.rustc_status = summary,
                TaskKind::ProbeCargo => self.cargo_status = summary,
                TaskKind::ProbeAnalyzer => self.analyzer_status = summary,
                TaskKind::ProbeLldb => self.lldb_status = summary,
                _ => {}
            }
        }
        for line in new_logs {
            self.push_log(line);
        }
        dirty
    }
}

export_plugin!(RustLangPlugin);
