use std::path::{Path, PathBuf};

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::{
    point, px, size, AnyWindowHandle, App, AppContext, BorrowAppContext, Bounds, ClipboardItem,
    Entity, Global, TitlebarOptions, WeakEntity, WindowBounds, WindowId, WindowOptions,
};
use tul_core::LayoutSettings;
use tul_gpui::{TabContextMenuItem, WorkspaceModel};

use crate::studio::layout::studio_default_layout;
use crate::studio::panels::{
    sync_kit_theme_from_tul_theme, theme_from_contribution, CodegenPanel, ConsolePanel,
    DebuggerPanel, FileEditorPanel, InspectorPanel, LauncherPanel, LocalHistoryPanel, PerfPanel,
    PluginPanelView, PreviewPanel, ProjectFilesPanel, ReferencesPanel, ScriptEditorPanel,
    SearchReplacePanel, SettingsPanel, StateInspectorPanel, TerminalPanel, TracePanel,
    WelcomePanel,
};
use crate::studio::root::StudioRootView;
use crate::studio::state::StudioState;

/// Owns one project's `StudioState` and `WorkspaceModel` independently of any single OS window,
/// allowing projects to live in separate windows or merge into top project tabs.
pub struct ProjectSession {
    pub id: u64,
    pub studio: Entity<StudioState>,
    pub workspace: Entity<WorkspaceModel>,
}

#[derive(Clone)]
struct StudioWindowEntry {
    window_handle: AnyWindowHandle,
    root_view: WeakEntity<StudioRootView>,
}

/// Global registry tracking all live TulStudio project windows and routing global
/// menu actions, agent commands, and quit shutdowns to the active/all project studios.
#[derive(Default)]
pub struct StudioAppRegistry {
    windows: Vec<StudioWindowEntry>,
    next_session_id: u64,
}

impl Global for StudioAppRegistry {}

impl StudioAppRegistry {
    pub fn init(cx: &mut App) {
        if !cx.has_global::<Self>() {
            cx.set_global(Self::default());
        }
    }

    pub fn next_session_id(cx: &mut App) -> u64 {
        Self::init(cx);
        cx.update_global::<Self, _>(|reg, _| {
            reg.next_session_id += 1;
            reg.next_session_id
        })
    }

    pub fn register_window(
        window_handle: AnyWindowHandle,
        root_view: WeakEntity<StudioRootView>,
        cx: &mut App,
    ) {
        Self::init(cx);
        let wid = window_handle.window_id();
        cx.update_global::<Self, _>(|reg, _| {
            reg.windows
                .retain(|e| e.window_handle.window_id() != wid && e.root_view.upgrade().is_some());
            reg.windows.push(StudioWindowEntry {
                window_handle,
                root_view,
            });
        });
    }

    pub fn unregister_window(window_id: WindowId, cx: &mut App) {
        if !cx.has_global::<Self>() {
            return;
        }
        cx.update_global::<Self, _>(|reg, _| {
            reg.windows
                .retain(|e| e.window_handle.window_id() != window_id && e.root_view.upgrade().is_some());
        });
    }

    pub fn window_count(cx: &App) -> usize {
        if !cx.has_global::<Self>() {
            return 0;
        }
        cx.global::<Self>()
            .windows
            .iter()
            .filter(|e| e.root_view.upgrade().is_some())
            .count()
    }

    pub fn active_root_view(cx: &App) -> Option<(AnyWindowHandle, Entity<StudioRootView>)> {
        if !cx.has_global::<Self>() {
            return None;
        }
        let reg = cx.global::<Self>();
        if let Some(active_win) = cx.active_window() {
            let active_id = active_win.window_id();
            if let Some(entry) = reg
                .windows
                .iter()
                .find(|e| e.window_handle.window_id() == active_id)
                && let Some(root) = entry.root_view.upgrade()
            {
                return Some((entry.window_handle, root));
            }
        }
        for entry in &reg.windows {
            if let Some(root) = entry.root_view.upgrade() {
                return Some((entry.window_handle, root));
            }
        }
        None
    }

    pub fn active_studio(cx: &App) -> Option<Entity<StudioState>> {
        let (_, root) = Self::active_root_view(cx)?;
        Some(root.read(cx).active_studio())
    }

    pub fn all_studios(cx: &App) -> Vec<Entity<StudioState>> {
        if !cx.has_global::<Self>() {
            return Vec::new();
        }
        let mut out = Vec::new();
        for entry in &cx.global::<Self>().windows {
            if let Some(root) = entry.root_view.upgrade() {
                out.extend(root.read(cx).all_studios());
            }
        }
        out
    }

    pub fn focus_project_if_open(canon_path: &Path, cx: &mut App) -> bool {
        if !cx.has_global::<Self>() {
            return false;
        }
        let entries: Vec<StudioWindowEntry> = cx.global::<Self>().windows.clone();
        for entry in entries {
            let Some(root) = entry.root_view.upgrade() else {
                continue;
            };
            let match_idx = root
                .read(cx)
                .project_roots(cx)
                .iter()
                .position(|p| p == canon_path);
            if let Some(idx) = match_idx {
                let _ = entry.window_handle.update(cx, |_, window, cx| {
                    root.update(cx, |r, cx| r.select_project_tab(idx, cx));
                    window.activate_window();
                });
                return true;
            }
        }
        false
    }

    /// Merges all open project windows into the currently active window (or first live window)
    /// as top project tabs. Returns the number of merged project sessions.
    pub fn merge_all_project_windows(cx: &mut App) -> usize {
        if !cx.has_global::<Self>() {
            return 0;
        }
        let live_entries: Vec<(AnyWindowHandle, Entity<StudioRootView>)> = cx
            .global::<Self>()
            .windows
            .iter()
            .filter_map(|e| e.root_view.upgrade().map(|r| (e.window_handle, r)))
            .collect();
        if live_entries.len() < 2 {
            if let Some((_, root)) = live_entries.first() {
                let st = root.read(cx).active_studio();
                st.update(cx, |s, cx| {
                    s.status_text = "Only one project window is open".to_string();
                    s.notify_chrome(cx);
                });
            }
            return 0;
        }

        let target_id = cx
            .active_window()
            .map(|w| w.window_id())
            .filter(|id| live_entries.iter().any(|(h, _)| h.window_id() == *id))
            .unwrap_or_else(|| live_entries[0].0.window_id());

        let Some((target_handle, target_root)) = live_entries
            .iter()
            .find(|(h, _)| h.window_id() == target_id)
            .cloned()
        else {
            return 0;
        };

        let mut transferred_sessions: Vec<ProjectSession> = Vec::new();
        let mut windows_to_close: Vec<AnyWindowHandle> = Vec::new();

        for (src_handle, src_root) in live_entries {
            if src_handle.window_id() == target_id {
                continue;
            }
            let sessions = src_root.update(cx, |root, _| root.take_all_sessions_for_merge());
            transferred_sessions.extend(sessions);
            windows_to_close.push(src_handle);
        }

        let merged_count = transferred_sessions.len();
        if merged_count == 0 {
            return 0;
        }

        let _ = target_handle.update(cx, |_, window, cx| {
            target_root.update(cx, |root, cx| {
                for session in transferred_sessions {
                    root.add_project_session(session, false, window, cx);
                }
            });
            window.activate_window();
        });

        for h in &windows_to_close {
            Self::unregister_window(h.window_id(), cx);
        }
        cx.spawn(async move |cx| {
            for h in windows_to_close {
                let _ = cx.update(|cx| {
                    let _ = h.update(cx, |_, window, _| window.remove_window());
                });
            }
        })
        .detach();

        merged_count
    }

    #[cfg(target_os = "linux")]
    pub fn reload_menu_bars(cx: &mut App) {
        if !cx.has_global::<Self>() {
            return;
        }
        let roots: Vec<Entity<StudioRootView>> = cx
            .global::<Self>()
            .windows
            .iter()
            .filter_map(|e| e.root_view.upgrade())
            .collect();
        for root in roots {
            root.update(cx, |r, cx| r.reload_menu_bar(cx));
        }
    }
}

pub fn attach_plugin_panels_snapshot(
    ws: &mut WorkspaceModel,
    plugin_panels: Vec<(String, String, String)>,
    cx: &mut gpui_kit::Context<WorkspaceModel>,
) {
    for (pid, panel_id, title) in plugin_panels {
        let target_stack = ws
            .engine
            .find_first_stack_with_component_type("inspector")
            .or_else(|| ws.engine.get_all_stacks().into_iter().next());
        let cfg = tul_core::ItemConfig::component(format!("plugin:{pid}:{panel_id}"), title);
        ws.add_component(target_stack.as_ref(), cfg, cx);
    }
}

pub fn attach_plugin_panels_to_workspace(
    studio: &Entity<StudioState>,
    workspace: &Entity<WorkspaceModel>,
    cx: &mut App,
) {
    let plugin_panels: Vec<(String, String, String)> = {
        let pm = studio.read(cx).plugin_manager.clone();
        let guard = pm.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .all_panels()
            .into_iter()
            .map(|(pid, p)| (pid.to_string(), p.id.clone(), p.title.clone()))
            .collect()
    };
    workspace.update(cx, |ws, cx| {
        attach_plugin_panels_snapshot(ws, plugin_panels, cx);
    });
}

pub fn sync_theme_for_studio(studio: &Entity<StudioState>, cx: &mut App) {
    let (settings, theme_id, plugin_theme) = {
        let s = studio.read(cx);
        (
            s.settings.clone(),
            s.settings.theme_id(),
            s.active_plugin_theme.clone(),
        )
    };
    if let Some(ref contrib) = plugin_theme {
        let custom = theme_from_contribution(contrib);
        sync_kit_theme_from_tul_theme(
            &custom,
            &contrib.id,
            settings.editor_font_family.as_deref(),
            Some(settings.clamped_font_size()),
            settings.highlight_active_line,
            cx,
        );
    } else {
        let built = tul_gpui::Theme::from_id(theme_id);
        sync_kit_theme_from_tul_theme(
            &built,
            &settings.theme,
            settings.editor_font_family.as_deref(),
            Some(settings.clamped_font_size()),
            settings.highlight_active_line,
            cx,
        );
    }
}

pub fn create_project_session(project_root: Option<PathBuf>, cx: &mut App) -> ProjectSession {
    let session_id = StudioAppRegistry::next_session_id(cx);
    let studio = cx.new(|cx| StudioState::new_for_project(project_root, cx));
    let workspace = cx.new(|_| {
        WorkspaceModel::new(LayoutSettings {
            only_resize_active_tabs: true,
            enable_minimize: true,
            enable_popout: true,
            has_headers: true,
        })
    });
    studio.update(cx, |s, _| {
        s.workspace = Some(workspace.downgrade());
    });

    let (initial_theme, initial_plugin_theme) = {
        let s = studio.read(cx);
        (s.settings.theme_id(), s.active_plugin_theme.clone())
    };

    {
        let st_close_ctx = studio.clone();
        let st_contrib = studio.clone();
        workspace.update(cx, |ws, _cx| {
            ws.on_open_tab_context_menu = Some(std::rc::Rc::new(move |cx| {
                st_close_ctx.update(cx, |s, cx| s.close_context_menu(cx));
            }));
            ws.tab_context_menu_contributor = Some(std::rc::Rc::new(
                move |stack_id, comp_id, ws_model| {
                    let mut extra = Vec::new();

                    let saved_ids: Vec<tul_core::NodeId> = ws_model
                        .engine
                        .node(stack_id)
                        .map(|st| st.children.clone())
                        .unwrap_or_default();
                    if !saved_ids.is_empty() {
                        let st_saved = st_contrib.clone();
                        let sid_saved = stack_id.clone();
                        extra.push(TabContextMenuItem::Action {
                            id: "ctx-close-saved".into(),
                            label: "Close Saved Tabs".into(),
                            disabled: false,
                            danger: false,
                            on_select: std::rc::Rc::new(move |cx| {
                                let dirty = st_saved.read(cx).dirty_files.clone();
                                let ws_opt = st_saved.read(cx).workspace_entity();
                                if let Some(ws_e) = ws_opt {
                                    ws_e.update(cx, |w, cx| {
                                        let to_close: Vec<tul_core::NodeId> = w
                                            .engine
                                            .node(&sid_saved)
                                            .map(|n| {
                                                n.children
                                                    .iter()
                                                    .filter(|cid| {
                                                        w.engine
                                                            .get_component_by_id(cid)
                                                            .and_then(|cn| cn.as_component())
                                                            .is_some_and(|c| {
                                                                if !c.is_closeable {
                                                                    return false;
                                                                }
                                                                if c.component_name == "file_editor"
                                                                    && let Some(p) = c
                                                                        .component_state
                                                                        .get("path")
                                                                        .and_then(|v| v.as_str())
                                                                {
                                                                    return !dirty.contains(
                                                                        &PathBuf::from(p),
                                                                    );
                                                                }
                                                                true
                                                            })
                                                    })
                                                    .cloned()
                                                    .collect()
                                            })
                                            .unwrap_or_default();
                                        for cid in to_close {
                                            w.close_component(&cid, cx);
                                        }
                                    });
                                }
                            }),
                        });
                    }

                    if let Some(comp) = ws_model
                        .engine
                        .get_component_by_id(comp_id)
                        .and_then(|n| n.as_component())
                        && comp.component_name == "file_editor"
                        && let Some(path_str) = comp
                            .component_state
                            .get("path")
                            .and_then(|v| v.as_str())
                            .map(ToString::to_string)
                    {
                        let path_abs = path_str.clone();
                        extra.push(TabContextMenuItem::Action {
                            id: "ctx-copy-path".into(),
                            label: "Copy Path".into(),
                            disabled: false,
                            danger: false,
                            on_select: std::rc::Rc::new(move |cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(path_abs.clone()));
                            }),
                        });

                        let path_rel_src = path_str.clone();
                        let st_rel = st_contrib.clone();
                        extra.push(TabContextMenuItem::Action {
                            id: "ctx-copy-rel-path".into(),
                            label: "Copy Relative Path".into(),
                            disabled: false,
                            danger: false,
                            on_select: std::rc::Rc::new(move |cx| {
                                let root = st_rel.read(cx).project_root.clone();
                                let p = PathBuf::from(&path_rel_src);
                                let rel = p
                                    .strip_prefix(&root)
                                    .unwrap_or(&p)
                                    .to_string_lossy()
                                    .into_owned();
                                cx.write_to_clipboard(ClipboardItem::new_string(rel));
                            }),
                        });

                        let path_rev = path_str;
                        let st_rev = st_contrib.clone();
                        extra.push(TabContextMenuItem::Action {
                            id: "ctx-reveal-tree".into(),
                            label: "Reveal in Project Tree".into(),
                            disabled: false,
                            danger: false,
                            on_select: std::rc::Rc::new(move |cx| {
                                let target = PathBuf::from(&path_rev);
                                st_rev.update(cx, |s, cx| {
                                    s.reveal_in_project_tree(target, cx);
                                });
                            }),
                        });
                    }

                    extra
                },
            ));
        });
    }

    workspace.update(cx, |ws, cx| {
        if let Some(ref contrib) = initial_plugin_theme {
            let custom = theme_from_contribution(contrib);
            ws.set_custom_theme(custom, cx);
        } else {
            ws.set_theme(initial_theme, cx);
        }

        register_studio_components(ws, &studio, cx);
        let _ = ws.load_layout(studio_default_layout(), cx);

        let plugin_panels: Vec<(String, String, String)> = {
            let pm = studio.read(cx).plugin_manager.clone();
            let guard = pm.lock().unwrap_or_else(|e| e.into_inner());
            guard
                .all_panels()
                .into_iter()
                .map(|(pid, p)| (pid.to_string(), p.id.clone(), p.title.clone()))
                .collect()
        };
        attach_plugin_panels_snapshot(ws, plugin_panels, cx);
    });

    studio.update(cx, |s, cx| {
        s.settings.record_recent_project(s.project_root.clone());
        let _ = s.settings.save_default();
        s.restore_pending_project_files(cx);
    });

    ProjectSession {
        id: session_id,
        studio,
        workspace,
    }
}

fn register_studio_components(
    ws: &mut WorkspaceModel,
    studio: &Entity<StudioState>,
    cx: &App,
) {
    macro_rules! reg {
        ($name:expr, |$ctx:ident, $w:ident, $cx:ident, $st:ident| $body:expr) => {{
            let s_outer = studio.clone();
            ws.register_component($name, move |$ctx, $w, $cx| {
                let $st = s_outer.clone();
                $cx.new(|$cx| $body).into()
            });
        }};
    }

    reg!("launcher", |ctx, w, cx, s| LauncherPanel::new(ctx, s, w, cx));
    reg!("project_files", |ctx, w, cx, s| ProjectFilesPanel::new(ctx, s, w, cx));
    reg!("search_replace", |ctx, w, cx, s| SearchReplacePanel::new(ctx, s, w, cx));
    reg!("file_editor", |ctx, w, cx, s| FileEditorPanel::new(ctx, s, w, cx));
    reg!("debugger", |ctx, w, cx, s| DebuggerPanel::new(ctx, s, w, cx));
    reg!("preview", |ctx, _w, cx, s| PreviewPanel::new(ctx, s, cx));
    reg!("inspector", |ctx, w, cx, s| InspectorPanel::new(ctx, s, w, cx));
    reg!("state_inspector", |ctx, _w, cx, s| StateInspectorPanel::new(ctx, s, cx));
    reg!("script_editor", |ctx, w, cx, s| ScriptEditorPanel::new(ctx, s, w, cx));
    reg!("codegen", |ctx, w, cx, s| CodegenPanel::new(ctx, s, w, cx));
    reg!("trace", |ctx, _w, cx, s| TracePanel::new(ctx, s, cx));
    reg!("perf", |ctx, _w, cx, s| PerfPanel::new(ctx, s, cx));
    reg!("console", |ctx, w, cx, s| ConsolePanel::new(ctx, s, w, cx));
    reg!("terminal", |ctx, w, cx, s| TerminalPanel::new(ctx, s, w, cx));
    reg!("settings", |ctx, w, cx, s| SettingsPanel::new(ctx, s, w, cx));
    reg!("welcome", |ctx, _w, cx, s| WelcomePanel::new(ctx, s, cx));
    reg!("references", |ctx, w, cx, s| ReferencesPanel::new(ctx, s, w, cx));
    reg!("local_history", |ctx, w, cx, s| LocalHistoryPanel::new(ctx, s, w, cx));

    let plugin_panels: Vec<(String, String)> = {
        let pm = studio.read(cx).plugin_manager.clone();
        let guard = pm.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .all_panels()
            .into_iter()
            .map(|(pid, p)| (pid.to_string(), p.id.clone()))
            .collect()
    };
    for (pid, panel_id) in plugin_panels {
        let s = studio.clone();
        let p_id = pid.clone();
        let pan_id = panel_id.clone();
        let comp_key = format!("plugin:{pid}:{panel_id}");
        ws.register_component(comp_key, move |ctx, w, cx| {
            let st = s.clone();
            let pid_c = p_id.clone();
            let pan_c = pan_id.clone();
            cx.new(|cx| PluginPanelView::new(ctx, st, pid_c, pan_c, w, cx))
                .into()
        });
    }
}

pub fn format_project_window_title(project_root: &Path) -> String {
    let name = project_root
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("workspace");
    format!("TulStudio — {name}")
}

pub const INTEGRATED_TITLEBAR_HEIGHT: f32 = 34.0;
pub const MACOS_TRAFFIC_LIGHT_X: f32 = 12.0;
pub const MACOS_TRAFFIC_LIGHT_Y: f32 = 11.0;

pub fn integrated_titlebar_options() -> TitlebarOptions {
    TitlebarOptions {
        title: None,
        appears_transparent: true,
        traffic_light_position: Some(point(px(MACOS_TRAFFIC_LIGHT_X), px(MACOS_TRAFFIC_LIGHT_Y))),
    }
}

pub fn studio_window_options(bounds: WindowBounds) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(bounds),
        titlebar: Some(integrated_titlebar_options()),
        // Draw our own integrated titlebar and drag via `window.start_window_move()`
        // so AppKit does not delay button clicks or double-trigger window zoom.
        app_owns_titlebar_drag: true,
        focus: true,
        show: true,
        ..Default::default()
    }
}

pub fn open_project_window(session: ProjectSession, cx: &mut App) {
    let bounds = WindowBounds::Windowed(Bounds::centered(None, size(px(1440.0), px(900.0)), cx));

    // Ensure kit theme is initialized for this window session
    if StudioAppRegistry::window_count(cx) == 0 {
        Theme::change(ThemeMode::Dark, None, cx);
        sync_theme_for_studio(&session.studio, cx);
    }

    let win_task = gpui_kit::open_window(studio_window_options(bounds), cx, move |window, cx| {
            let root = cx.new(|cx| StudioRootView::new_from_session(session, window, cx));
            let weak_root = root.downgrade();
            let win_handle = window.window_handle();
            let win_id = win_handle.window_id();
            StudioAppRegistry::register_window(win_handle, weak_root.clone(), cx);

            let weak_close = weak_root;
            window.on_window_should_close(cx, move |_window, cx| {
                StudioAppRegistry::unregister_window(win_id, cx);
                if let Some(root_entity) = weak_close.upgrade() {
                    let (transferred, studios) = root_entity.read(cx).close_snapshot();
                    if !transferred {
                        for st in studios {
                            st.update(cx, |s, cx| {
                                s.save_project_workspace_state(Some(cx));
                                s.shutdown_background_services();
                            });
                        }
                    }
                }
                true
            });

            root
        },
    );

    cx.spawn(async move |_| {
        let _ = win_task.await;
    })
    .detach();
}

pub fn clamp_tab_index_after_remove(active_idx: usize, removed_idx: usize, new_len: usize) -> usize {
    if new_len == 0 {
        return 0;
    }
    if removed_idx < active_idx {
        active_idx - 1
    } else if active_idx >= new_len {
        new_len - 1
    } else {
        active_idx
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_window_title_uses_folder_name() {
        assert_eq!(
            format_project_window_title(Path::new("/tmp/my-app")),
            "TulStudio — my-app"
        );
        assert_eq!(
            format_project_window_title(Path::new("/")),
            "TulStudio — workspace"
        );
    }

    #[test]
    fn clamp_tab_index_handles_before_active_and_last() {
        assert_eq!(clamp_tab_index_after_remove(2, 0, 2), 1);
        assert_eq!(clamp_tab_index_after_remove(1, 2, 2), 1);
        assert_eq!(clamp_tab_index_after_remove(2, 2, 2), 1);
        assert_eq!(clamp_tab_index_after_remove(0, 0, 1), 0);
        assert_eq!(clamp_tab_index_after_remove(0, 0, 0), 0);
    }

    #[test]
    fn window_project_commands_are_registered() {
        let ids: Vec<&str> = crate::studio::commands::COMMANDS
            .iter()
            .map(|c| c.id)
            .collect();
        for expected in [
            "window.merge_all_projects",
            "window.next_project_tab",
            "window.prev_project_tab",
        ] {
            assert!(ids.contains(&expected), "missing command {expected}");
        }
    }

    #[test]
    fn integrated_titlebar_options_configure_transparent_centered_traffic_lights_and_app_drag() {
        let bounds = WindowBounds::Windowed(Bounds::new(point(px(0.0), px(0.0)), size(px(1200.0), px(800.0))));
        let opts = studio_window_options(bounds);
        let tb = opts.titlebar.expect("studio windows must set titlebar options");
        assert!(tb.title.is_none());
        assert!(tb.appears_transparent);
        assert_eq!(tb.traffic_light_position, Some(point(px(12.0), px(11.0))));
        assert!(opts.app_owns_titlebar_drag);
        assert!(opts.focus);
        assert!(opts.show);
    }
}
