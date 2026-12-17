use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::Context;

use crate::protocol::AgentMode;
use crate::runner::SandboxListener;
use crate::studio::debugger::{
    build_cargo_target, discover_cargo_targets, discover_lldb_dap, Breakpoint, CargoDebugTarget,
    DebugConsoleCategory, DebugConsoleLine, DebugEvent, DebugScope, DebugSession,
    DebugSessionStatus, DebugStackFrame, DebugSubTab, DebugTargetKind, DebugThread, DebugVariable,
    WatchItem,
};

use super::project_ops::canonicalize_or_clone;
use super::{capture_frame, StudioState};

impl StudioState {
    pub fn refresh_debug_targets(&mut self, cx: &mut Context<Self>) {
        let root = self.project_root.clone();
        cx.spawn(async move |weak, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { discover_cargo_targets(&root) })
                .await;
            let _ = weak.update(cx, |this, cx| {
                if let Ok(targets) = res {
                    this.debug_targets = targets;
                    if this.debug_selected_target >= this.debug_targets.len() {
                        this.debug_selected_target = 0;
                    }
                    this.notify_debug(cx);
                }
            });
        })
        .detach();
    }

    pub fn select_next_debug_target(&mut self, cx: &mut Context<Self>) {
        if self.debug_targets.is_empty() {
            return;
        }
        self.debug_selected_target = (self.debug_selected_target + 1) % self.debug_targets.len();
        self.notify_debug(cx);
    }

    pub fn push_debug_console(&mut self, category: DebugConsoleCategory, text: impl Into<String>) {
        let text = text.into();
        self.debug_console.push(DebugConsoleLine { category, text });
        if self.debug_console.len() > 2000 {
            let excess = self.debug_console.len() - 2000;
            self.debug_console.drain(..excess);
        }
    }

    pub fn clear_debug_console(&mut self, cx: &mut Context<Self>) {
        self.debug_console.clear();
        self.notify_debug(cx);
    }

    pub fn toggle_breakpoint(&mut self, path: PathBuf, line: u32, cx: &mut Context<Self>) {
        let canon = canonicalize_or_clone(&path);
        let entry = self.debug_breakpoints.entry(canon.clone()).or_default();
        if let Some(pos) = entry.iter().position(|bp| bp.line == line) {
            entry.remove(pos);
            if entry.is_empty() {
                self.debug_breakpoints.remove(&canon);
            }
        } else {
            let id = self.next_breakpoint_id;
            self.next_breakpoint_id += 1;
            entry.push(Breakpoint {
                id,
                path: canon.clone(),
                line,
                enabled: true,
                condition: None,
                verified: false,
                message: None,
            });
            entry.sort_by_key(|bp| bp.line);
        }
        self.debug_breakpoints_rev += 1;
        self.sync_breakpoints_for_file(canon, cx);
        self.save_project_workspace_state(Some(cx));
        self.notify_debug_and_editor(cx);
    }

    pub fn toggle_breakpoint_enabled(&mut self, bp_id: u64, cx: &mut Context<Self>) {
        let mut touched_path = None;
        for (path, list) in &mut self.debug_breakpoints {
            if let Some(bp) = list.iter_mut().find(|b| b.id == bp_id) {
                bp.enabled = !bp.enabled;
                touched_path = Some(path.clone());
                break;
            }
        }
        if let Some(path) = touched_path {
            self.debug_breakpoints_rev += 1;
            self.sync_breakpoints_for_file(path, cx);
            self.notify_debug_and_editor(cx);
        }
    }

    pub fn set_breakpoint_condition(&mut self, bp_id: u64, cond: String, cx: &mut Context<Self>) {
        let mut touched_path = None;
        for (path, list) in &mut self.debug_breakpoints {
            if let Some(bp) = list.iter_mut().find(|b| b.id == bp_id) {
                let trimmed = cond.trim().to_string();
                bp.condition = if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed)
                };
                touched_path = Some(path.clone());
                break;
            }
        }
        if let Some(path) = touched_path {
            self.debug_breakpoints_rev += 1;
            self.sync_breakpoints_for_file(path, cx);
            self.notify_debug_and_editor(cx);
        }
    }

    pub fn remove_breakpoint(&mut self, bp_id: u64, cx: &mut Context<Self>) {
        let mut touched_path = None;
        for (path, list) in &mut self.debug_breakpoints {
            if let Some(pos) = list.iter().position(|b| b.id == bp_id) {
                list.remove(pos);
                touched_path = Some(path.clone());
                break;
            }
        }
        if let Some(path) = touched_path {
            if self
                .debug_breakpoints
                .get(&path)
                .is_some_and(Vec::is_empty)
            {
                self.debug_breakpoints.remove(&path);
            }
            self.debug_breakpoints_rev += 1;
            self.sync_breakpoints_for_file(path, cx);
            self.notify_debug_and_editor(cx);
        }
    }

    pub fn clear_breakpoints(&mut self, cx: &mut Context<Self>) {
        let paths: Vec<PathBuf> = self.debug_breakpoints.keys().cloned().collect();
        self.debug_breakpoints.clear();
        self.debug_breakpoints_rev += 1;
        for path in paths {
            self.sync_breakpoints_for_file(path, cx);
        }
        self.notify_debug_and_editor(cx);
    }

    pub fn toggle_mute_breakpoints(&mut self, cx: &mut Context<Self>) {
        self.debug_breakpoints_muted = !self.debug_breakpoints_muted;
        self.debug_breakpoints_rev += 1;
        let paths: Vec<PathBuf> = self.debug_breakpoints.keys().cloned().collect();
        for path in paths {
            self.sync_breakpoints_for_file(path, cx);
        }
        self.notify_debug_and_editor(cx);
    }

    fn effective_breakpoints_for_file(&self, path: &Path) -> Vec<Breakpoint> {
        let mut list = if self.debug_breakpoints_muted {
            Vec::new()
        } else {
            self.debug_breakpoints.get(path).cloned().unwrap_or_default()
        };
        if let Some((ref temp_path, temp_line)) = self.temp_run_to_cursor {
            if temp_path == path && !list.iter().any(|b| b.line == temp_line && b.enabled) {
                list.push(Breakpoint {
                    id: u64::MAX,
                    path: temp_path.clone(),
                    line: temp_line,
                    enabled: true,
                    condition: None,
                    verified: false,
                    message: None,
                });
            }
        }
        list
    }

    fn sync_breakpoints_for_file(&self, path: PathBuf, cx: &mut Context<Self>) {
        let Some(session) = self.debug_session.clone() else {
            return;
        };
        let bps = self.effective_breakpoints_for_file(&path);
        let path_key = path.clone();
        cx.spawn(async move |weak, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { session.set_breakpoints_for_file(&path, &bps) })
                .await;
            if let Ok(verified) = res {
                let _ = weak.update(cx, |this, cx| {
                    if let Some(list) = this.debug_breakpoints.get_mut(&path_key) {
                        for (line, ok, msg) in verified {
                            for bp in list.iter_mut() {
                                if bp.line == line {
                                    bp.verified = ok;
                                    bp.message = msg.clone();
                                }
                            }
                        }
                    }
                    this.debug_breakpoints_rev += 1;
                    this.notify_debug_and_editor(cx);
                });
            }
        })
        .detach();
    }

    pub fn active_debug_location(&self) -> Option<(PathBuf, u32)> {
        if !self.debug_status.is_paused() {
            return None;
        }
        let idx = self.debug_selected_frame?;
        let frame = self.debug_frames.get(idx)?;
        let path = frame.source_path.as_ref()?;
        if frame.line == 0 {
            return None;
        }
        Some((canonicalize_or_clone(path), frame.line))
    }

    pub fn refresh_inline_debug_decorations(&mut self) {
        self.builtin_editor_decorations.clear();
        let Some((path, line)) = self.active_debug_location() else {
            return;
        };
        let mut pairs = Vec::new();
        for scope in &self.debug_scopes {
            for var in &scope.variables {
                if pairs.len() >= 4 {
                    break;
                }
                if !var.name.starts_with('$') && !var.value.is_empty() {
                    pairs.push(format!("{} = {}", var.name, var.value));
                }
            }
            if pairs.len() >= 4 {
                break;
            }
        }
        if !pairs.is_empty() {
            let mut text = pairs.join(", ");
            if text.chars().count() > 120 {
                text = format!("{}…", text.chars().take(120).collect::<String>());
            }
            self.builtin_editor_decorations.insert(
                path.to_string_lossy().into_owned(),
                vec![tul_plugin_abi::EditorDecoration::InlineText {
                    line,
                    text,
                    tone: "debug".into(),
                }],
            );
        }
    }

    pub fn start_debug(&mut self, cx: &mut Context<Self>) {
        if self.debug_status.is_active() {
            if let Some(session) = self.debug_session.take() {
                session.disconnect();
            }
        }
        if self.settings.auto_open_debugger {
            self.open_or_activate_panel("debugger", "Debugger", cx);
        }

        let Some(target) = self.debug_targets.get(self.debug_selected_target).cloned() else {
            self.debug_status =
                DebugSessionStatus::Error("No Cargo debug targets found in project".to_string());
            self.push_debug_console(
                DebugConsoleCategory::Error,
                "No Cargo bin/example/test targets found in current project root.",
            );
            self.notify_debug(cx);
            return;
        };

        let Some(adapter_path) = discover_lldb_dap() else {
            self.debug_status =
                DebugSessionStatus::Error("lldb-dap not found on system".to_string());
            self.push_debug_console(
                DebugConsoleCategory::Error,
                "Could not find `lldb-dap`, `lldb-vscode`, or `codelldb`. Install Xcode Command Line Tools (`xcode-select --install`).",
            );
            self.notify_debug(cx);
            return;
        };

        self.debug_threads.clear();
        self.debug_selected_thread = None;
        self.debug_frames.clear();
        self.debug_selected_frame = None;
        self.debug_scopes.clear();
        self.debug_eval_result = None;
        self.debug_active_target_label = Some(target.display_label());
        self.debug_status = DebugSessionStatus::Building(target.name.clone());
        self.push_debug_console(
            DebugConsoleCategory::Console,
            format!("Building `{}` via cargo...", target.display_label()),
        );
        self.notify_debug(cx);

        let root = self.project_root.clone();
        let args: Vec<String> = self
            .debug_target_args
            .split_whitespace()
            .map(str::to_string)
            .collect();
        let stop_on_entry = self.debug_stop_on_entry;
        let mut bps_map: HashMap<PathBuf, Vec<Breakpoint>> = HashMap::new();
        if !self.debug_breakpoints_muted {
            for (path, list) in &self.debug_breakpoints {
                bps_map.insert(path.clone(), list.clone());
            }
        }

        cx.spawn(async move |weak, cx| {
            let build_res = cx
                .background_executor()
                .spawn(async move {
                    let (exe, build_logs) = build_cargo_target(&root, &target)?;
                    let session = DebugSession::launch(
                        &adapter_path,
                        &exe,
                        &args,
                        &root,
                        &root,
                        &bps_map,
                        stop_on_entry,
                        &[],
                    )?;
                    Ok::<(Arc<DebugSession>, PathBuf, Vec<String>), String>((
                        session,
                        exe,
                        build_logs,
                    ))
                })
                .await;

            let _ = weak.update(cx, |this, cx| {
                match build_res {
                    Ok((session, exe, build_logs)) => {
                        for line in build_logs {
                            this.push_debug_console(DebugConsoleCategory::Console, line);
                        }
                        this.push_debug_console(
                            DebugConsoleCategory::Console,
                            format!("Launched `{}` under lldb-dap", exe.display()),
                        );
                        let exe_name = exe
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| exe.display().to_string());
                        this.debug_active_target_label = Some(exe_name);
                        this.attach_debug_session(session, cx);
                        this.debug_status = DebugSessionStatus::Running;
                    }
                    Err(err) => {
                        this.debug_status = DebugSessionStatus::Error(err.clone());
                        this.push_debug_console(DebugConsoleCategory::Error, err);
                    }
                }
                this.notify_debug(cx);
            });
        })
        .detach();
    }

    pub fn discover_plugin_dap(&self, language_id: &str) -> Option<(PathBuf, Vec<String>, String)> {
        let pm = self.plugin_manager.lock().ok()?;
        let adapter = pm
            .all_dap_adapters()
            .into_iter()
            .map(|(_, d)| d.clone())
            .find(|d| d.language_id.eq_ignore_ascii_case(language_id))?;

        if let Some(path_var) = std::env::var_os("PATH") {
            for dir in std::env::split_paths(&path_var) {
                let cand = dir.join(&adapter.command);
                if cand.is_file() {
                    return Some((cand, adapter.args, adapter.id));
                }
            }
        }
        let home = std::env::var("HOME").ok();
        let mut candidates = Vec::new();
        for raw in &adapter.fallback_paths {
            if let Some(rest) = raw.strip_prefix("~/") {
                if let Some(ref h) = home {
                    candidates.push(PathBuf::from(h).join(rest));
                }
            } else {
                candidates.push(PathBuf::from(raw));
            }
        }
        if let Some(ref h) = home {
            candidates.push(PathBuf::from(h).join("go/bin").join(&adapter.command));
        }
        for cand in candidates {
            if cand.is_file() {
                return Some((cand, adapter.args, adapter.id));
            }
        }
        None
    }

    pub fn debug_active_context(&mut self, cx: &mut Context<Self>) {
        if let Some(cfg) = self.run_configs.active_config().cloned()
            && let crate::studio::run_configs::RunConfigKind::Debug {
                binary,
                args,
                cwd,
                stop_on_entry,
            } = cfg.kind
        {
            let target_path = PathBuf::from(&binary);
            let is_go_target = target_path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("go"))
                || target_path.join("go.mod").is_file();
            if is_go_target {
                let cwd_override = cwd
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .map(PathBuf::from);
                self.start_go_debug_session(target_path, cwd_override, args, stop_on_entry, cx);
                return;
            }
        }

        if let Some(active_path) = self.active_file_path.clone()
            && active_path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("go"))
            && self.discover_plugin_dap("go").is_some()
        {
            self.start_go_debug_session(active_path, None, Vec::new(), self.debug_stop_on_entry, cx);
            return;
        }

        self.launch_with_debugger(cx);
    }

    pub fn start_go_debug_session(
        &mut self,
        program_path: PathBuf,
        cwd_override: Option<PathBuf>,
        args: Vec<String>,
        stop_on_entry: bool,
        cx: &mut Context<Self>,
    ) {
        if self.settings.auto_open_debugger {
            self.open_or_activate_panel("debugger", "Debugger", cx);
        }
        let Some((adapter_path, adapter_args, adapter_id)) = self.discover_plugin_dap("go") else {
            let msg = "Delve (`dlv`) DAP adapter not found. Install: go install github.com/go-delve/delve/cmd/dlv@latest".to_string();
            self.debug_status = DebugSessionStatus::Error(msg.clone());
            self.push_debug_console(DebugConsoleCategory::Error, msg);
            self.notify_debug(cx);
            return;
        };

        self.debug_threads.clear();
        self.debug_selected_thread = None;
        self.debug_frames.clear();
        self.debug_selected_frame = None;
        self.debug_scopes.clear();
        self.debug_eval_result = None;
        let label = program_path
            .strip_prefix(&self.project_root)
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| {
                program_path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| program_path.display().to_string())
            });
        self.debug_active_target_label = Some(label.clone());
        self.last_debug_launch = Some(crate::studio::state::LastDebugLaunch::GoProgram {
            program: program_path.clone(),
            args: args.clone(),
            cwd: cwd_override.clone(),
            stop_on_entry,
        });
        self.debug_status = DebugSessionStatus::Building(label.clone());
        self.push_debug_console(
            DebugConsoleCategory::Console,
            format!("Starting Delve DAP (`{}`) for `{label}`...", adapter_path.display()),
        );
        self.notify_debug(cx);

        let cwd = cwd_override.unwrap_or_else(|| {
            if program_path.is_dir() {
                program_path.clone()
            } else {
                program_path
                    .parent()
                    .map(PathBuf::from)
                    .unwrap_or_else(|| self.project_root.clone())
            }
        });
        let root = self.project_root.clone();
        let mut bps_map: HashMap<PathBuf, Vec<Breakpoint>> = HashMap::new();
        if !self.debug_breakpoints_muted {
            for (path, list) in &self.debug_breakpoints {
                bps_map.insert(path.clone(), list.clone());
            }
        }
        let launch_args = serde_json::json!({
            "request": "launch",
            "mode": "debug",
            "program": program_path.to_string_lossy(),
            "args": args,
            "cwd": cwd.to_string_lossy(),
            "stopOnEntry": stop_on_entry,
        });

        cx.spawn(async move |weak, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    DebugSession::launch_with_adapter(
                        &adapter_path,
                        &adapter_args,
                        &adapter_id,
                        launch_args,
                        &cwd,
                        &root,
                        &bps_map,
                    )
                })
                .await;

            let _ = weak.update(cx, |this, cx| {
                match res {
                    Ok(session) => {
                        this.push_debug_console(
                            DebugConsoleCategory::Console,
                            format!("Launched `{label}` under Delve DAP"),
                        );
                        this.attach_debug_session(session, cx);
                        this.debug_status = DebugSessionStatus::Running;
                    }
                    Err(err) => {
                        this.debug_status = DebugSessionStatus::Error(err.clone());
                        this.push_debug_console(DebugConsoleCategory::Error, err);
                    }
                }
                this.notify_debug(cx);
            });
        })
        .detach();
    }

    pub fn debug_resume(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.debug_session.clone() else {
            return;
        };
        let tid = self.debug_selected_thread.unwrap_or(1);
        self.debug_status = DebugSessionStatus::Running;
        self.notify_debug(cx);
        cx.spawn(async move |weak, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { session.continue_exec(tid) })
                .await;
            if let Err(err) = res {
                let _ = weak.update(cx, |this, cx| {
                    this.push_debug_console(DebugConsoleCategory::Error, err);
                    this.notify_debug(cx);
                });
            }
        })
        .detach();
    }

    pub fn debug_pause(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.debug_session.clone() else {
            return;
        };
        let tid = self.debug_selected_thread.unwrap_or(1);
        cx.spawn(async move |weak, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { session.pause(tid) })
                .await;
            if let Err(err) = res {
                let _ = weak.update(cx, |this, cx| {
                    this.push_debug_console(DebugConsoleCategory::Error, err);
                    this.notify_debug(cx);
                });
            }
        })
        .detach();
    }

    pub fn debug_stop(&mut self, cx: &mut Context<Self>) {
        if let Some(flag) = self.pending_sandbox_cancel.take() {
            flag.store(true, Ordering::Relaxed);
        }
        if let Some(session) = self.debug_session.take() {
            cx.background_executor()
                .spawn(async move {
                    session.disconnect();
                })
                .detach();
        }
        self.temp_run_to_cursor = None;
        self.debug_status = DebugSessionStatus::Terminated(None);
        self.debug_threads.clear();
        self.debug_selected_thread = None;
        self.debug_frames.clear();
        self.debug_selected_frame = None;
        self.debug_scopes.clear();
        self.push_debug_console(DebugConsoleCategory::Console, "Debug session stopped.");
        self.notify_debug(cx);
    }

    pub fn rerun_last_debug_binary(&mut self, cx: &mut Context<Self>) {
        match self.last_debug_launch.clone() {
            Some(crate::studio::state::LastDebugLaunch::GoProgram {
                program,
                args,
                cwd,
                stop_on_entry,
            }) => {
                self.start_go_debug_session(program, cwd, args, stop_on_entry, cx);
            }
            Some(crate::studio::state::LastDebugLaunch::NativeBinary {
                program,
                args,
                cwd,
                stop_on_entry,
            }) => {
                self.custom_program = program.to_string_lossy().into_owned();
                self.custom_args = args.join(" ");
                self.custom_cwd = cwd
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_default();
                self.debug_stop_on_entry = stop_on_entry;
                self.launch_with_debugger(cx);
            }
            None => {
                self.debug_active_context(cx);
            }
        }
    }

    pub fn debug_restart(&mut self, cx: &mut Context<Self>) {
        self.debug_stop(cx);
        self.rerun_last_debug_binary(cx);
    }

    pub fn launch_with_debugger(&mut self, cx: &mut Context<Self>) {
        if self.is_busy || self.is_running_script {
            return;
        }
        self.stop_live_profiling(cx);

        let args_vec: Vec<String> = self
            .custom_args
            .split_whitespace()
            .map(ToString::to_string)
            .collect();
        let cwd_opt = (!self.custom_cwd.trim().is_empty()).then(|| PathBuf::from(&self.custom_cwd));
        self.last_debug_launch = Some(crate::studio::state::LastDebugLaunch::NativeBinary {
            program: PathBuf::from(&self.custom_program),
            args: args_vec,
            cwd: cwd_opt,
            stop_on_entry: self.debug_stop_on_entry,
        });

        let cfg = match self.selected_preset.build_launch_config(
            &self.custom_program,
            &self.custom_args,
            &self.custom_cwd,
            (self.viewport_w, self.viewport_h),
        ) {
            Ok(c) => c,
            Err(err) => {
                self.last_error = Some(err.clone());
                self.status_text = format!("Config error: {err}");
                self.notify_debug(cx);
                return;
            }
        };

        let Some(adapter_path) = discover_lldb_dap() else {
            let err = "Could not find `lldb-dap`, `lldb-vscode`, or `codelldb`. Install Xcode Command Line Tools (`xcode-select --install`).".to_string();
            self.last_error = Some(err.clone());
            self.debug_status = DebugSessionStatus::Error("lldb-dap not found on system".to_string());
            self.status_text = "Debugger unavailable: lldb-dap not found".to_string();
            self.push_debug_console(DebugConsoleCategory::Error, err);
            self.notify_debug(cx);
            return;
        };

        let sandbox_listener = match SandboxListener::bind(cfg.default_timeout) {
            Ok(l) => l,
            Err(err) => {
                self.last_error = Some(err.clone());
                self.status_text = format!("IPC bind error: {err}");
                self.notify_debug(cx);
                return;
            }
        };

        if let Some(flag) = self.pending_sandbox_cancel.take() {
            flag.store(true, Ordering::Relaxed);
        }
        let old_session = self.session.take();
        let old_dbg = self.debug_session.take();

        self.repl = None;
        self.repl_busy = false;
        self.last_launched_with_debugger = true;
        self.is_busy = true;
        self.last_error = None;
        self.agent_mode = AgentMode::Idle;
        self.windows.clear();
        self.snapshot = None;
        self.selected_element = None;
        self.selected_locator = None;
        self.hovered_element = None;
        self.debug_threads.clear();
        self.debug_selected_thread = None;
        self.debug_frames.clear();
        self.debug_selected_frame = None;
        self.debug_scopes.clear();
        self.debug_eval_result = None;

        let preset_label = self.selected_preset.label();
        self.debug_status = DebugSessionStatus::Building(preset_label.to_string());
        self.status_text = format!("Launching {preset_label} with debugger...");
        if self.settings.auto_open_debugger {
            self.open_or_activate_panel("debugger", "Debugger", cx);
        }
        self.push_debug_console(
            DebugConsoleCategory::Console,
            format!(
                "Launching `{}` under lldb-dap (IPC on {})...",
                cfg.program,
                sandbox_listener.listen_addr()
            ),
        );
        self.notify_debug(cx);

        let mut env_vars = cfg.env.clone();
        env_vars.extend(sandbox_listener.env_vars(cfg.viewport));

        let mut bps_map: HashMap<PathBuf, Vec<Breakpoint>> = HashMap::new();
        if !self.debug_breakpoints_muted {
            for (path, list) in &self.debug_breakpoints {
                bps_map.insert(path.clone(), list.clone());
            }
        }
        let project_root = self.project_root.clone();
        let cwd = cfg.working_dir.clone().unwrap_or_else(|| project_root.clone());
        let stop_on_entry = self.debug_stop_on_entry;
        let include_shot = self.live_preview_enabled;

        cx.spawn(async move |weak, cx| {
            let launch_res = cx
                .background_executor()
                .spawn(async move {
                    if let Some(old) = old_session {
                        old.shutdown();
                    }
                    if let Some(old_d) = old_dbg {
                        old_d.disconnect();
                    }

                    let (exe_path, prog_args, build_logs) =
                        resolve_launch_config_executable(&project_root, &cfg)?;
                    let dbg = DebugSession::launch(
                        &adapter_path,
                        &exe_path,
                        &prog_args,
                        &cwd,
                        &project_root,
                        &bps_map,
                        stop_on_entry,
                        &env_vars,
                    )?;
                    Ok::<_, String>((dbg, exe_path, build_logs))
                })
                .await;

            let mut next_accept = None;
            let _ = weak.update(cx, |this, cx| {
                this.is_busy = false;
                match launch_res {
                    Ok((dbg_session, exe_path, build_logs)) => {
                        for line in build_logs {
                            this.push_debug_console(DebugConsoleCategory::Console, line);
                        }
                        let exe_name = exe_path
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| exe_path.display().to_string());
                        this.push_debug_console(
                            DebugConsoleCategory::Console,
                            format!("Debugging `{}` under lldb-dap", exe_path.display()),
                        );
                        this.debug_active_target_label = Some(exe_name.clone());
                        this.attach_debug_session(dbg_session, cx);
                        this.debug_status = DebugSessionStatus::Running;
                        this.status_text =
                            format!("Debugging {exe_name} — waiting for DevTools IPC...");

                        let cancel_flag = Arc::new(AtomicBool::new(false));
                        this.pending_sandbox_cancel = Some(cancel_flag.clone());
                        next_accept = Some(cancel_flag);
                    }
                    Err(err) => {
                        this.last_error = Some(err.clone());
                        this.debug_status = DebugSessionStatus::Error(err.clone());
                        this.status_text = format!("Debug launch failed: {err}");
                        this.push_debug_console(DebugConsoleCategory::Error, err);
                    }
                }
                this.notify_debug(cx);
            });

            if let Some(cancel_flag) = next_accept {
                let cancel_check = cancel_flag.clone();
                let ipc_res = cx
                    .background_executor()
                    .spawn(async move {
                        let session = Arc::new(
                            sandbox_listener.accept(Duration::from_secs(300), cancel_flag)?,
                        );
                        let frame_res = capture_frame(&session, 0, include_shot);
                        if let Err(ref err) = frame_res {
                            session.push_studio_log(format!("Initial capture failed: {err}"));
                        }
                        Ok::<_, String>((session, frame_res))
                    })
                    .await;

                let _ = weak.update(cx, |this, cx| {
                    this.pending_sandbox_cancel = None;
                    if cancel_check.load(Ordering::Relaxed) {
                        return;
                    }
                    match ipc_res {
                        Ok((session, frame_res)) => {
                            this.status_text = format!(
                                "Connected (Debugging): {} (pid {})",
                                session.app_name(),
                                session.app_pid()
                            );
                            this.active_window_index = 0;
                            this.logs = session.logs();
                            this.last_polled_log_count = this.logs.len();
                            this.last_polled_log_tail_ms = this.logs.last().map(|e| e.timestamp_ms);
                            this.session = Some(session);
                            match frame_res {
                                Ok(f) => this.apply_captured_frame(f, cx),
                                Err(err) => this.last_error = Some(err),
                            }
                        }
                        Err(err) => {
                            if this.debug_session.is_some() {
                                this.push_debug_console(
                                    DebugConsoleCategory::Console,
                                    format!("DevTools IPC note: {err}"),
                                );
                            }
                        }
                    }
                    this.notify_debug(cx);
                });
            }
        })
        .detach();
    }

    pub fn debug_step_over(&mut self, cx: &mut Context<Self>) {
        self.run_step_op("step_over", cx, |s, tid| s.step_over(tid));
    }

    pub fn debug_step_into(&mut self, cx: &mut Context<Self>) {
        self.run_step_op("step_into", cx, |s, tid| s.step_into(tid));
    }

    pub fn debug_step_out(&mut self, cx: &mut Context<Self>) {
        self.run_step_op("step_out", cx, |s, tid| s.step_out(tid));
    }

    fn run_step_op(
        &mut self,
        _label: &'static str,
        cx: &mut Context<Self>,
        op: impl FnOnce(&DebugSession, i64) -> Result<(), String> + Send + 'static,
    ) {
        let Some(session) = self.debug_session.clone() else {
            return;
        };
        let tid = self.debug_selected_thread.unwrap_or(1);
        self.debug_status = DebugSessionStatus::Running;
        self.notify_debug(cx);
        cx.spawn(async move |weak, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { op(&session, tid) })
                .await;
            if let Err(err) = res {
                let _ = weak.update(cx, |this, cx| {
                    this.push_debug_console(DebugConsoleCategory::Error, err);
                    this.notify_debug(cx);
                });
            }
        })
        .detach();
    }

    pub fn debug_run_to_cursor(&mut self, path: PathBuf, line: u32, cx: &mut Context<Self>) {
        let canon = canonicalize_or_clone(&path);
        let Some(session) = self.debug_session.clone() else {
            self.toggle_breakpoint(canon, line, cx);
            self.start_debug(cx);
            return;
        };
        self.temp_run_to_cursor = Some((canon.clone(), line));
        let bps = self.effective_breakpoints_for_file(&canon);
        let tid = self.debug_selected_thread.unwrap_or(1);
        self.debug_status = DebugSessionStatus::Running;
        self.notify_debug(cx);
        cx.spawn(async move |weak, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    session.set_breakpoints_for_file(&canon, &bps)?;
                    session.continue_exec(tid)
                })
                .await;
            if let Err(err) = res {
                let _ = weak.update(cx, |this, cx| {
                    this.push_debug_console(DebugConsoleCategory::Error, err);
                    this.notify_debug(cx);
                });
            }
        })
        .detach();
    }

    pub fn debug_select_thread(&mut self, thread_id: i64, cx: &mut Context<Self>) {
        self.debug_selected_thread = Some(thread_id);
        self.refresh_stopped_state(thread_id, cx);
    }

    pub fn debug_select_frame(&mut self, frame_idx: usize, cx: &mut Context<Self>) {
        let Some(frame) = self.debug_frames.get(frame_idx).cloned() else {
            return;
        };
        self.debug_selected_frame = Some(frame_idx);
        if let Some(ref path) = frame.source_path {
            if frame.line > 0 {
                let line0 = frame.line.saturating_sub(1);
                let col0 = frame.column.saturating_sub(1);
                self.open_file_in_workspace(path.clone(), Some((line0, col0)), cx);
            }
        }
        let Some(session) = self.debug_session.clone() else {
            self.notify_debug(cx);
            return;
        };
        let frame_id = frame.id;
        let watch_exprs: Vec<String> = self
            .debug_watches
            .iter()
            .map(|w| w.expression.clone())
            .collect();
        cx.spawn(async move |weak, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let scopes = session.scopes(frame_id)?;
                    let watches = eval_watch_items(&session, &watch_exprs, frame_id);
                    Ok::<_, String>((scopes, watches))
                })
                .await;
            if let Ok((scopes, watches)) = res {
                let _ = weak.update(cx, |this, cx| {
                    this.debug_scopes = scopes;
                    this.debug_watches = watches;
                    this.notify_debug(cx);
                });
            }
        })
        .detach();
    }

    pub fn debug_toggle_expand_variable(
        &mut self,
        scope_idx: usize,
        path_indices: Vec<usize>,
        cx: &mut Context<Self>,
    ) {
        let is_paused = self.debug_status.is_paused();
        let Some(scope) = self.debug_scopes.get_mut(scope_idx) else {
            return;
        };
        let Some(var) = resolve_var_mut(&mut scope.variables, &path_indices) else {
            return;
        };
        if var.variables_reference <= 0 && var.children.is_empty() {
            return;
        }
        if var.expanded {
            var.expanded = false;
            self.notify_debug(cx);
            return;
        }
        if var.children_loaded || var.variables_reference <= 0 {
            var.expanded = true;
            self.notify_debug(cx);
            return;
        }
        if !is_paused {
            return;
        }
        var.expanded = true;
        let var_ref = var.variables_reference;
        let Some(session) = self.debug_session.clone() else {
            return;
        };
        self.notify_debug(cx);
        cx.spawn(async move |weak, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { session.variables(var_ref) })
                .await;
            let _ = weak.update(cx, |this, cx| {
                if let Some(scope) = this.debug_scopes.get_mut(scope_idx)
                    && let Some(target) = resolve_var_mut(&mut scope.variables, &path_indices)
                    && target.variables_reference == var_ref
                {
                    match res {
                        Ok(children) => {
                            target.children = children;
                            target.children_loaded = true;
                            target.expanded = true;
                        }
                        Err(err) => {
                            target.expanded = false;
                            this.push_debug_console(DebugConsoleCategory::Error, err);
                        }
                    }
                    this.notify_debug(cx);
                }
            });
        })
        .detach();
    }

    pub fn debug_toggle_expand_watch(
        &mut self,
        watch_idx: usize,
        path_indices: Vec<usize>,
        cx: &mut Context<Self>,
    ) {
        let is_paused = self.debug_status.is_paused();
        let Some(watch) = self.debug_watches.get_mut(watch_idx) else {
            return;
        };

        let var_ref = if path_indices.is_empty() {
            if watch.variables_reference <= 0 && watch.children.is_empty() {
                return;
            }
            if watch.expanded {
                watch.expanded = false;
                self.notify_debug(cx);
                return;
            }
            if watch.children_loaded || watch.variables_reference <= 0 {
                watch.expanded = true;
                self.notify_debug(cx);
                return;
            }
            if !is_paused {
                return;
            }
            watch.expanded = true;
            watch.variables_reference
        } else {
            let Some(var) = resolve_var_mut(&mut watch.children, &path_indices) else {
                return;
            };
            if var.variables_reference <= 0 && var.children.is_empty() {
                return;
            }
            if var.expanded {
                var.expanded = false;
                self.notify_debug(cx);
                return;
            }
            if var.children_loaded || var.variables_reference <= 0 {
                var.expanded = true;
                self.notify_debug(cx);
                return;
            }
            if !is_paused {
                return;
            }
            var.expanded = true;
            var.variables_reference
        };

        let Some(session) = self.debug_session.clone() else {
            return;
        };
        self.notify_debug(cx);
        cx.spawn(async move |weak, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { session.variables(var_ref) })
                .await;
            let _ = weak.update(cx, |this, cx| {
                if let Some(watch) = this.debug_watches.get_mut(watch_idx) {
                    if path_indices.is_empty() {
                        if watch.variables_reference == var_ref {
                            match res {
                                Ok(children) => {
                                    watch.children = children;
                                    watch.children_loaded = true;
                                    watch.expanded = true;
                                }
                                Err(err) => {
                                    watch.expanded = false;
                                    this.push_debug_console(DebugConsoleCategory::Error, err);
                                }
                            }
                            this.notify_debug(cx);
                        }
                    } else if let Some(target) = resolve_var_mut(&mut watch.children, &path_indices)
                        && target.variables_reference == var_ref
                    {
                        match res {
                            Ok(children) => {
                                target.children = children;
                                target.children_loaded = true;
                                target.expanded = true;
                            }
                            Err(err) => {
                                target.expanded = false;
                                this.push_debug_console(DebugConsoleCategory::Error, err);
                            }
                        }
                        this.notify_debug(cx);
                    }
                }
            });
        })
        .detach();
    }

    pub fn debug_add_watch(&mut self, expr: String, cx: &mut Context<Self>) {
        let trimmed = expr.trim().to_string();
        if trimmed.is_empty() {
            return;
        }
        if !self.debug_watches.iter().any(|w| w.expression == trimmed) {
            self.debug_watches.push(WatchItem {
                expression: trimmed.clone(),
                value: "<not evaluated>".to_string(),
                ty: None,
                variables_reference: 0,
                expanded: false,
                children: Vec::new(),
                children_loaded: false,
                is_error: false,
            });
        }
        let frame_id = self
            .debug_selected_frame
            .and_then(|idx| self.debug_frames.get(idx))
            .map(|f| f.id);
        let Some(session) = self.debug_session.clone() else {
            self.notify_debug(cx);
            return;
        };
        cx.spawn(async move |weak, cx| {
            let eval_expr = trimmed.clone();
            let res = cx
                .background_executor()
                .spawn(async move { session.evaluate(&eval_expr, frame_id, "watch") })
                .await;
            let _ = weak.update(cx, |this, cx| {
                if let Some(item) = this
                    .debug_watches
                    .iter_mut()
                    .find(|w| w.expression == trimmed)
                {
                    match res {
                        Ok((val, ty, var_ref)) => {
                            item.value = val;
                            item.ty = ty;
                            item.variables_reference = var_ref;
                            item.children.clear();
                            item.children_loaded = false;
                            item.expanded = false;
                            item.is_error = false;
                        }
                        Err(err) => {
                            item.value = err;
                            item.ty = None;
                            item.variables_reference = 0;
                            item.children.clear();
                            item.children_loaded = false;
                            item.expanded = false;
                            item.is_error = true;
                        }
                    }
                }
                this.notify_debug(cx);
            });
        })
        .detach();
    }

    pub fn debug_remove_watch(&mut self, idx: usize, cx: &mut Context<Self>) {
        if idx < self.debug_watches.len() {
            self.debug_watches.remove(idx);
            self.notify_debug(cx);
        }
    }

    pub fn debug_evaluate_expression(
        &mut self,
        expr: String,
        is_repl: bool,
        cx: &mut Context<Self>,
    ) {
        let trimmed = expr.trim().to_string();
        if trimmed.is_empty() {
            return;
        }
        if is_repl {
            self.push_debug_console(DebugConsoleCategory::Command, format!("> {trimmed}"));
        }
        let Some(session) = self.debug_session.clone() else {
            let msg = "No active debug session".to_string();
            if is_repl {
                self.push_debug_console(DebugConsoleCategory::Error, msg);
            } else {
                self.debug_eval_result = Some((msg, true));
            }
            self.notify_debug(cx);
            return;
        };
        let frame_id = self
            .debug_selected_frame
            .and_then(|idx| self.debug_frames.get(idx))
            .map(|f| f.id);
        let context = if is_repl { "repl" } else { "watch" };
        cx.spawn(async move |weak, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { session.evaluate(&trimmed, frame_id, context) })
                .await;
            let _ = weak.update(cx, |this, cx| {
                match res {
                    Ok((val, ty, _var_ref)) => {
                        let formatted = match ty {
                            Some(t) if !t.is_empty() => format!("{val} ({t})"),
                            _ => val,
                        };
                        if is_repl {
                            this.push_debug_console(DebugConsoleCategory::Console, formatted);
                        } else {
                            this.debug_eval_result = Some((formatted, false));
                        }
                    }
                    Err(err) => {
                        if is_repl {
                            this.push_debug_console(DebugConsoleCategory::Error, err);
                        } else {
                            this.debug_eval_result = Some((err, true));
                        }
                    }
                }
                this.notify_debug(cx);
            });
        })
        .detach();
    }

    fn refresh_stopped_state(&mut self, thread_id: i64, cx: &mut Context<Self>) {
        let Some(session) = self.debug_session.clone() else {
            return;
        };
        let watch_exprs: Vec<String> = self
            .debug_watches
            .iter()
            .map(|w| w.expression.clone())
            .collect();
        cx.spawn(async move |weak, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let threads = session.threads().unwrap_or_default();
                    let frames = session.stack_trace(thread_id).unwrap_or_default();
                    let best_idx = frames
                        .iter()
                        .position(|f| !f.is_library && f.source_path.is_some())
                        .or_else(|| if frames.is_empty() { None } else { Some(0) });
                    let (scopes, watches) = if let Some(idx) = best_idx {
                        let fid = frames[idx].id;
                        let scopes = session.scopes(fid).unwrap_or_default();
                        let watches = eval_watch_items(&session, &watch_exprs, fid);
                        (scopes, watches)
                    } else {
                        (Vec::new(), Vec::new())
                    };
                    (threads, frames, best_idx, scopes, watches)
                })
                .await;

            let _ = weak.update(cx, |this, cx| {
                if !this.debug_status.is_paused() {
                    return;
                }
                let (threads, frames, best_idx, scopes, watches) = res;
                this.debug_threads = threads;
                this.debug_selected_thread = Some(thread_id);
                this.debug_frames = frames;
                this.debug_selected_frame = best_idx;
                this.debug_scopes = scopes;
                if !watches.is_empty() {
                    this.debug_watches = watches;
                }
                if let Some(idx) = best_idx {
                    if let Some(frame) = this.debug_frames.get(idx).cloned() {
                        if let Some(path) = frame.source_path {
                            if frame.line > 0 {
                                let line0 = frame.line.saturating_sub(1);
                                let col0 = frame.column.saturating_sub(1);
                                this.open_file_in_workspace(path, Some((line0, col0)), cx);
                            }
                        }
                    }
                }
                this.notify_debug(cx);
            });
        })
        .detach();
    }

    pub(super) fn attach_debug_session(
        &mut self,
        session: Arc<DebugSession>,
        cx: &mut Context<Self>,
    ) {
        self.debug_session = Some(session.clone());
        cx.spawn(async move |weak, cx| {
            while let Ok(first) = session.recv_event().await {
                let mut batch = vec![first];
                batch.extend(session.drain_events());
                if weak
                    .update(cx, |this, cx| this.apply_debug_events(batch, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    pub fn poll_debug_events(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.debug_session.clone() else {
            return;
        };
        let events = session.drain_events();
        self.apply_debug_events(events, cx);
    }

    pub fn apply_debug_events(&mut self, events: Vec<DebugEvent>, cx: &mut Context<Self>) {
        if events.is_empty() {
            return;
        }
        let mut stopped_tid: Option<i64> = None;
        for ev in events {
            match ev {
                DebugEvent::Stopped { thread_id, reason } => {
                    self.debug_status = DebugSessionStatus::Paused {
                        reason: reason.clone(),
                        thread_id,
                    };
                    self.debug_sub_tab = DebugSubTab::Debugger;
                    if let Some((temp_path, _)) = self.temp_run_to_cursor.take() {
                        self.sync_breakpoints_for_file(temp_path, cx);
                    }
                    self.push_debug_console(
                        DebugConsoleCategory::Console,
                        format!("Paused ({reason}) on thread {thread_id}"),
                    );
                    stopped_tid = Some(thread_id);
                }
                DebugEvent::Continued { .. } => {
                    self.debug_status = DebugSessionStatus::Running;
                }
                DebugEvent::Output { category, text } => {
                    for line in text.lines() {
                        self.push_debug_console(category, line);
                    }
                }
                DebugEvent::BreakpointVerified {
                    path,
                    line,
                    verified,
                    message,
                } => {
                    if let Some(line_num) = line {
                        let canon_opt = path.as_deref().map(canonicalize_or_clone);
                        for (bp_path, list) in &mut self.debug_breakpoints {
                            if canon_opt.as_ref().is_none_or(|c| c == bp_path) {
                                for bp in list.iter_mut() {
                                    if bp.line == line_num {
                                        bp.verified = verified;
                                        bp.message = message.clone();
                                    }
                                }
                            }
                        }
                        self.debug_breakpoints_rev += 1;
                    }
                }
                DebugEvent::Exited { exit_code } => {
                    self.debug_status = DebugSessionStatus::Terminated(exit_code);
                    self.push_debug_console(
                        DebugConsoleCategory::Console,
                        format!("Process exited with code {:?}", exit_code.unwrap_or(0)),
                    );
                }
                DebugEvent::Terminated => {
                    if !matches!(self.debug_status, DebugSessionStatus::Terminated(_)) {
                        self.debug_status = DebugSessionStatus::Terminated(None);
                    }
                    self.debug_session = None;
                    self.debug_threads.clear();
                    self.debug_selected_thread = None;
                    self.debug_frames.clear();
                    self.debug_selected_frame = None;
                    self.debug_scopes.clear();
                }
            }
        }
        if let Some(tid) = stopped_tid {
            self.refresh_stopped_state(tid, cx);
        }
        self.notify_debug_and_editor(cx);
    }

    pub fn debug_load_mock_state(
        &mut self,
        args: &serde_json::Value,
        cx: &mut Context<Self>,
    ) -> serde_json::Value {
        let expand_all = args
            .get("expand_all")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);

        self.open_or_activate_panel("debugger", "Debugger", cx);
        self.debug_sub_tab = DebugSubTab::Debugger;
        self.debug_status = DebugSessionStatus::Paused {
            reason: "breakpoint".to_string(),
            thread_id: 1421851,
        };
        self.debug_selected_thread = Some(1421851);
        self.debug_selected_frame = Some(0);
        self.debug_eval_result = args
            .get("eval_result")
            .and_then(|v| v.as_str())
            .map(|s| {
                let is_err = args
                    .get("eval_is_error")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                (s.to_string(), is_err)
            });

        self.debug_threads = vec![
            DebugThread { id: 1421851, name: "main".to_string() },
            DebugThread { id: 1421927, name: "Thread 2 Queue: com.apple.coreanimation.CAMachPortUtilReplyQueue (serial)".to_string() },
            DebugThread { id: 1421928, name: "Thread 3".to_string() },
            DebugThread { id: 1421937, name: "Thread 4".to_string() },
            DebugThread { id: 1421938, name: "Thread 5 Queue: com.apple.NSXPCConnection.user.endpoint.NSRemoteView.TUICursorUIViewService (serial)".to_string() },
            DebugThread { id: 1421939, name: "com.apple.NSEventThread".to_string() },
            DebugThread { id: 1421948, name: "tul-studio-agent-tcp".to_string() },
            DebugThread { id: 1421949, name: "tul-studio-agent-writer".to_string() },
            DebugThread { id: 1422517, name: "Thread 9 Queue: com.apple.runningboardservices.connection.incoming (serial)".to_string() },
            DebugThread { id: 1422518, name: "Thread 10".to_string() },
            DebugThread { id: 1422618, name: "Thread 11".to_string() },
        ];

        self.debug_frames = vec![
            DebugStackFrame {
                id: 1,
                name: "gpui_component::color_picker::ColorPickerState::update_color".to_string(),
                source_path: Some(PathBuf::from("crates/tul-demo/src/main.rs")),
                source_name: Some("main.rs".to_string()),
                line: 142,
                column: 9,
                is_library: false,
            },
            DebugStackFrame {
                id: 2,
                name: "tul_demo::components::palette::PalettePanel::render::{{closure}}::<gpui::app::Context<PalettePanel>>".to_string(),
                source_path: Some(PathBuf::from("crates/tul-demo/src/components/generic.rs")),
                source_name: Some("generic.rs".to_string()),
                line: 88,
                column: 5,
                is_library: false,
            },
            DebugStackFrame {
                id: 3,
                name: "gpui::window::Window::draw_roots_and_layers".to_string(),
                source_path: None,
                source_name: Some("window.rs".to_string()),
                line: 2114,
                column: 12,
                is_library: true,
            },
            DebugStackFrame {
                id: 4,
                name: "gpui::platform::mac::dispatcher::MacDispatcher::dispatch_on_main_thread".to_string(),
                source_path: None,
                source_name: Some("dispatcher.rs".to_string()),
                line: 309,
                column: 1,
                is_library: true,
            },
            DebugStackFrame {
                id: 5,
                name: "tul_demo::main".to_string(),
                source_path: Some(PathBuf::from("crates/tul-demo/src/main.rs")),
                source_name: Some("main.rs".to_string()),
                line: 45,
                column: 5,
                is_library: false,
            },
        ];

        let color_struct = DebugVariable {
            name: "color".to_string(),
            value: "Hsla { h: 0.61, s: 0.85, l: 0.56, a: 1.0 }".to_string(),
            ty: Some("gpui::color::Hsla".to_string()),
            variables_reference: 102,
            evaluate_name: Some("s.color".to_string()),
            expanded: expand_all,
            children_loaded: true,
            children: vec![
                DebugVariable {
                    name: "h".to_string(),
                    value: "0.61".to_string(),
                    ty: Some("f32".to_string()),
                    variables_reference: 0,
                    evaluate_name: Some("s.color.h".to_string()),
                    expanded: false,
                    children: Vec::new(),
                    children_loaded: false,
                },
                DebugVariable {
                    name: "s".to_string(),
                    value: "0.85".to_string(),
                    ty: Some("f32".to_string()),
                    variables_reference: 0,
                    evaluate_name: Some("s.color.s".to_string()),
                    expanded: false,
                    children: Vec::new(),
                    children_loaded: false,
                },
                DebugVariable {
                    name: "l".to_string(),
                    value: "0.56".to_string(),
                    ty: Some("f32".to_string()),
                    variables_reference: 0,
                    evaluate_name: Some("s.color.l".to_string()),
                    expanded: false,
                    children: Vec::new(),
                    children_loaded: false,
                },
                DebugVariable {
                    name: "a".to_string(),
                    value: "1.0".to_string(),
                    ty: Some("f32".to_string()),
                    variables_reference: 0,
                    evaluate_name: Some("s.color.a".to_string()),
                    expanded: false,
                    children: Vec::new(),
                    children_loaded: false,
                },
            ],
        };

        let origin_struct = DebugVariable {
            name: "origin".to_string(),
            value: "Point { x: 120.0px, y: 64.0px }".to_string(),
            ty: Some("gpui::geometry::Point<gpui::geometry::Pixels>".to_string()),
            variables_reference: 104,
            evaluate_name: Some("s.bounds.origin".to_string()),
            expanded: expand_all,
            children_loaded: true,
            children: vec![
                DebugVariable {
                    name: "x".to_string(),
                    value: "120.0".to_string(),
                    ty: Some("f32".to_string()),
                    variables_reference: 0,
                    evaluate_name: Some("s.bounds.origin.x".to_string()),
                    expanded: false,
                    children: Vec::new(),
                    children_loaded: false,
                },
                DebugVariable {
                    name: "y".to_string(),
                    value: "64.0".to_string(),
                    ty: Some("f32".to_string()),
                    variables_reference: 0,
                    evaluate_name: Some("s.bounds.origin.y".to_string()),
                    expanded: false,
                    children: Vec::new(),
                    children_loaded: false,
                },
            ],
        };

        let size_struct = DebugVariable {
            name: "size".to_string(),
            value: "Size { width: 240.0px, height: 180.0px }".to_string(),
            ty: Some("gpui::geometry::Size<gpui::geometry::Pixels>".to_string()),
            variables_reference: 105,
            evaluate_name: Some("s.bounds.size".to_string()),
            expanded: expand_all,
            children_loaded: true,
            children: vec![
                DebugVariable {
                    name: "width".to_string(),
                    value: "240.0".to_string(),
                    ty: Some("f32".to_string()),
                    variables_reference: 0,
                    evaluate_name: Some("s.bounds.size.width".to_string()),
                    expanded: false,
                    children: Vec::new(),
                    children_loaded: false,
                },
                DebugVariable {
                    name: "height".to_string(),
                    value: "180.0".to_string(),
                    ty: Some("f32".to_string()),
                    variables_reference: 0,
                    evaluate_name: Some("s.bounds.size.height".to_string()),
                    expanded: false,
                    children: Vec::new(),
                    children_loaded: false,
                },
            ],
        };

        let bounds_struct = DebugVariable {
            name: "bounds".to_string(),
            value: "Bounds { origin: (120, 64), size: (240, 180) }".to_string(),
            ty: Some("gpui::geometry::Bounds<gpui::geometry::Pixels>".to_string()),
            variables_reference: 103,
            evaluate_name: Some("s.bounds".to_string()),
            expanded: expand_all,
            children_loaded: true,
            children: vec![origin_struct.clone(), size_struct.clone()],
        };

        let root_state = DebugVariable {
            name: "s".to_string(),
            value: "0x0000000c951f52c0".to_string(),
            ty: Some("gpui_base::color_picker::ColorPickerState *".to_string()),
            variables_reference: 101,
            evaluate_name: Some("s".to_string()),
            expanded: expand_all,
            children_loaded: true,
            children: vec![
                color_struct,
                bounds_struct,
                DebugVariable {
                    name: "open".to_string(),
                    value: "true".to_string(),
                    ty: Some("bool".to_string()),
                    variables_reference: 0,
                    evaluate_name: Some("s.open".to_string()),
                    expanded: false,
                    children: Vec::new(),
                    children_loaded: false,
                },
            ],
        };

        self.debug_scopes = vec![DebugScope {
            name: "Locals".to_string(),
            variables_reference: 100,
            variables: vec![root_state],
        }];

        self.debug_watches = vec![WatchItem {
            expression: "s.bounds".to_string(),
            value: "Bounds { origin: (120, 64), size: (240, 180) }".to_string(),
            ty: Some("gpui::geometry::Bounds<gpui::geometry::Pixels>".to_string()),
            variables_reference: 103,
            expanded: expand_all,
            children: vec![origin_struct, size_struct],
            children_loaded: true,
            is_error: false,
        }];

        self.notify_debug(cx);
        serde_json::json!({
            "threads": self.debug_threads.len(),
            "frames": self.debug_frames.len(),
            "scopes": self.debug_scopes.len(),
            "watches": self.debug_watches.len(),
            "expand_all": expand_all,
        })
    }

    pub fn debug_clear_mock_state(&mut self, cx: &mut Context<Self>) {
        self.debug_status = DebugSessionStatus::Idle;
        self.debug_threads.clear();
        self.debug_selected_thread = None;
        self.debug_frames.clear();
        self.debug_selected_frame = None;
        self.debug_scopes.clear();
        self.debug_watches.clear();
        self.debug_eval_result = None;
        self.notify_debug(cx);
    }
}

fn eval_watch_items(session: &DebugSession, exprs: &[String], frame_id: i64) -> Vec<WatchItem> {
    let mut watches = Vec::with_capacity(exprs.len());
    for expr in exprs {
        match session.evaluate(expr, Some(frame_id), "watch") {
            Ok((val, ty, var_ref)) => watches.push(WatchItem {
                expression: expr.clone(),
                value: val,
                ty,
                variables_reference: var_ref,
                expanded: false,
                children: Vec::new(),
                children_loaded: false,
                is_error: false,
            }),
            Err(err) => watches.push(WatchItem {
                expression: expr.clone(),
                value: err,
                ty: None,
                variables_reference: 0,
                expanded: false,
                children: Vec::new(),
                children_loaded: false,
                is_error: true,
            }),
        }
    }
    watches
}

impl StudioState {
    pub fn debug_plugin(
        &mut self,
        plugin_id: &str,
        mode: &str,
        sandbox_host: bool,
        cx: &mut Context<Self>,
    ) {
        self.debug_plugin_id = Some(plugin_id.to_string());
        self.debug_sub_tab = DebugSubTab::Plugin;
        if let Ok(pm) = self.plugin_manager.lock()
            && let Some(arc) = pm.plugins.get(plugin_id)
            && let Ok(mut inst) = arc.lock()
        {
            inst.set_debug_enabled(true);
        }
        self.open_or_activate_panel("debugger", "Debugger", cx);

        if sandbox_host {
            self.launch_plugin_sandbox_host(plugin_id, cx);
        }

        if mode.eq_ignore_ascii_case("native_dap") {
            self.build_and_debug_native_plugin(plugin_id, cx);
            return;
        }
        self.notify_debug(cx);
    }

    fn load_plugin_manifest(&self, plugin_id: &str) -> Option<tul_plugin_abi::PluginManifest> {
        self.plugin_manager
            .lock()
            .ok()
            .and_then(|pm| {
                pm.plugins
                    .get(plugin_id)
                    .map(|i| i.lock().unwrap_or_else(|e| e.into_inner()).manifest().clone())
            })
            .or_else(|| {
                let toml_path = self
                    .project_root
                    .join("plugins")
                    .join(plugin_id)
                    .join("plugin.toml");
                let raw = std::fs::read_to_string(toml_path).ok()?;
                tul_plugin_abi::PluginManifest::from_toml(&raw).ok()
            })
    }

    /// 1-click native build + DAP debug session for a plugin (`Cargo.toml` or `go.mod`).
    pub fn build_and_debug_native_plugin(&mut self, plugin_id: &str, cx: &mut Context<Self>) {
        let manifest_opt = self.load_plugin_manifest(plugin_id);
        let mut proxy_addr = self
            .plugin_debug_proxy
            .as_ref()
            .map(|p| p.addr().to_string());

        if let Some(manifest) = manifest_opt {
            let kv_path =
                crate::studio::project_state::ProjectWorkspaceState::plugins_kv_dir(
                    &self.project_root,
                )
                .join(plugin_id)
                .join("kv.json");
            let mut hs = tul_plugin_host::HostState::new_for_proxy(manifest, Some(kv_path));
            hs.active_context.workspace_root = self.project_root.to_string_lossy().into_owned();
            let host_state = Arc::new(std::sync::Mutex::new(hs));
            match tul_plugin_host::PluginDebugProxyServer::start(host_state) {
                Ok(proxy) => {
                    let addr = proxy.addr().to_string();
                    self.plugin_debug_proxy = Some(Arc::new(proxy));
                    proxy_addr = Some(addr.clone());
                    self.push_debug_console(
                        DebugConsoleCategory::Console,
                        format!(
                            "Tier 2 Plugin Debug Proxy listening at {addr} (TUL_PLUGIN_DEBUG_ADDR={addr})"
                        ),
                    );
                }
                Err(err) => {
                    self.push_debug_console(DebugConsoleCategory::Error, err);
                }
            }
        }

        let plugin_dir = self.project_root.join("plugins").join(plugin_id);
        if !plugin_dir.exists() {
            self.push_debug_console(
                DebugConsoleCategory::Error,
                format!("Plugin source directory not found: {}", plugin_dir.display()),
            );
            self.notify_debug(cx);
            return;
        }

        let is_rust = plugin_dir.join("Cargo.toml").exists();
        let is_go = plugin_dir.join("go.mod").exists();
        if !is_rust && !is_go {
            self.push_debug_console(
                DebugConsoleCategory::Error,
                format!(
                    "Unsupported native plugin build in {} (expected Cargo.toml or go.mod)",
                    plugin_dir.display()
                ),
            );
            self.notify_debug(cx);
            return;
        }

        if self.debug_status.is_active() {
            if let Some(session) = self.debug_session.take() {
                session.disconnect();
            }
        }
        let plugin_id_owned = plugin_id.to_string();
        let project_root = self.project_root.clone();
        let stop_on_entry = self.debug_stop_on_entry;
        let mut bps_map: HashMap<PathBuf, Vec<Breakpoint>> = HashMap::new();
        if !self.debug_breakpoints_muted {
            for (path, list) in &self.debug_breakpoints {
                bps_map.insert(path.clone(), list.clone());
            }
        }
        let go_dap = self.discover_plugin_dap("go");
        self.debug_threads.clear();
        self.debug_selected_thread = None;
        self.debug_frames.clear();
        self.debug_selected_frame = None;
        self.debug_scopes.clear();
        self.debug_eval_result = None;
        self.debug_active_target_label = Some(format!("{plugin_id_owned} (native)"));
        self.debug_status = DebugSessionStatus::Building(plugin_id_owned.clone());
        self.push_debug_console(
            DebugConsoleCategory::Console,
            format!("Building native debug binary for `{plugin_id_owned}`..."),
        );
        self.notify_debug(cx);

        let plugin_dir_for_build = plugin_dir.clone();
        let project_root_for_build = project_root.clone();
        cx.spawn(async move |this, cx| {
            let build_res = std::thread::spawn(move || -> Result<std::path::PathBuf, String> {
                if is_rust {
                    let manifest_path = plugin_dir_for_build.join("Cargo.toml");
                    let mut cmd = std::process::Command::new("cargo");
                    cmd.args([
                        "build",
                        "--offline",
                        "--manifest-path",
                        &manifest_path.to_string_lossy(),
                        "--features",
                        "native-debug",
                        "--bin",
                        "debug_native",
                    ])
                    .current_dir(&project_root_for_build);
                    if std::path::Path::new("/Applications/Xcode.app/Contents/Developer").exists() {
                        cmd.env(
                            "DEVELOPER_DIR",
                            "/Applications/Xcode.app/Contents/Developer",
                        );
                    }
                    let out = cmd
                        .output()
                        .map_err(|e| format!("Failed to run cargo build: {e}"))?;
                    if !out.status.success() {
                        return Err(format!(
                            "cargo build failed:\n{}",
                            String::from_utf8_lossy(&out.stderr)
                        ));
                    }
                    let local_bin = plugin_dir_for_build.join("target/debug/debug_native");
                    if local_bin.exists() {
                        return Ok(local_bin);
                    }
                    let root_bin = project_root_for_build.join("target/debug/debug_native");
                    if root_bin.exists() {
                        return Ok(root_bin);
                    }
                    Err("Built debug_native, but binary was not found in target/debug".to_string())
                } else {
                    let out_bin = plugin_dir_for_build.join("target/debug_native");
                    if let Some(parent) = out_bin.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    let out = std::process::Command::new("go")
                        .args([
                            "build",
                            "-gcflags=all=-N -l",
                            "-o",
                            &out_bin.to_string_lossy(),
                            ".",
                        ])
                        .current_dir(&plugin_dir_for_build)
                        .output()
                        .map_err(|e| format!("Failed to run go build: {e}"))?;
                    if !out.status.success() {
                        return Err(format!(
                            "go build failed:\n{}",
                            String::from_utf8_lossy(&out.stderr)
                        ));
                    }
                    Ok(out_bin)
                }
            })
            .join()
            .map_err(|_| "Native plugin build thread panicked".to_string())
            .and_then(|r| r);

            let bin_path = match build_res {
                Ok(p) => p,
                Err(err) => {
                    let _ = cx.update(|cx| {
                        let _ = this.update(cx, |state, cx| {
                            state.push_debug_console(DebugConsoleCategory::Error, err);
                            state.debug_status =
                                DebugSessionStatus::Error("Native plugin build failed".to_string());
                            state.notify_debug(cx);
                        });
                    });
                    return;
                }
            };

            let proxy_env = proxy_addr.clone();
            let dap_res = cx
                .background_executor()
                .spawn(async move {
                    if is_go {
                        let (adapter_path, adapter_args, adapter_id) = go_dap
                            .or_else(|| {
                                let candidates = [
                                    PathBuf::from("dlv"),
                                    PathBuf::from(format!(
                                        "{}/go/bin/dlv",
                                        std::env::var("HOME").unwrap_or_default()
                                    )),
                                    PathBuf::from("/opt/homebrew/bin/dlv"),
                                ];
                                candidates
                                    .into_iter()
                                    .find(|p| {
                                        p.exists()
                                            || std::process::Command::new(p)
                                                .arg("version")
                                                .output()
                                                .is_ok()
                                    })
                                    .map(|p| (p, vec!["dap".to_string()], "dlv".to_string()))
                            })
                            .ok_or_else(|| {
                                "Delve (`dlv`) DAP adapter not found for Go plugin debugging"
                                    .to_string()
                            })?;
                        let mut env_obj = serde_json::Map::new();
                        if let Some(addr) = proxy_env {
                            env_obj.insert(
                                "TUL_PLUGIN_DEBUG_ADDR".to_string(),
                                serde_json::Value::String(addr),
                            );
                        }
                        let launch_args = serde_json::json!({
                            "request": "launch",
                            "mode": "exec",
                            "program": bin_path.to_string_lossy(),
                            "args": [],
                            "cwd": plugin_dir.to_string_lossy(),
                            "stopOnEntry": stop_on_entry,
                            "env": serde_json::Value::Object(env_obj),
                        });
                        DebugSession::launch_with_adapter(
                            &adapter_path,
                            &adapter_args,
                            &adapter_id,
                            launch_args,
                            &plugin_dir,
                            &project_root,
                            &bps_map,
                        )
                    } else {
                        let adapter_path = discover_lldb_dap().ok_or_else(|| {
                            "Could not find `lldb-dap` for Rust plugin debugging".to_string()
                        })?;
                        let env_vec = proxy_env
                            .map(|a| vec![("TUL_PLUGIN_DEBUG_ADDR".to_string(), a)])
                            .unwrap_or_default();
                        DebugSession::launch(
                            &adapter_path,
                            &bin_path,
                            &[],
                            &project_root,
                            &project_root,
                            &bps_map,
                            stop_on_entry,
                            &env_vec,
                        )
                    }
                })
                .await;

            let _ = cx.update(|cx| {
                let _ = this.update(cx, |state, cx| {
                    match dap_res {
                        Ok(session) => {
                            state.push_debug_console(
                                DebugConsoleCategory::Console,
                                format!(
                                    "Launched native plugin `{plugin_id_owned}` under DAP (TUL_PLUGIN_DEBUG_ADDR={})",
                                    proxy_addr.as_deref().unwrap_or("unset")
                                ),
                            );
                            if state.settings.auto_open_debugger {
                                state.open_or_activate_panel("debugger", "Debugger", cx);
                            }
                            state.debug_sub_tab = DebugSubTab::Debugger;
                            state.attach_debug_session(session, cx);
                            state.debug_status = DebugSessionStatus::Running;
                            state.status_text =
                                format!("Debugging native plugin `{plugin_id_owned}`");
                        }
                        Err(err) => {
                            state.push_debug_console(DebugConsoleCategory::Error, err.clone());
                            state.debug_status = DebugSessionStatus::Error(err);
                        }
                    }
                    state.notify_debug(cx);
                });
            });
        })
        .detach();
    }

    pub fn build_and_debug_native_plugin_in_sandbox(
        &mut self,
        plugin_id: &str,
        cx: &mut Context<Self>,
    ) {
        let plugin_dir = self.project_root.join("plugins").join(plugin_id);
        if !plugin_dir.exists() {
            self.push_debug_console(
                DebugConsoleCategory::Error,
                format!("Plugin source directory not found: {}", plugin_dir.display()),
            );
            self.notify_debug(cx);
            return;
        }
        let is_rust = plugin_dir.join("Cargo.toml").exists();
        let is_go = plugin_dir.join("go.mod").exists();
        if !is_rust && !is_go {
            self.push_debug_console(
                DebugConsoleCategory::Error,
                format!(
                    "Unsupported native plugin build in {} (expected Cargo.toml or go.mod)",
                    plugin_dir.display()
                ),
            );
            self.notify_debug(cx);
            return;
        }

        if self.debug_status.is_active() {
            if let Some(session) = self.debug_session.take() {
                session.disconnect();
            }
        }

        let handoff_path = std::env::temp_dir().join(format!(
            "tul-plugin-debug-proxy-{plugin_id}-{}.addr",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&handoff_path);

        let exe = crate::studio::state::default_self_binary_path();
        let plugins_dir = self
            .plugin_manager
            .lock()
            .ok()
            .and_then(|pm| {
                pm.plugin_dirs
                    .get(plugin_id)
                    .and_then(|p| p.parent().map(|d| d.to_path_buf()))
            })
            .unwrap_or_else(|| self.project_root.join("plugins"));

        let mut cmd = std::process::Command::new(&exe);
        cmd.env("TUL_PLUGINS_DIR", &plugins_dir)
            .env("TUL_PLUGIN_DEBUG_ID", plugin_id)
            .env("TUL_SANDBOX_HOST", "1")
            .env("TUL_PLUGIN_DEBUG_PROXY_FILE", &handoff_path)
            .current_dir(&self.project_root)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());

        match cmd.spawn() {
            Ok(child) => {
                self.push_debug_console(
                    DebugConsoleCategory::Console,
                    format!(
                        "Launched Sandbox IDE Host (PID {}) for native debug of `{plugin_id}`",
                        child.id()
                    ),
                );
            }
            Err(err) => {
                let msg = format!("Failed to launch Sandbox IDE Host: {err}");
                self.debug_status = DebugSessionStatus::Error(msg.clone());
                self.push_debug_console(DebugConsoleCategory::Error, msg);
                self.notify_debug(cx);
                return;
            }
        }

        let plugin_id_owned = plugin_id.to_string();
        let project_root = self.project_root.clone();
        let mut bps_map: HashMap<PathBuf, Vec<Breakpoint>> = HashMap::new();
        if !self.debug_breakpoints_muted {
            for (path, list) in &self.debug_breakpoints {
                bps_map.insert(path.clone(), list.clone());
            }
        }
        let go_dap = self.discover_plugin_dap("go");
        self.debug_threads.clear();
        self.debug_selected_thread = None;
        self.debug_frames.clear();
        self.debug_selected_frame = None;
        self.debug_scopes.clear();
        self.debug_eval_result = None;
        self.debug_active_target_label = Some(format!("{plugin_id_owned} (native → sandbox)"));
        self.debug_status = DebugSessionStatus::Building(plugin_id_owned.clone());
        self.push_debug_console(
            DebugConsoleCategory::Console,
            format!("Building native debug binary for `{plugin_id_owned}` (targeting Sandbox IDE)..."),
        );
        self.notify_debug(cx);

        let plugin_dir_for_build = plugin_dir.clone();
        let project_root_for_build = project_root.clone();
        cx.spawn(async move |this, cx| {
            let build_and_handoff = std::thread::spawn(move || -> Result<(std::path::PathBuf, String), String> {
                let bin_path = if is_rust {
                    let manifest_path = plugin_dir_for_build.join("Cargo.toml");
                    let mut cmd = std::process::Command::new("cargo");
                    cmd.args([
                        "build",
                        "--offline",
                        "--manifest-path",
                        &manifest_path.to_string_lossy(),
                        "--features",
                        "native-debug",
                        "--bin",
                        "debug_native",
                    ])
                    .current_dir(&project_root_for_build);
                    if std::path::Path::new("/Applications/Xcode.app/Contents/Developer").exists() {
                        cmd.env(
                            "DEVELOPER_DIR",
                            "/Applications/Xcode.app/Contents/Developer",
                        );
                    }
                    let out = cmd
                        .output()
                        .map_err(|e| format!("Failed to run cargo build: {e}"))?;
                    if !out.status.success() {
                        return Err(format!(
                            "cargo build failed:\n{}",
                            String::from_utf8_lossy(&out.stderr)
                        ));
                    }
                    let local_bin = plugin_dir_for_build.join("target/debug/debug_native");
                    if local_bin.exists() {
                        local_bin
                    } else {
                        let root_bin = project_root_for_build.join("target/debug/debug_native");
                        if root_bin.exists() {
                            root_bin
                        } else {
                            return Err("Built debug_native, but binary was not found in target/debug".to_string());
                        }
                    }
                } else {
                    let out_bin = plugin_dir_for_build.join("target/debug_native");
                    if let Some(parent) = out_bin.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    let out = std::process::Command::new("go")
                        .args([
                            "build",
                            "-gcflags=all=-N -l",
                            "-o",
                            &out_bin.to_string_lossy(),
                            ".",
                        ])
                        .current_dir(&plugin_dir_for_build)
                        .output()
                        .map_err(|e| format!("Failed to run go build: {e}"))?;
                    if !out.status.success() {
                        return Err(format!(
                            "go build failed:\n{}",
                            String::from_utf8_lossy(&out.stderr)
                        ));
                    }
                    out_bin
                };

                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
                let mut sandbox_addr = None;
                while std::time::Instant::now() < deadline {
                    if let Ok(raw) = std::fs::read_to_string(&handoff_path) {
                        let trimmed = raw.trim().to_string();
                        if !trimmed.is_empty() {
                            sandbox_addr = Some(trimmed);
                            break;
                        }
                    }
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
                let _ = std::fs::remove_file(&handoff_path);
                let addr = sandbox_addr.ok_or_else(|| {
                    "Timed out waiting for Sandbox IDE Host to report its debug proxy address"
                        .to_string()
                })?;
                Ok((bin_path, addr))
            })
            .join()
            .map_err(|_| "Sandbox native debug thread panicked".to_string())
            .and_then(|r| r);

            let (bin_path, sandbox_addr) = match build_and_handoff {
                Ok(pair) => pair,
                Err(err) => {
                    let _ = cx.update(|cx| {
                        let _ = this.update(cx, |state, cx| {
                            state.push_debug_console(DebugConsoleCategory::Error, err.clone());
                            state.debug_status = DebugSessionStatus::Error(err);
                            state.notify_debug(cx);
                        });
                    });
                    return;
                }
            };

            let addr_for_log = sandbox_addr.clone();
            let dap_res = cx
                .background_executor()
                .spawn(async move {
                    if is_go {
                        let (adapter_path, adapter_args, adapter_id) = go_dap
                            .or_else(|| {
                                let candidates = [
                                    PathBuf::from("dlv"),
                                    PathBuf::from(format!(
                                        "{}/go/bin/dlv",
                                        std::env::var("HOME").unwrap_or_default()
                                    )),
                                    PathBuf::from("/opt/homebrew/bin/dlv"),
                                ];
                                candidates
                                    .into_iter()
                                    .find(|p| {
                                        p.exists()
                                            || std::process::Command::new(p)
                                                .arg("version")
                                                .output()
                                                .is_ok()
                                    })
                                    .map(|p| (p, vec!["dap".to_string()], "dlv".to_string()))
                            })
                            .ok_or_else(|| {
                                "Delve (`dlv`) DAP adapter not found for Go plugin debugging"
                                    .to_string()
                            })?;
                        let mut env_obj = serde_json::Map::new();
                        env_obj.insert(
                            "TUL_PLUGIN_DEBUG_ADDR".to_string(),
                            serde_json::Value::String(sandbox_addr),
                        );
                        let launch_args = serde_json::json!({
                            "request": "launch",
                            "mode": "exec",
                            "program": bin_path.to_string_lossy(),
                            "args": [],
                            "cwd": plugin_dir.to_string_lossy(),
                            "stopOnEntry": false,
                            "env": serde_json::Value::Object(env_obj),
                        });
                        DebugSession::launch_with_adapter(
                            &adapter_path,
                            &adapter_args,
                            &adapter_id,
                            launch_args,
                            &plugin_dir,
                            &project_root,
                            &bps_map,
                        )
                    } else {
                        let adapter_path = discover_lldb_dap().ok_or_else(|| {
                            "Could not find `lldb-dap` for Rust plugin debugging".to_string()
                        })?;
                        let env_vec =
                            vec![("TUL_PLUGIN_DEBUG_ADDR".to_string(), sandbox_addr)];
                        DebugSession::launch(
                            &adapter_path,
                            &bin_path,
                            &[],
                            &project_root,
                            &project_root,
                            &bps_map,
                            false,
                            &env_vec,
                        )
                    }
                })
                .await;

            let _ = cx.update(|cx| {
                let _ = this.update(cx, |state, cx| {
                    match dap_res {
                        Ok(session) => {
                            state.push_debug_console(
                                DebugConsoleCategory::Console,
                                format!(
                                    "Attached DAP to native `{plugin_id_owned}` → Sandbox IDE Host proxy at {addr_for_log}"
                                ),
                            );
                            if state.settings.auto_open_debugger {
                                state.open_or_activate_panel("debugger", "Debugger", cx);
                            }
                            state.debug_sub_tab = DebugSubTab::Debugger;
                            state.attach_debug_session(session, cx);
                            state.debug_status = DebugSessionStatus::Running;
                            state.status_text = format!(
                                "Debugging native `{plugin_id_owned}` → Sandbox IDE ({addr_for_log})"
                            );
                        }
                        Err(err) => {
                            state.push_debug_console(DebugConsoleCategory::Error, err.clone());
                            state.debug_status = DebugSessionStatus::Error(err);
                        }
                    }
                    state.notify_debug(cx);
                });
            });
        })
        .detach();
    }

    pub fn launch_plugin_sandbox_host(&mut self, plugin_id: &str, cx: &mut Context<Self>) {
        let exe = crate::studio::state::default_self_binary_path();
        let plugins_dir = self
            .plugin_manager
            .lock()
            .ok()
            .and_then(|pm| {
                pm.plugin_dirs
                    .get(plugin_id)
                    .and_then(|p| p.parent().map(|d| d.to_path_buf()))
            })
            .unwrap_or_else(|| self.project_root.join("plugins"));

        let mut cmd = std::process::Command::new(&exe);
        cmd.env("TUL_PLUGINS_DIR", &plugins_dir)
            .env("TUL_PLUGIN_DEBUG_ID", plugin_id)
            .env("TUL_SANDBOX_HOST", "1")
            .current_dir(&self.project_root)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());

        match cmd.spawn() {
            Ok(child) => {
                let msg = format!(
                    "Launched isolated Sandbox IDE Host (PID {}) for plugin `{plugin_id}`",
                    child.id()
                );
                self.status_text = msg.clone();
                self.push_debug_console(DebugConsoleCategory::Console, msg);
            }
            Err(err) => {
                let msg = format!("Failed to launch Sandbox IDE Host: {err}");
                self.last_error = Some(msg.clone());
                self.push_debug_console(DebugConsoleCategory::Error, msg);
            }
        }
        self.notify_debug(cx);
    }
}

fn resolve_launch_config_executable(
    project_root: &Path,
    cfg: &crate::runner::LaunchConfig,
) -> Result<(PathBuf, Vec<String>, Vec<String>), String> {
    if cfg.program == "cargo"
        && cfg.args.len() >= 5
        && cfg.args[0] == "run"
        && cfg.args[1] == "-p"
        && cfg.args[3] == "--bin"
    {
        let package = cfg.args[2].clone();
        let bin = cfg.args[4].clone();
        let target = CargoDebugTarget {
            package,
            name: bin,
            kind: DebugTargetKind::Bin,
            src_path: PathBuf::new(),
        };
        let (exe, logs) = build_cargo_target(project_root, &target)?;
        let prog_args = if let Some(sep_idx) = cfg.args.iter().position(|a| a == "--") {
            cfg.args[sep_idx + 1..].to_vec()
        } else {
            Vec::new()
        };
        return Ok((exe, prog_args, logs));
    }
    Ok((PathBuf::from(&cfg.program), cfg.args.clone(), Vec::new()))
}

pub(crate) fn resolve_var_mut<'a>(
    vars: &'a mut [DebugVariable],
    path: &[usize],
) -> Option<&'a mut DebugVariable> {
    let (&head, rest) = path.split_first()?;
    let v = vars.get_mut(head)?;
    if rest.is_empty() {
        Some(v)
    } else {
        resolve_var_mut(&mut v.children, rest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_var(name: &str, children: Vec<DebugVariable>) -> DebugVariable {
        DebugVariable {
            name: name.to_string(),
            value: String::new(),
            ty: None,
            variables_reference: if children.is_empty() { 0 } else { 1 },
            evaluate_name: None,
            expanded: false,
            children_loaded: !children.is_empty(),
            children,
        }
    }

    #[test]
    fn resolve_var_mut_handles_nested_paths_and_oob() {
        let mut vars = vec![mk_var(
            "outer",
            vec![
                mk_var("first", vec![]),
                mk_var("bounds", vec![mk_var("origin", vec![mk_var("x", vec![])])]),
            ],
        )];

        assert_eq!(resolve_var_mut(&mut vars, &[0]).unwrap().name, "outer");
        assert_eq!(resolve_var_mut(&mut vars, &[0, 1]).unwrap().name, "bounds");
        assert_eq!(
            resolve_var_mut(&mut vars, &[0, 1, 0]).unwrap().name,
            "origin"
        );
        assert_eq!(
            resolve_var_mut(&mut vars, &[0, 1, 0, 0]).unwrap().name,
            "x"
        );
        assert!(resolve_var_mut(&mut vars, &[]).is_none());
        assert!(resolve_var_mut(&mut vars, &[0, 2]).is_none());
        assert!(resolve_var_mut(&mut vars, &[0, 1, 0, 0, 0]).is_none());
    }
}
