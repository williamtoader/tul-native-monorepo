use std::path::{Path, PathBuf};

use gpui_kit::{App, Context, Entity, PathPromptOptions};
use serde_json::json;
use tul_core::{ItemConfig, NodeKind};

use crate::studio::lsp::{LspKind, LspNotification, LspServerStatus};

use super::StudioState;

pub fn detect_default_project_root() -> PathBuf {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let mut cur = cwd.as_path();
    loop {
        if cur.join("Cargo.toml").is_file() {
            return cur.to_path_buf();
        }
        let Some(parent) = cur.parent() else {
            break;
        };
        cur = parent;
    }
    cwd
}

pub fn canonicalize_or_clone(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

impl StudioState {
    pub fn open_project_folder_dialog(studio: Entity<Self>, cx: &mut App) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Open Project Folder (Rust / JS / TS)".into()),
        });

        cx.spawn(async move |cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(dir) = paths.into_iter().next() else {
                return;
            };
            cx.update(|cx| {
                studio.update(cx, |s, cx| s.request_open_project(dir, cx));
            });
        })
        .detach();
    }

    pub fn request_open_project(&mut self, dir: PathBuf, cx: &mut Context<Self>) {
        let canon = canonicalize_or_clone(&dir);
        if canon == self.project_root {
            self.pending_open_project = None;
            self.status_text = format!("Already open: {}", canon.display());
            self.notify_chrome(cx);
            return;
        }
        self.pending_open_project = Some(canon);
        self.notify_chrome(cx);
    }

    pub fn cancel_open_project(&mut self, cx: &mut Context<Self>) {
        if self.pending_open_project.take().is_some() {
            self.notify_chrome(cx);
        }
    }

    pub fn set_project_root(&mut self, dir: PathBuf, cx: &mut Context<Self>) {
        self.save_project_workspace_state(Some(cx));
        self.pending_open_project = None;

        // Tear down outgoing debug/sandbox sessions and PTY shells before swapping roots.
        if self.debug_session.is_some() {
            self.debug_stop(cx);
        }
        if self.session.is_some() {
            self.stop(cx);
        }
        if let Ok(mut tm) = self.terminal_manager.lock() {
            tm.shutdown_all();
        }

        // Clear all per-project transient state so nothing leaks from the outgoing project.
        self.active_file_path = None;
        self.closed_tab_history.clear();
        self.dirty_files.clear();
        self.buffer_revisions.clear();
        self.builtin_editor_decorations.clear();
        self.references_state = crate::studio::state::ReferencesState::default();
        self.local_history_target_path = None;
        self.search_folder_filter = None;
        self.pending_navigation = None;
        self.reveal_in_tree_path = None;
        self.reload_file_path = None;
        self.lsp_go_status = LspServerStatus::Stopped;
        self.lsp_plugin_statuses.clear();

        let canon = canonicalize_or_clone(&dir);
        self.project_root = canon.clone();
        let _ = crate::studio::project_state::ProjectWorkspaceState::ensure_project_dir(&self.project_root);
        let ws_state = crate::studio::project_state::ProjectWorkspaceState::load(&self.project_root);

        self.project_tree_revision += 1;
        self.lsp_diagnostics.clear();
        self.lsp_diagnostics_rev += 1;
        self.lsp_rust_status = LspServerStatus::Stopped;
        self.lsp_ts_status = LspServerStatus::Stopped;
        self.lsp_manager.set_root(canon.clone());
        self.local_history = crate::studio::local_history::LocalHistoryStore::new(canon.clone());
        self.search_index.start_indexing(canon);

        self.run_configs =
            crate::studio::run_configs::RunConfigStore::load_or_default(&self.project_root);
        if let Some(ref active_rc) = ws_state.active_run_config_id {
            self.run_configs.set_active(active_rc);
        }

        self.debug_breakpoints.clear();
        let mut next_bp_id = 1u64;
        for saved in &ws_state.breakpoints {
            let bp_path = PathBuf::from(&saved.file);
            let id = next_bp_id;
            next_bp_id += 1;
            self.debug_breakpoints
                .entry(bp_path.clone())
                .or_default()
                .push(crate::studio::debugger::Breakpoint {
                    id,
                    path: bp_path,
                    line: saved.line,
                    enabled: saved.enabled,
                    condition: saved.condition.clone(),
                    verified: false,
                    message: None,
                });
        }
        self.next_breakpoint_id = next_bp_id;
        self.debug_breakpoints_rev += 1;

        if let Some(prog) = ws_state.custom_program.filter(|s| !s.trim().is_empty()) {
            self.custom_program = prog;
            self.program_revision += 1;
        }
        self.custom_args = ws_state.custom_args.unwrap_or_default();
        self.custom_cwd = ws_state.custom_cwd.unwrap_or_default();
        self.launch_with_debugger = ws_state.launch_with_debugger;
        if let Some(vw) = ws_state.viewport_w {
            self.viewport_w = vw;
        }
        if let Some(vh) = ws_state.viewport_h {
            self.viewport_h = vh;
        }

        if let Ok(mut pm) = self.plugin_manager.lock() {
            pm.set_kv_root(
                crate::studio::project_state::ProjectWorkspaceState::plugins_kv_dir(
                    &self.project_root,
                ),
            );
            let has_go_plugin = pm
                .all_lsp_servers()
                .iter()
                .any(|(_, s)| s.language_id.eq_ignore_ascii_case("go"))
                || pm
                    .all_dap_adapters()
                    .iter()
                    .any(|(_, d)| d.language_id.eq_ignore_ascii_case("go"));
            if has_go_plugin && self.run_configs.merge_discovered_go_configs(&self.project_root) {
                let _ = self.run_configs.save(&self.project_root);
            }
        }
        self.plugin_ui_revision += 1;

        // Reset workspace layout cleanly so no old tabs, splits, or popouts carry over.
        if let Some(ws) = self.workspace_entity() {
            let layout = crate::studio::studio_default_layout();
            let plugin_panels = self.snapshot_plugin_panel_descriptors();
            let _ = ws.update(cx, |w, cx| {
                let _ = w.load_layout(layout, cx);
                crate::studio::window_manager::attach_plugin_panels_snapshot(w, plugin_panels, cx);
            });
        }

        self.pending_restore_files = ws_state.open_files;
        self.pending_restore_active_file = ws_state.active_file;
        self.restore_pending_project_files(cx);

        self.refresh_debug_targets(cx);
        self.settings.record_recent_project(self.project_root.clone());
        let _ = self.settings.save_default();
        self.schedule_menu_refresh(cx);
        self.status_text = format!("Project root: {}", self.project_root.display());
        self.notify_all(cx);
    }

    pub fn open_file_in_workspace(
        &mut self,
        path: PathBuf,
        goto: Option<(u32, u32)>,
        cx: &mut Context<Self>,
    ) {
        let canon = canonicalize_or_clone(&path);
        let canon_str = canon.to_string_lossy().into_owned();
        let file_name = canon
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file")
            .to_string();

        self.active_file_path = Some(canon.clone());
        self.settings.record_recent_file(canon.clone());
        let _ = self.settings.save_default();
        self.schedule_menu_refresh(cx);
        if let Some((line, col)) = goto {
            self.next_nav_seq += 1;
            self.pending_navigation = Some((canon.clone(), line, col, self.next_nav_seq));
        }

        let Some(ws_entity) = self.workspace_entity() else {
            self.notify_project(cx);
            self.notify_chrome(cx);
            return;
        };

        ws_entity.update(cx, |ws, cx| {
            let mut found = None;
            for stack_id in ws.engine.get_all_stacks() {
                if let Some(stack_node) = ws.engine.node(&stack_id) {
                    for (idx, child_id) in stack_node.children.iter().enumerate() {
                        if let Some(child_node) = ws.engine.node(child_id) {
                            if let NodeKind::Component(comp) = &child_node.kind {
                                if comp.component_name == "file_editor"
                                    && comp.component_state.get("path").and_then(|v| v.as_str())
                                        == Some(canon_str.as_str())
                                {
                                    found = Some((stack_id.clone(), idx));
                                    break;
                                }
                            }
                        }
                    }
                }
                if found.is_some() {
                    break;
                }
            }

            if let Some((stack_id, tab_idx)) = found {
                ws.set_active_tab(&stack_id, tab_idx, cx);
                ws.set_active_stack(Some(stack_id), cx);
            } else {
                let target_stack = Self::find_center_stack(ws);
                let cfg = ItemConfig::component("file_editor", file_name)
                    .with_state(json!({ "path": canon_str }));
                ws.add_component(target_stack.as_ref(), cfg, cx);
            }
        });

        self.save_project_workspace_state(Some(cx));
        self.notify_editor(cx);
        self.notify_project(cx);
        self.notify_chrome(cx);
    }

    fn find_center_stack(ws: &tul_gpui::WorkspaceModel) -> Option<tul_core::NodeId> {
        Self::find_center_stack_in_engine(&ws.engine)
    }

    pub(crate) fn find_center_stack_in_engine(
        engine: &tul_core::LayoutEngine,
    ) -> Option<tul_core::NodeId> {
        engine
            .find_first_stack_with_component_type("file_editor")
            .or_else(|| engine.find_first_stack_with_component_type("welcome"))
            .or_else(|| engine.find_first_stack_with_component_type("settings"))
            .or_else(|| engine.find_first_stack_with_component_type("preview"))
            .or_else(|| engine.find_first_stack_with_component_type("script_editor"))
            .or_else(|| engine.find_first_stack_with_component_type("codegen"))
            .or_else(|| {
                engine.get_all_stacks().into_iter().find(|sid| {
                    engine.node(sid).is_some_and(|n| {
                        matches!(&n.kind, NodeKind::Stack(s) if s.tab_position == tul_core::TabPosition::Top)
                    })
                })
            })
            .or_else(|| {
                engine.get_all_stacks().into_iter().find(|sid| {
                    engine
                        .node(sid)
                        .is_some_and(|n| n.children.is_empty())
                })
            })
            .or_else(|| engine.active_stack().cloned())
    }

    fn find_bottom_stack(ws: &tul_gpui::WorkspaceModel) -> Option<tul_core::NodeId> {
        ws.engine
            .find_first_stack_with_component_type("terminal")
            .or_else(|| ws.engine.find_first_stack_with_component_type("console"))
            .or_else(|| ws.engine.find_first_stack_with_component_type("debugger"))
            .or_else(|| ws.engine.find_first_stack_with_component_type("trace"))
            .or_else(|| ws.engine.find_first_stack_with_component_type("perf"))
            .or_else(|| ws.engine.active_stack().cloned())
    }

    pub fn open_center_panel(
        &mut self,
        component_name: &str,
        title: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(ws_entity) = self.workspace_entity() else {
            return;
        };
        ws_entity.update(cx, |ws, cx| {
            for stack_id in ws.engine.get_all_stacks() {
                if let Some(stack_node) = ws.engine.node(&stack_id) {
                    for (idx, child_id) in stack_node.children.iter().enumerate() {
                        if let Some(child_node) = ws.engine.node(child_id)
                            && let NodeKind::Component(comp) = &child_node.kind
                            && comp.component_name == component_name
                        {
                            ws.set_active_tab(&stack_id, idx, cx);
                            ws.set_active_stack(Some(stack_id), cx);
                            return;
                        }
                    }
                }
            }
            let target_stack = Self::find_center_stack(ws);
            let cfg = ItemConfig::component(component_name, title);
            ws.add_component(target_stack.as_ref(), cfg, cx);
        });
        self.notify_project(cx);
        self.notify_chrome(cx);
    }

    pub fn activate_workspace_panel(&self, component_name: &str, cx: &mut Context<Self>) {
        let Some(ws_entity) = self.workspace_entity() else {
            return;
        };
        ws_entity.update(cx, |ws, cx| {
            for stack_id in ws.engine.get_all_stacks() {
                if let Some(stack_node) = ws.engine.node(&stack_id) {
                    for (idx, child_id) in stack_node.children.iter().enumerate() {
                        if let Some(child_node) = ws.engine.node(child_id) {
                            if let NodeKind::Component(comp) = &child_node.kind {
                                if comp.component_name == component_name {
                                    if ws.engine.node(&stack_id).is_some_and(|n| n.is_minimized()) {
                                        ws.toggle_minimize(&stack_id, cx);
                                    }
                                    ws.set_active_tab(&stack_id, idx, cx);
                                    ws.set_active_stack(Some(stack_id), cx);
                                    return;
                                }
                            }
                        }
                    }
                }
            }
        });
    }

    pub fn open_or_activate_panel(
        &self,
        component_name: &str,
        title: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(ws_entity) = self.workspace_entity() else {
            return;
        };
        ws_entity.update(cx, |ws, cx| {
            for stack_id in ws.engine.get_all_stacks() {
                if let Some(stack_node) = ws.engine.node(&stack_id) {
                    for (idx, child_id) in stack_node.children.iter().enumerate() {
                        if let Some(child_node) = ws.engine.node(child_id) {
                            if let NodeKind::Component(comp) = &child_node.kind {
                                if comp.component_name == component_name {
                                    if ws.engine.node(&stack_id).is_some_and(|n| n.is_minimized()) {
                                        ws.toggle_minimize(&stack_id, cx);
                                    }
                                    ws.set_active_tab(&stack_id, idx, cx);
                                    ws.set_active_stack(Some(stack_id), cx);
                                    return;
                                }
                            }
                        }
                    }
                }
            }

            let target_stack = if component_name.starts_with("plugin:") {
                ws.engine
                    .find_first_stack_with_component_type("inspector")
                    .or_else(|| ws.engine.find_first_stack_with_component_type("state_inspector"))
                    .or_else(|| ws.engine.active_stack().cloned())
            } else {
                match component_name {
                    "terminal" | "console" | "debugger" | "trace" | "perf" | "references" => {
                        Self::find_bottom_stack(ws)
                    }
                    "inspector" | "state_inspector" => ws
                        .engine
                        .find_first_stack_with_component_type("inspector")
                        .or_else(|| ws.engine.find_first_stack_with_component_type("state_inspector"))
                        .or_else(|| ws.engine.active_stack().cloned()),
                    "launcher" | "project_files" | "search_replace" => ws
                        .engine
                        .find_first_stack_with_component_type("project_files")
                        .or_else(|| ws.engine.find_first_stack_with_component_type("launcher"))
                        .or_else(|| ws.engine.active_stack().cloned()),
                    _ => Self::find_center_stack(ws),
                }
            };
            if let Some(ref sid) = target_stack
                && ws.engine.node(sid).is_some_and(|n| n.is_minimized())
            {
                ws.toggle_minimize(sid, cx);
            }
            let cfg = ItemConfig::component(component_name, title);
            ws.add_component(target_stack.as_ref(), cfg, cx);
        });
    }

    pub fn open_bottom_panel(
        &mut self,
        component_name: &str,
        title: &str,
        cx: &mut Context<Self>,
    ) {
        self.open_or_activate_panel(component_name, title, cx);
        self.notify_project(cx);
        self.notify_chrome(cx);
    }

    pub fn open_settings(&self, cx: &mut Context<Self>) {
        self.open_or_activate_panel("settings", "Settings", cx);
    }

    pub fn open_run_configurations(&mut self, cx: &mut Context<Self>) {
        self.settings_requested_category = Some("debugger".to_string());
        self.settings_category_seq += 1;
        self.open_settings(cx);
        self.notify_project(cx);
        self.notify_chrome(cx);
    }

    pub fn request_save_active_file(&mut self, cx: &mut Context<Self>) {
        self.save_request_seq += 1;
        self.notify_editor(cx);
    }

    pub fn poll_lsp_notifications(&mut self, cx: &mut Context<Self>) {
        let notifs = self.lsp_manager.drain_notifications();
        self.apply_lsp_notifications(notifs, cx);
    }

    pub fn apply_lsp_notifications(
        &mut self,
        notifs: Vec<LspNotification>,
        cx: &mut Context<Self>,
    ) {
        if notifs.is_empty() {
            return;
        }
        let mut had_diags = false;
        let mut had_status = false;
        for notif in notifs {
            match notif {
                LspNotification::Diagnostics { path, diagnostics } => {
                    let canon = canonicalize_or_clone(&path);
                    self.lsp_diagnostics.insert(canon, diagnostics);
                    self.lsp_diagnostics_rev += 1;
                    had_diags = true;
                }
                LspNotification::StatusChanged { kind, status } => {
                    match kind {
                        LspKind::Rust => self.lsp_rust_status = status,
                        LspKind::TypeScript => self.lsp_ts_status = status,
                        LspKind::Go => self.lsp_go_status = status,
                        LspKind::Plugin(lang) => {
                            self.lsp_plugin_statuses.insert(lang, status);
                        }
                    }
                    had_status = true;
                }
            }
        }
        if had_diags || had_status {
            self.notify_editor(cx);
        }
        if had_diags {
            self.notify_project(cx);
        }
        if had_status {
            self.notify_chrome(cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_center_stack_prefers_welcome_top_stack_over_active_right_stack() {
        let cfg = crate::studio::studio_default_layout();
        let mut engine = tul_core::LayoutEngine::new(tul_core::LayoutSettings::default());
        engine.load_layout(cfg).unwrap();

        let welcome_stack = engine
            .find_first_stack_with_component_type("welcome")
            .expect("default layout has welcome stack");
        let inspector_stack = engine
            .find_first_stack_with_component_type("inspector")
            .expect("default layout has inspector stack");
        assert_ne!(welcome_stack, inspector_stack);

        // Simulate plugin panels being added to the right inspector stack at startup.
        engine.set_active_stack(Some(inspector_stack));
        let chosen = StudioState::find_center_stack_in_engine(&engine);
        assert_eq!(chosen, Some(welcome_stack));
    }
}
