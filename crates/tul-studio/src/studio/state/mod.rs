mod debug_ops;
mod devtools_ops;
mod perf_ops;
mod project_ops;
mod runner_ops;

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::{App, AppContext, Context, Entity, PathPromptOptions, RenderImage, WeakEntity};
use tul_gpui::{ThemeId, WorkspaceModel};

use crate::js_engine::{demo_form_ts, SuiteScript};
use crate::locator::LocatorQuery;
use crate::perf::{PerfReport, PerfSample};
use crate::protocol::{
    AgentEvent, AgentMode, ElementInfo, FocusInfoDto, RectDto, UiSnapshot, WindowInfo,
};
use crate::repl::{JsReplSession, ReplHistory};
use crate::runner::{
    decode_png_base64, resolve_workspace_binary, LaunchConfig, LogEntry, LogSource, SandboxSession,
};
use crate::script::{append_recorded_step, demo_form_script, TestScript};
use crate::studio::commands::{
    apply_studio_keybindings_and_menus_with_context, validate_keystroke_sequence,
};
use crate::studio::debugger::{
    Breakpoint, CargoDebugTarget, DebugConsoleLine, DebugScope, DebugSession, DebugSessionStatus,
    DebugStackFrame, DebugSubTab, DebugThread, WatchItem,
};
use crate::studio::lsp::{LspManager, LspServerStatus};
use crate::studio::menus::build_studio_menus_with_context;
use crate::studio::settings::StudioSettings;
use crate::trace::RunTrace;

#[derive(Clone, Debug)]
pub struct ClosedTabEntry {
    pub component_name: String,
    pub title: String,
    pub state: serde_json::Value,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReferenceOccurrence {
    pub line: u32,
    pub col: u32,
    pub preview: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReferenceFileGroup {
    pub path: PathBuf,
    pub rel_path: String,
    pub occurrences: Vec<ReferenceOccurrence>,
}

#[derive(Clone, Debug, Default)]
pub struct ReferencesState {
    pub symbol: String,
    pub origin_path: Option<PathBuf>,
    pub origin_pos: Option<(u32, u32)>,
    pub loading: bool,
    pub groups: Vec<ReferenceFileGroup>,
    pub rev: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorCommand {
    TriggerCompletions,
    ToggleSoftWrap,
    FoldAll,
    UnfoldAll,
    OpenFind,
    OpenReplace,
    ToggleMarkdownPreview,
    ToggleMarkdownSplitPreview,
    GoToLine,
    ToggleLineComment,
    Duplicate,
    FormatDocument,
    GoToDefinition,
    FindReferences,
    RenameSymbol,
    ShowCodeActions,
    ToggleOutline,
}

pub fn default_self_binary_path() -> String {
    std::env::current_exe()
        .ok()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| "tul-studio".to_string())
}

fn resolve_custom_executable(raw: &str) -> String {
    let path = PathBuf::from(raw);
    if path.extension().and_then(|e| e.to_str()) == Some("app") && path.is_dir() {
        let macos_dir = path.join("Contents/MacOS");
        if let Some(stem) = path.file_stem() {
            let candidate = macos_dir.join(stem);
            if candidate.is_file() {
                return candidate.to_string_lossy().into_owned();
            }
        }
        if let Ok(entries) = fs::read_dir(&macos_dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_file() {
                    return p.to_string_lossy().into_owned();
                }
            }
        }
    }
    raw.to_string()
}

pub const VIEWPORT_PRESETS: &[(&str, f32, f32)] = &[
    ("1280×800", 1280.0, 800.0),
    ("1440×900", 1440.0, 900.0),
    ("1024×768", 1024.0, 768.0),
    ("800×600", 800.0, 600.0),
    ("390×844", 390.0, 844.0),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScriptMode {
    TypeScript,
    Json,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetPreset {
    DemoApp,
    TulDemo,
    TulPaint,
    Custom,
}

impl TargetPreset {
    pub const ALL: &'static [TargetPreset] = &[
        Self::DemoApp,
        Self::TulDemo,
        Self::TulPaint,
        Self::Custom,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::DemoApp => "Sandbox Demo App",
            Self::TulDemo => "TulNative Demo",
            Self::TulPaint => "TulPaint",
            Self::Custom => "Custom Command",
        }
    }

    pub fn binary_hint_expr(self, custom_program: &str) -> String {
        match self {
            Self::DemoApp => "env!(\"CARGO_BIN_EXE_tul-studio-demo-app\")".to_string(),
            Self::TulDemo => "\"tul-demo\"".to_string(),
            Self::TulPaint => "\"tul-paint\"".to_string(),
            Self::Custom => format!("{custom_program:?}"),
        }
    }

    pub fn build_launch_config(
        self,
        custom_program: &str,
        custom_args: &str,
        custom_cwd: &str,
        viewport: (f32, f32),
    ) -> Result<LaunchConfig, String> {
        let mut cfg = match self {
            Self::DemoApp => resolve_workspace_binary("tul-studio", "tul-studio-demo-app"),
            Self::TulDemo => resolve_workspace_binary("tul-demo", "tul-demo"),
            Self::TulPaint => resolve_workspace_binary("tul-paint", "tul-paint"),
            Self::Custom => {
                let prog = custom_program.trim();
                if prog.is_empty() {
                    return Err("Target application path cannot be empty".to_string());
                }
                let resolved = resolve_custom_executable(prog);
                let args: Vec<String> = custom_args
                    .split_whitespace()
                    .map(str::to_string)
                    .collect();
                LaunchConfig::command(resolved, args)
            }
        };
        if self == Self::Custom && !custom_cwd.trim().is_empty() {
            cfg = cfg.with_working_dir(PathBuf::from(custom_cwd.trim()));
        }
        Ok(cfg.with_viewport(viewport.0, viewport.1))
    }
}

pub fn decode_png_to_render_image(png_bytes: &[u8]) -> Result<Arc<RenderImage>, String> {
    let mut rgba = image::load_from_memory_with_format(png_bytes, image::ImageFormat::Png)
        .map_err(|e| format!("PNG decode failed: {e}"))?
        .into_rgba8();
    // GPUI's RenderImage expects BGRA pixel layout.
    for px in rgba.pixels_mut() {
        px.0.swap(0, 2);
    }
    Ok(Arc::new(RenderImage::new(vec![image::Frame::new(rgba)])))
}

#[derive(Clone)]
pub(super) struct CapturedFrame {
    windows: Vec<WindowInfo>,
    snapshot: UiSnapshot,
    screenshot_size: Option<(u32, u32)>,
    screenshot_image: Option<Arc<RenderImage>>,
}

pub(super) fn capture_frame(
    session: &SandboxSession,
    window_index: usize,
    include_screenshot: bool,
) -> Result<CapturedFrame, String> {
    let mut windows = Vec::new();
    for _ in 0..20 {
        windows = session
            .page_at(window_index)
            .windows()
            .map_err(|e| format!("ListWindows failed: {e}"))?;
        if !windows.is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let idx = if windows.get(window_index).is_some() {
        window_index
    } else {
        0
    };
    let page = session.page_at(idx);
    let snapshot = page
        .snapshot()
        .map_err(|e| format!("Snapshot failed: {e}"))?;
    let (screenshot_size, screenshot_image) = if include_screenshot {
        let (w, h, b64) = page
            .screenshot_base64()
            .map_err(|e| format!("Screenshot failed: {e}"))?;
        let png = decode_png_base64(&b64)?;
        let img = decode_png_to_render_image(&png)?;
        (Some((w, h)), Some(img))
    } else {
        (None, None)
    };
    Ok(CapturedFrame {
        windows,
        snapshot,
        screenshot_size,
        screenshot_image,
    })
}

#[derive(Clone, Debug)]
pub struct PreviewOverlay {
    pub bounds: RectDto,
    pub parent_bounds: Option<RectDto>,
    pub label: Option<String>,
}

#[derive(Clone, Debug)]
pub enum LastDebugLaunch {
    NativeBinary {
        program: PathBuf,
        args: Vec<String>,
        cwd: Option<PathBuf>,
        stop_on_entry: bool,
    },
    GoProgram {
        program: PathBuf,
        args: Vec<String>,
        cwd: Option<PathBuf>,
        stop_on_entry: bool,
    },
}

/// Scoped GPUI domain signal entities owned by `StudioState`.
/// Panels observe only the domains they care about, preventing unrelated
/// state updates (e.g. Inspector hover, Perf samples, Console logs) from
/// triggering a global re-render storm across all 16 views.
pub struct EditorDomain;
pub struct ProjectDomain;
pub struct DebugDomain;
pub struct DevToolsDomain;
pub struct ChromeDomain;

pub struct StudioState {
    // Domain signal entities for scoped reactive subscriptions
    pub editor_domain: Entity<EditorDomain>,
    pub project_domain: Entity<ProjectDomain>,
    pub debug_domain: Entity<DebugDomain>,
    pub devtools_domain: Entity<DevToolsDomain>,
    pub chrome_domain: Entity<ChromeDomain>,
    pub session: Option<Arc<SandboxSession>>,
    pub selected_preset: TargetPreset,
    pub custom_program: String,
    pub program_revision: u64,
    pub custom_args: String,
    pub custom_cwd: String,
    pub viewport_w: f32,
    pub viewport_h: f32,
    pub status_text: String,
    pub last_error: Option<String>,
    pub is_busy: bool,
    pub is_running_script: bool,
    pub agent_mode: AgentMode,
    pub windows: Vec<WindowInfo>,
    pub active_window_index: usize,
    pub snapshot: Option<UiSnapshot>,
    pub selected_element: Option<ElementInfo>,
    pub selected_locator: Option<LocatorQuery>,
    pub selected_history: Vec<ElementInfo>,
    pub hovered_element: Option<ElementInfo>,
    pub paint_flashing: bool,
    pub event_monitor: bool,
    pub focus_info: Option<FocusInfoDto>,
    pub registered_states: Vec<String>,
    pub selected_state_name: Option<String>,
    pub selected_state_json: Option<String>,
    pub latest_screenshot: Option<Arc<RenderImage>>,
    pub latest_screenshot_size: Option<(u32, u32)>,
    pub live_preview_enabled: bool,
    pub script_mode: ScriptMode,
    pub ts_source: String,
    pub ts_revision: u64,
    pub suite_dir: Option<PathBuf>,
    pub suite_scripts: Vec<SuiteScript>,
    pub active_suite_index: Option<usize>,
    pub suite_results: HashMap<usize, bool>,
    pub script: TestScript,
    pub script_revision: u64,
    pub run_trace: Option<RunTrace>,
    pub selected_trace_step: Option<usize>,
    pub trace_screenshots: HashMap<usize, Arc<RenderImage>>,
    pub logs: Vec<LogEntry>,
    pub console_filter: Option<LogSource>,
    pub console_search: String,
    pub repl: Option<Arc<JsReplSession>>,
    pub repl_busy: bool,
    pub repl_history: ReplHistory,
    pub inspector_filter: String,
    pub inspector_tree_mode: bool,
    pub collapsed_paths: HashSet<String>,
    pub perf_samples: Vec<PerfSample>,
    pub perf_report: Option<PerfReport>,
    pub is_profiling: bool,
    pub is_benchmarking: bool,
    pub(super) perf_stop_flag: Option<Arc<AtomicBool>>,
    pub(super) last_polled_log_count: usize,
    pub(super) last_polled_log_tail_ms: Option<u64>,
    pub(super) last_inspector_hover_key: Option<String>,
    pub hovered_preview_overlay: Option<PreviewOverlay>,
    pub selected_preview_overlay: Option<PreviewOverlay>,

    // Project / Multi-file IDE & LSP state
    pub workspace: Option<WeakEntity<WorkspaceModel>>,
    pub project_root: PathBuf,
    pub project_tree_revision: u64,
    pub active_file_path: Option<PathBuf>,
    pub pending_navigation: Option<(PathBuf, u32, u32, u64)>,
    pub(super) next_nav_seq: u64,
    pub save_request_seq: u64,
    pub save_all_request_seq: u64,
    pub revert_request_seq: u64,
    pub closed_tab_history: Vec<ClosedTabEntry>,
    pub lsp_manager: Arc<LspManager>,
    pub search_index: Arc<crate::studio::search::ProjectSearchIndex>,
    pub lsp_rust_status: LspServerStatus,
    pub lsp_ts_status: LspServerStatus,
    pub lsp_go_status: LspServerStatus,
    pub lsp_plugin_statuses: HashMap<String, LspServerStatus>,
    pub lsp_diagnostics: HashMap<PathBuf, Vec<lsp_types::Diagnostic>>,
    pub lsp_diagnostics_rev: u64,

    // enterpise-style Rust Debugger (DAP / lldb-dap) state
    pub debug_targets: Vec<CargoDebugTarget>,
    pub debug_selected_target: usize,
    pub debug_active_target_label: Option<String>,
    pub last_debug_launch: Option<LastDebugLaunch>,
    pub debug_target_args: String,
    pub debug_stop_on_entry: bool,
    pub debug_session: Option<Arc<DebugSession>>,
    pub debug_status: DebugSessionStatus,
    pub debug_sub_tab: DebugSubTab,
    pub debug_threads: Vec<DebugThread>,
    pub debug_selected_thread: Option<i64>,
    pub debug_frames: Vec<DebugStackFrame>,
    pub debug_selected_frame: Option<usize>,
    pub debug_scopes: Vec<DebugScope>,
    pub debug_watches: Vec<WatchItem>,
    pub debug_eval_result: Option<(String, bool)>,
    pub debug_console: Vec<DebugConsoleLine>,
    pub debug_breakpoints: HashMap<PathBuf, Vec<Breakpoint>>,
    pub debug_breakpoints_muted: bool,
    pub debug_breakpoints_rev: u64,
    pub(super) next_breakpoint_id: u64,
    pub(super) temp_run_to_cursor: Option<(PathBuf, u32)>,
    pub launch_with_debugger: bool,
    pub(super) last_launched_with_debugger: bool,
    pub(super) pending_sandbox_cancel: Option<Arc<AtomicBool>>,

    // Settings, Custom Keybindings & Command Palette
    pub settings: StudioSettings,
    pub settings_revision: u64,
    pub command_palette_open: bool,
    pub command_palette_seq: u64,
    pub pending_palette_scope: Option<crate::studio::search::SearchScope>,
    pub editor_command_seq: u64,
    pub pending_editor_command: Option<EditorCommand>,
    pub plugin_manager: Arc<std::sync::Mutex<tul_plugin_host::PluginManager>>,
    pub debug_plugin_id: Option<String>,
    pub is_sandbox_host: bool,
    pub plugin_debug_proxy: Option<Arc<tul_plugin_host::PluginDebugProxyServer>>,
    pub plugin_editor_decorations: HashMap<String, Vec<tul_plugin_abi::EditorDecoration>>,
    pub builtin_editor_decorations: HashMap<String, Vec<tul_plugin_abi::EditorDecoration>>,
    pub buffer_revisions: HashMap<PathBuf, u64>,
    pub dirty_files: HashSet<PathBuf>,
    pub terminal_manager: Arc<std::sync::Mutex<crate::studio::terminal::TerminalManager>>,
    pub run_configs: crate::studio::run_configs::RunConfigStore,
    pub pending_restore_files: Vec<String>,
    pub pending_restore_active_file: Option<String>,
    pub plugin_ui_revision: u64,
    pub settings_requested_category: Option<String>,
    pub settings_category_seq: u64,
    pub active_plugin_theme: Option<tul_plugin_abi::ThemeContribution>,
    pub preview_plugin_theme: Option<tul_plugin_abi::ThemeContribution>,
    pub active_editor_status: Arc<std::sync::Mutex<Option<String>>>,
    pub active_editor_context: Arc<std::sync::Mutex<ActiveEditorContextSnapshot>>,
    pub latest_feedback_layout_snapshot: Option<String>,
    pub latest_feedback_screenshot: Option<String>,
    pub active_context_menu: Option<tul_ui::ContextMenuState>,
    pub search_folder_filter: Option<String>,
    pub search_folder_seq: u64,
    pub reveal_in_tree_path: Option<PathBuf>,
    pub reveal_in_tree_seq: u64,
    pub references_state: ReferencesState,
    pub local_history: crate::studio::local_history::LocalHistoryStore,
    pub local_history_target_path: Option<PathBuf>,
    pub local_history_seq: u64,
    pub reload_file_path: Option<PathBuf>,
    pub reload_file_seq: u64,
    pub pending_open_project: Option<PathBuf>,
}

impl StudioState {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self::new_for_project(None, cx)
    }

    pub fn new_for_project(initial_root: Option<PathBuf>, cx: &mut Context<Self>) -> Self {
        let project_root = initial_root
            .map(|p| project_ops::canonicalize_or_clone(&p))
            .unwrap_or_else(project_ops::detect_default_project_root);
        let _ = crate::studio::project_state::ProjectWorkspaceState::ensure_project_dir(&project_root);
        let ws_state = crate::studio::project_state::ProjectWorkspaceState::load(&project_root);
        let lsp_manager = LspManager::new(project_root.clone());
        let search_index = crate::studio::search::ProjectSearchIndex::new(project_root.clone());
        search_index.start_indexing(project_root.clone());
        let search_wake_rx = search_index.wake_receiver();
        cx.spawn(async move |weak, cx| {
            while search_wake_rx.recv().await.is_ok() {
                if weak.update(cx, |this, cx| this.notify_chrome(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        let settings = StudioSettings::load_default();
        let stop_on_entry = settings.debug_stop_on_entry;
        let mut plugin_mgr = tul_plugin_host::PluginManager::default();
        plugin_mgr.set_kv_root(crate::studio::project_state::ProjectWorkspaceState::plugins_kv_dir(&project_root));
        let plugins_dir = std::env::var_os("TUL_PLUGINS_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| project_root.join("plugins"));
        if plugins_dir.is_dir() {
            plugin_mgr.load_directory_with_disabled(&plugins_dir, &settings.disabled_plugins);
        }
        let plugin_lsp_specs: Vec<_> = plugin_mgr
            .all_lsp_servers()
            .into_iter()
            .map(|(_, s)| s.clone())
            .collect();
        lsp_manager.register_plugin_lsp_servers(plugin_lsp_specs);
        let has_go_plugin = plugin_mgr
            .all_lsp_servers()
            .iter()
            .any(|(_, s)| s.language_id.eq_ignore_ascii_case("go"))
            || plugin_mgr
                .all_dap_adapters()
                .iter()
                .any(|(_, d)| d.language_id.eq_ignore_ascii_case("go"));
        let is_sandbox_host = std::env::var("TUL_SANDBOX_HOST")
            .is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
        let debug_plugin_id = std::env::var("TUL_PLUGIN_DEBUG_ID")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        if let Some(ref pid) = debug_plugin_id
            && let Some(arc) = plugin_mgr.plugins.get(pid)
            && let Ok(mut inst) = arc.lock()
        {
            inst.set_debug_enabled(true);
        }
        let plugin_manager = Arc::new(std::sync::Mutex::new(plugin_mgr));
        let terminal_manager = Arc::new(std::sync::Mutex::new(
            crate::studio::terminal::TerminalManager::default(),
        ));
        let mut run_configs =
            crate::studio::run_configs::RunConfigStore::load_or_default(&project_root);
        if has_go_plugin && run_configs.merge_discovered_go_configs(&project_root) {
            let _ = run_configs.save(&project_root);
        }
        if let Some(ref active_rc) = ws_state.active_run_config_id {
            run_configs.set_active(active_rc);
        }

        let mut restored_bps: HashMap<PathBuf, Vec<Breakpoint>> = HashMap::new();
        let mut next_bp_id = 1u64;
        for saved in &ws_state.breakpoints {
            let bp_path = PathBuf::from(&saved.file);
            let id = next_bp_id;
            next_bp_id += 1;
            restored_bps.entry(bp_path.clone()).or_default().push(Breakpoint {
                id,
                path: bp_path,
                line: saved.line,
                enabled: saved.enabled,
                condition: saved.condition.clone(),
                verified: false,
                message: None,
            });
        }

        // Event-driven LSP watcher: wakes immediately on diagnostics/status notifications.
        let lsp_mgr_watch = lsp_manager.clone();
        cx.spawn(async move |weak, cx| {
            while let Ok(first) = lsp_mgr_watch.recv_notification().await {
                let mut batch = vec![first];
                batch.extend(lsp_mgr_watch.drain_notifications());
                if weak
                    .update(cx, |this, cx| this.apply_lsp_notifications(batch, cx))
                    .is_err()
                {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(8))
                    .await;
            }
        })
        .detach();

        // Adaptive sandbox poll loop (LSP and DAP are event-driven above).
        cx.spawn(async move |weak, cx| {
            let mut next_delay_ms = 250u64;
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(next_delay_ms))
                    .await;
                let res = weak.update(cx, |this, cx| {
                    this.poll_session_events(cx);
                    if this.session.is_some() {
                        60
                    } else {
                        1000
                    }
                });
                match res {
                    Ok(delay) => next_delay_ms = delay,
                    Err(_) => break,
                }
            }
        })
        .detach();

        let editor_domain = cx.new(|_| EditorDomain);
        let project_domain = cx.new(|_| ProjectDomain);
        let debug_domain = cx.new(|_| DebugDomain);
        let devtools_domain = cx.new(|_| DevToolsDomain);
        let chrome_domain = cx.new(|_| ChromeDomain);

        let mut state = Self {
            editor_domain,
            project_domain,
            debug_domain,
            devtools_domain,
            chrome_domain,
            session: None,
            selected_preset: TargetPreset::Custom,
            custom_program: ws_state
                .custom_program
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(default_self_binary_path),
            program_revision: 1,
            custom_args: ws_state.custom_args.clone().unwrap_or_default(),
            custom_cwd: ws_state.custom_cwd.clone().unwrap_or_default(),
            viewport_w: ws_state.viewport_w.unwrap_or(1100.0),
            viewport_h: ws_state.viewport_h.unwrap_or(760.0),
            status_text: "Idle — select a target and launch sandbox".to_string(),
            last_error: None,
            is_busy: false,
            is_running_script: false,
            agent_mode: AgentMode::Idle,
            windows: Vec::new(),
            active_window_index: 0,
            snapshot: None,
            selected_element: None,
            selected_locator: None,
            selected_history: Vec::new(),
            hovered_element: None,
            paint_flashing: false,
            event_monitor: false,
            focus_info: None,
            registered_states: Vec::new(),
            selected_state_name: None,
            selected_state_json: None,
            latest_screenshot: None,
            latest_screenshot_size: None,
            live_preview_enabled: false,
            script_mode: ScriptMode::TypeScript,
            ts_source: demo_form_ts(),
            ts_revision: 1,
            suite_dir: None,
            suite_scripts: Vec::new(),
            active_suite_index: None,
            suite_results: HashMap::new(),
            script: demo_form_script(),
            script_revision: 1,
            run_trace: None,
            selected_trace_step: None,
            trace_screenshots: HashMap::new(),
            logs: Vec::new(),
            console_filter: None,
            console_search: String::new(),
            repl: None,
            repl_busy: false,
            repl_history: ReplHistory::load_default(),
            inspector_filter: String::new(),
            inspector_tree_mode: true,
            collapsed_paths: HashSet::new(),
            perf_samples: Vec::new(),
            perf_report: None,
            is_profiling: false,
            is_benchmarking: false,
            perf_stop_flag: None,
            last_polled_log_count: 0,
            last_polled_log_tail_ms: None,
            last_inspector_hover_key: None,
            hovered_preview_overlay: None,
            selected_preview_overlay: None,
            workspace: None,
            local_history: crate::studio::local_history::LocalHistoryStore::new(project_root.clone()),
            project_root,
            project_tree_revision: 1,
            active_file_path: None,
            pending_navigation: None,
            next_nav_seq: 1,
            save_request_seq: 0,
            save_all_request_seq: 0,
            revert_request_seq: 0,
            closed_tab_history: Vec::new(),
            lsp_manager,
            search_index,
            lsp_rust_status: LspServerStatus::Stopped,
            lsp_ts_status: LspServerStatus::Stopped,
            lsp_go_status: LspServerStatus::Stopped,
            lsp_plugin_statuses: HashMap::new(),
            lsp_diagnostics: HashMap::new(),
            lsp_diagnostics_rev: 0,
            debug_targets: Vec::new(),
            debug_selected_target: 0,
            debug_active_target_label: None,
            last_debug_launch: None,
            debug_target_args: String::new(),
            debug_stop_on_entry: stop_on_entry,
            debug_session: None,
            debug_status: DebugSessionStatus::Idle,
            debug_sub_tab: DebugSubTab::Debugger,
            debug_threads: Vec::new(),
            debug_selected_thread: None,
            debug_frames: Vec::new(),
            debug_selected_frame: None,
            debug_scopes: Vec::new(),
            debug_watches: Vec::new(),
            debug_eval_result: None,
            debug_console: Vec::new(),
            debug_breakpoints: restored_bps,
            debug_breakpoints_muted: false,
            debug_breakpoints_rev: 0,
            next_breakpoint_id: next_bp_id,
            temp_run_to_cursor: None,
            launch_with_debugger: ws_state.launch_with_debugger,
            last_launched_with_debugger: false,
            pending_sandbox_cancel: None,
            settings,
            settings_revision: 1,
            command_palette_open: false,
            command_palette_seq: 0,
            pending_palette_scope: None,
            editor_command_seq: 0,
            pending_editor_command: None,
            plugin_manager,
            debug_plugin_id,
            is_sandbox_host,
            plugin_debug_proxy: None,
            plugin_editor_decorations: HashMap::new(),
            builtin_editor_decorations: HashMap::new(),
            buffer_revisions: HashMap::new(),
            dirty_files: HashSet::new(),
            terminal_manager,
            run_configs,
            pending_restore_files: ws_state.open_files,
            pending_restore_active_file: ws_state.active_file,
            plugin_ui_revision: 1,
            settings_requested_category: None,
            settings_category_seq: 0,
            active_plugin_theme: None,
            preview_plugin_theme: None,
            active_editor_status: Arc::new(std::sync::Mutex::new(None)),
            active_editor_context: Arc::new(std::sync::Mutex::new(ActiveEditorContextSnapshot::default())),
            latest_feedback_layout_snapshot: None,
            latest_feedback_screenshot: None,
            active_context_menu: None,
            search_folder_filter: None,
            search_folder_seq: 0,
            reveal_in_tree_path: None,
            reveal_in_tree_seq: 0,
            references_state: ReferencesState::default(),
            local_history_target_path: None,
            local_history_seq: 0,
            reload_file_path: None,
            reload_file_seq: 0,
            pending_open_project: None,
        };
        if let (Some(pid), Ok(proxy_file)) = (
            state.debug_plugin_id.clone(),
            std::env::var("TUL_PLUGIN_DEBUG_PROXY_FILE"),
        ) {
            let manifest_opt = state
                .plugin_manager
                .lock()
                .ok()
                .and_then(|pm| {
                    pm.plugins
                        .get(&pid)
                        .map(|i| i.lock().unwrap_or_else(|e| e.into_inner()).manifest().clone())
                })
                .or_else(|| {
                    let toml_path = state
                        .project_root
                        .join("plugins")
                        .join(&pid)
                        .join("plugin.toml");
                    let raw = std::fs::read_to_string(toml_path).ok()?;
                    tul_plugin_abi::PluginManifest::from_toml(&raw).ok()
                });
            if let Some(manifest) = manifest_opt {
                let kv_path =
                    crate::studio::project_state::ProjectWorkspaceState::plugins_kv_dir(
                        &state.project_root,
                    )
                    .join(format!("{pid}-sandbox"))
                    .join("kv.json");
                let mut hs = tul_plugin_host::HostState::new_for_proxy(manifest, Some(kv_path));
                hs.active_context.workspace_root =
                    state.project_root.to_string_lossy().into_owned();
                let host_state = Arc::new(std::sync::Mutex::new(hs));
                if let Ok(proxy) = tul_plugin_host::PluginDebugProxyServer::start(host_state) {
                    let addr = proxy.addr().to_string();
                    let tmp_path = format!("{proxy_file}.tmp");
                    if std::fs::write(&tmp_path, &addr).is_ok() {
                        let _ = std::fs::rename(&tmp_path, &proxy_file);
                    }
                    state.plugin_debug_proxy = Some(Arc::new(proxy));
                    state.status_text = format!(
                        "Sandbox IDE Host for plugin `{pid}` — Debug Proxy at {addr}"
                    );
                }
            }
        }
        state.refresh_debug_targets(cx);
        state.restore_saved_plugin_theme();
        state
    }

    pub fn restore_saved_plugin_theme(&mut self) {
        let Some(ref target_id) = self.settings.plugin_theme_id else {
            return;
        };
        if let Ok(pm) = self.plugin_manager.lock() {
            for (_pid, contrib) in pm.all_themes() {
                if &contrib.id == target_id {
                    self.active_plugin_theme = Some(contrib);
                    return;
                }
            }
        }
    }

    pub fn sync_plugin_editor_decorations(&mut self) {
        if let Ok(pm) = self.plugin_manager.lock() {
            self.plugin_editor_decorations = pm.all_editor_decorations();
        }
    }

    pub fn bump_buffer_rev(&mut self, path: &std::path::Path) -> u64 {
        let entry = self.buffer_revisions.entry(path.to_path_buf()).or_insert(1);
        *entry += 1;
        *entry
    }

    pub fn editor_decorations_for(
        &self,
        path: &std::path::Path,
    ) -> Vec<tul_plugin_abi::EditorDecoration> {
        let path_str = path.to_string_lossy();
        let mut out = Vec::new();
        for map in [&self.builtin_editor_decorations, &self.plugin_editor_decorations] {
            if let Some(list) = map.get(path_str.as_ref()) {
                out.extend(list.iter().cloned());
            } else if let Some((_, list)) = map.iter().find(|(k, _)| path_str.ends_with(k.as_str()))
            {
                out.extend(list.iter().cloned());
            }
        }
        out
    }

    pub fn effective_theme(&self) -> tul_gpui::Theme {
        if let Some(ref contrib) = self.preview_plugin_theme {
            crate::studio::panels::theme_from_contribution(contrib)
        } else if let Some(ref contrib) = self.active_plugin_theme {
            crate::studio::panels::theme_from_contribution(contrib)
        } else {
            tul_gpui::Theme::from_id(self.settings.theme_id())
        }
    }

    pub fn resolved_effective_theme(&self, cx: &gpui_kit::App) -> tul_gpui::Theme {
        let mut theme = self.effective_theme();
        if let Some(ref fam) = self.settings.editor_font_family
            && !fam.trim().is_empty()
        {
            theme.mono_font_family = fam.trim().to_string().into();
        }
        theme.with_resolved_fonts(tul_gpui::cached_installed_fonts(cx))
    }

    pub fn set_preview_plugin_theme(
        &mut self,
        preview: Option<tul_plugin_abi::ThemeContribution>,
        cx: &mut Context<Self>,
    ) {
        self.preview_plugin_theme = preview;
        let custom = self.resolved_effective_theme(cx);
        let tag = self
            .preview_plugin_theme
            .as_ref()
            .map(|c| format!("preview:{}", c.id))
            .or_else(|| self.active_plugin_theme.as_ref().map(|c| c.id.clone()))
            .unwrap_or_else(|| self.settings.theme.clone());
        if let Some(ws) = self.workspace.as_ref().and_then(|w| w.upgrade()) {
            let t_clone = custom.clone();
            ws.update(cx, |w, cx| w.set_custom_theme(t_clone, cx));
        }
        crate::studio::panels::sync_kit_theme_from_tul_theme(
            &custom,
            &tag,
            self.settings.editor_font_family.as_deref(),
            Some(self.settings.clamped_font_size()),
            self.settings.highlight_active_line,
            cx,
        );
        self.settings_revision += 1;
        self.notify_all(cx);
    }

    pub fn notify_editor(&self, cx: &mut Context<Self>) {
        self.editor_domain.update(cx, |_, cx| cx.notify());
    }

    pub fn notify_project(&self, cx: &mut Context<Self>) {
        self.project_domain.update(cx, |_, cx| cx.notify());
    }

    pub fn reveal_in_project_tree(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.active_file_path = Some(path.clone());
        self.reveal_in_tree_path = Some(path);
        self.reveal_in_tree_seq += 1;
        self.open_or_activate_panel("project_files", "Project Files", cx);
        self.notify_project(cx);
    }

    pub fn open_local_history(&mut self, path: Option<PathBuf>, cx: &mut Context<Self>) {
        let target = path.or_else(|| self.active_file_path.clone());
        self.local_history_target_path = target;
        self.local_history_seq += 1;
        self.open_or_activate_panel("local_history", "Local History", cx);
        self.notify_project(cx);
    }

    pub fn request_reload_file(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.reload_file_path = Some(path);
        self.reload_file_seq += 1;
        self.notify_editor(cx);
    }

    pub fn notify_debug(&self, cx: &mut Context<Self>) {
        self.debug_domain.update(cx, |_, cx| cx.notify());
    }

    pub fn notify_debug_and_editor(&self, cx: &mut Context<Self>) {
        self.debug_domain.update(cx, |_, cx| cx.notify());
        self.editor_domain.update(cx, |_, cx| cx.notify());
    }

    pub fn notify_devtools(&self, cx: &mut Context<Self>) {
        self.devtools_domain.update(cx, |_, cx| cx.notify());
    }

    pub fn notify_chrome(&self, cx: &mut Context<Self>) {
        self.chrome_domain.update(cx, |_, cx| cx.notify());
    }

    pub fn notify_all(&self, cx: &mut Context<Self>) {
        self.editor_domain.update(cx, |_, cx| cx.notify());
        self.project_domain.update(cx, |_, cx| cx.notify());
        self.debug_domain.update(cx, |_, cx| cx.notify());
        self.devtools_domain.update(cx, |_, cx| cx.notify());
        self.chrome_domain.update(cx, |_, cx| cx.notify());
        cx.notify();
    }

    pub fn apply_plugin_theme(
        &mut self,
        contrib: &tul_plugin_abi::ThemeContribution,
        cx: &mut Context<Self>,
    ) {
        self.active_plugin_theme = Some(contrib.clone());
        self.preview_plugin_theme = None;
        self.settings.plugin_theme_id = Some(contrib.id.clone());
        self.settings_revision += 1;
        let custom = self.resolved_effective_theme(cx);
        if let Some(ws) = self.workspace.as_ref().and_then(|w| w.upgrade()) {
            ws.update(cx, |w, cx| w.set_custom_theme(custom.clone(), cx));
        }
        crate::studio::panels::sync_kit_theme_from_tul_theme(
            &custom,
            &contrib.id,
            self.settings.editor_font_family.as_deref(),
            Some(self.settings.clamped_font_size()),
            self.settings.highlight_active_line,
            cx,
        );
        if let Err(err) = self.settings.save_default() {
            self.last_error = Some(err);
        }
        self.schedule_menu_refresh(cx);
        self.status_text = format!("Applied plugin theme: {}", contrib.name);
        self.notify_all(cx);
    }

    pub fn open_plugin_panel(
        &mut self,
        plugin_id: &str,
        panel_id: &str,
        title: &str,
        cx: &mut Context<Self>,
    ) {
        let comp_type = format!("plugin:{plugin_id}:{panel_id}");
        if let Some(ws) = self.workspace.as_ref().and_then(|w| w.upgrade()) {
            ws.update(cx, |w, cx| {
                let target_stack = w
                    .engine
                    .find_first_stack_with_component_type("inspector")
                    .or_else(|| w.engine.get_all_stacks().into_iter().next());
                let cfg = tul_core::ItemConfig::component(comp_type, title);
                w.add_component(target_stack.as_ref(), cfg, cx);
            });
        }
        self.notify_all(cx);
    }

    pub fn set_plugin_enabled(
        &mut self,
        plugin_id: &str,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let res = {
            let mut mgr = self
                .plugin_manager
                .lock()
                .map_err(|_| "Plugin manager lock poisoned".to_string())?;
            if enabled {
                mgr.enable_plugin(plugin_id)?;
                Ok(())
            } else {
                mgr.disable_plugin(plugin_id);
                Ok(())
            }
        };
        if let Err(err) = res {
            self.status_text = format!("Failed to enable {plugin_id}: {err}");
            self.notify_chrome(cx);
            return Err(err);
        }

        if enabled {
            self.settings.disabled_plugins.remove(plugin_id);
        } else {
            self.settings.disabled_plugins.insert(plugin_id.to_string());
        }
        if let Err(err) = self.settings.save_default() {
            self.last_error = Some(err);
        }

        let (plugin_lsp_specs, contributed_themes) = {
            let mgr = self
                .plugin_manager
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let lsp_specs: Vec<_> = mgr
                .all_lsp_servers()
                .into_iter()
                .map(|(_, s)| s.clone())
                .collect();
            let themes: Vec<String> = mgr
                .all_themes()
                .into_iter()
                .map(|(_, t)| t.id.clone())
                .collect();
            (lsp_specs, themes)
        };
        self.lsp_manager.register_plugin_lsp_servers(plugin_lsp_specs);

        if !enabled {
            self.plugin_editor_decorations.remove(plugin_id);
            if let Some(ref active) = self.active_plugin_theme
                && !contributed_themes.iter().any(|id| id == &active.id)
            {
                self.active_plugin_theme = None;
                self.settings.plugin_theme_id = None;
                let _ = self.settings.save_default();
                let fallback = self.settings.theme_id();
                if let Some(ws) = self.workspace.as_ref().and_then(|w| w.upgrade()) {
                    ws.update(cx, |w, cx| w.set_theme(fallback, cx));
                }
                let built = tul_gpui::Theme::from_id(fallback);
                crate::studio::panels::sync_kit_theme_from_tul_theme(
                    &built,
                    &self.settings.theme,
                    self.settings.editor_font_family.as_deref(),
                    Some(self.settings.clamped_font_size()),
                    self.settings.highlight_active_line,
                    cx,
                );
            }
        } else if let Some(ws) = self.workspace.as_ref().and_then(|w| w.upgrade()) {
            let panels_to_register: Vec<(String, String)> = {
                let mgr = self
                    .plugin_manager
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                mgr.all_panels()
                    .into_iter()
                    .filter(|(pid, _)| pid == plugin_id)
                    .map(|(pid, p)| (pid.to_string(), p.id.clone()))
                    .collect()
            };
            let st_weak = cx.entity().clone();
            ws.update(cx, |w, _cx| {
                for (pid, pan_id) in panels_to_register {
                    let s = st_weak.clone();
                    let p_id = pid.clone();
                    let pan = pan_id.clone();
                    let comp_key = format!("plugin:{pid}:{pan_id}");
                    w.register_component(comp_key, move |ctx, win, cx| {
                        let st = s.clone();
                        let pid_c = p_id.clone();
                        let pan_c = pan.clone();
                        cx.new(|cx| {
                            crate::studio::panels::PluginPanelView::new(
                                ctx, st, pid_c, pan_c, win, cx,
                            )
                        })
                        .into()
                    });
                }
            });
        }

        self.plugin_ui_revision += 1;
        self.status_text = if enabled {
            format!("Enabled plugin: {plugin_id}")
        } else {
            format!("Disabled plugin: {plugin_id}")
        };
        self.schedule_menu_refresh(cx);
        self.notify_all(cx);
        Ok(())
    }

    pub fn reload_plugins(
        &mut self,
        plugin_id: Option<&str>,
        reset_state: bool,
        cx: &mut Context<Self>,
    ) -> Result<tul_plugin_host::PluginReloadReport, String> {
        let disabled = self.settings.disabled_plugins.clone();
        let report = {
            let mut mgr = self
                .plugin_manager
                .lock()
                .map_err(|_| "Plugin manager lock poisoned".to_string())?;
            if let Some(pid) = plugin_id {
                let entry = mgr.reload_plugin(pid, reset_state)?;
                tul_plugin_host::PluginReloadReport {
                    reloaded: vec![entry],
                    errors: Default::default(),
                }
            } else {
                mgr.reload_all_with_disabled(reset_state, &disabled)
            }
        };
        self.plugin_ui_revision += 1;
        self.restore_saved_plugin_theme();
        if let Some(ref contrib) = self.active_plugin_theme {
            let custom = self.resolved_effective_theme(cx);
            if let Some(ws) = self.workspace.as_ref().and_then(|w| w.upgrade()) {
                let ws_theme = custom.clone();
                ws.update(cx, |w, cx| w.set_custom_theme(ws_theme, cx));
            }
            crate::studio::panels::sync_kit_theme_from_tul_theme(
                &custom,
                &contrib.id,
                self.settings.editor_font_family.as_deref(),
                Some(self.settings.clamped_font_size()),
                self.settings.highlight_active_line,
                cx,
            );
        }
        self.status_text = format!("Reloaded {} plugin(s)", report.reloaded.len());
        self.schedule_menu_refresh(cx);
        self.notify_chrome(cx);
        Ok(report)
    }

    pub fn browse_and_load_plugin(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Select Plugin Folder (containing plugin.toml)".into()),
        });
        cx.spawn(async move |weak, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(dir) = paths.into_iter().next() else {
                return;
            };
            let _ = weak.update(cx, |s, cx| {
                let res = s
                    .plugin_manager
                    .lock()
                    .map_err(|_| "Plugin manager lock poisoned".to_string())
                    .and_then(|mut mgr| mgr.load_plugin_dir(&dir));
                match res {
                    Ok(pid) => {
                        s.debug_plugin_id = Some(pid.clone());
                        s.plugin_ui_revision += 1;
                        s.status_text = format!("Loaded plugin `{pid}`");
                        s.schedule_menu_refresh(cx);
                        s.notify_debug(cx);
                        s.notify_chrome(cx);
                    }
                    Err(err) => {
                        s.last_error = Some(err.clone());
                        s.status_text = format!("Failed to load plugin: {err}");
                        s.notify_chrome(cx);
                    }
                }
            });
        })
        .detach();
    }

    pub fn open_terminal_tab(
        &self,
        session_id: &str,
        title: &str,
        cx: &mut Context<Self>,
    ) {
        if let Some(ws) = self.workspace.as_ref().and_then(|w| w.upgrade()) {
            ws.update(cx, |w, cx| {
                let target_stack = w
                    .engine
                    .find_first_stack_with_component_type("terminal")
                    .or_else(|| w.engine.find_first_stack_with_component_type("console"))
                    .or_else(|| w.engine.find_first_stack_with_component_type("debugger"))
                    .or_else(|| w.engine.active_stack().cloned());
                let cfg = tul_core::ItemConfig::component("terminal", title)
                    .with_state(serde_json::json!({ "session_id": session_id }));
                w.add_component(target_stack.as_ref(), cfg, cx);
            });
        }
    }

    pub fn spawn_terminal_shell(&mut self, cx: &mut Context<Self>) -> Result<String, String> {
        let cwd = self.project_root.clone();
        self.spawn_terminal_shell_in_dir(cwd, cx)
    }

    pub fn spawn_terminal_shell_in_dir(
        &mut self,
        cwd: PathBuf,
        cx: &mut Context<Self>,
    ) -> Result<String, String> {
        let (id, title) = {
            let mut tm = self
                .terminal_manager
                .lock()
                .map_err(|_| "Terminal manager lock poisoned".to_string())?;
            let id = tm.new_shell(cwd)?;
            let title = tm
                .session_by_id(&id)
                .map(|s| s.title.clone())
                .unwrap_or_else(|| id.clone());
            (id, title)
        };
        self.open_terminal_tab(&id, &title, cx);
        self.status_text = format!("Opened terminal {title}");
        self.notify_all(cx);
        Ok(id)
    }

    pub fn find_in_folder(&mut self, folder: String, cx: &mut Context<Self>) {
        self.search_folder_filter = Some(folder);
        self.search_folder_seq += 1;
        self.open_or_activate_panel("search_replace", "Search", cx);
        self.notify_project(cx);
        self.notify_chrome(cx);
    }

    pub fn collect_open_editor_files(&self, cx: &App) -> Vec<String> {
        let mut files = Vec::new();
        let Some(ws_entity) = self.workspace_entity() else {
            return files;
        };
        let ws = ws_entity.read(cx);
        for stack_id in ws.engine.get_all_stacks() {
            if let Some(stack_node) = ws.engine.node(&stack_id) {
                for child_id in &stack_node.children {
                    if let Some(child_node) = ws.engine.node(child_id)
                        && let tul_core::NodeKind::Component(comp) = &child_node.kind
                        && comp.component_name == "file_editor"
                        && let Some(path) = comp.component_state.get("path").and_then(|v| v.as_str())
                        && !files.iter().any(|f| f == path)
                    {
                        files.push(path.to_string());
                    }
                }
            }
        }
        files
    }

    pub fn build_project_workspace_state(
        &self,
        cx: Option<&App>,
    ) -> crate::studio::project_state::ProjectWorkspaceState {
        let mut open_files = cx
            .map(|c| self.collect_open_editor_files(c))
            .unwrap_or_default();
        if open_files.is_empty() && !self.pending_restore_files.is_empty() {
            open_files = self.pending_restore_files.clone();
        }
        let active_file = self
            .active_file_path
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
            .or_else(|| self.pending_restore_active_file.clone());
        let mut breakpoints = Vec::new();
        for (path, bps) in &self.debug_breakpoints {
            let file = path.to_string_lossy().into_owned();
            for bp in bps {
                breakpoints.push(crate::studio::project_state::SavedBreakpoint {
                    file: file.clone(),
                    line: bp.line,
                    enabled: bp.enabled,
                    condition: bp.condition.clone(),
                });
            }
        }
        breakpoints.sort_by(|a, b| a.file.cmp(&b.file).then_with(|| a.line.cmp(&b.line)));

        crate::studio::project_state::ProjectWorkspaceState {
            open_files,
            active_file,
            breakpoints,
            active_run_config_id: self.run_configs.active_id.clone(),
            custom_program: Some(self.custom_program.clone()),
            custom_args: (!self.custom_args.trim().is_empty()).then(|| self.custom_args.clone()),
            custom_cwd: (!self.custom_cwd.trim().is_empty()).then(|| self.custom_cwd.clone()),
            launch_with_debugger: self.launch_with_debugger,
            viewport_w: Some(self.viewport_w),
            viewport_h: Some(self.viewport_h),
        }
    }

    pub fn save_project_workspace_state(&self, cx: Option<&App>) {
        let state = self.build_project_workspace_state(cx);
        let _ = state.save(&self.project_root);
    }

    pub fn restore_pending_project_files(&mut self, cx: &mut Context<Self>) {
        let files = std::mem::take(&mut self.pending_restore_files);
        let active = self.pending_restore_active_file.take();
        for f in files {
            let p = PathBuf::from(&f);
            if p.is_file() {
                self.open_file_in_workspace(p, None, cx);
            }
        }
        if let Some(active_str) = active {
            let p = PathBuf::from(active_str);
            if p.is_file() {
                self.open_file_in_workspace(p, None, cx);
            }
        }
    }

    pub fn set_active_run_config(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.run_configs.set_active(id) {
            let _ = self.run_configs.save(&self.project_root);
            self.save_project_workspace_state(Some(cx));
            let name = self
                .run_configs
                .active_config()
                .map(|c| c.name.clone())
                .unwrap_or_else(|| id.to_string());
            self.status_text = format!("Active run config: {name}");
            self.notify_chrome(cx);
        }
    }

    pub fn upsert_run_config(
        &mut self,
        cfg: crate::studio::run_configs::RunConfig,
        cx: &mut Context<Self>,
    ) {
        let id = cfg.id.clone();
        let name = cfg.name.clone();
        self.run_configs.upsert(cfg);
        let _ = self.run_configs.set_active(&id);
        let _ = self.run_configs.save(&self.project_root);
        self.save_project_workspace_state(Some(cx));
        self.status_text = format!("Saved run configuration: {name}");
        self.notify_chrome(cx);
    }

    pub fn delete_run_config(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.run_configs.remove(id) {
            let _ = self.run_configs.save(&self.project_root);
            self.save_project_workspace_state(Some(cx));
            self.status_text = format!("Deleted run configuration: {id}");
            self.notify_chrome(cx);
        }
    }

    pub fn run_active_configuration(&mut self, cx: &mut Context<Self>) -> Result<Vec<String>, String> {
        let Some(cfg) = self.run_configs.active_config().cloned() else {
            return Err("No run configuration available".to_string());
        };
        self.run_configuration(&cfg.id, cx)
    }

    pub fn language_for_path(&self, path: &std::path::Path) -> String {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase());
        if let Some(ref ext_str) = ext
            && let Ok(pm) = self.plugin_manager.try_lock()
        {
            for (_, lang) in pm.all_languages() {
                if lang.extensions.iter().any(|e| e.eq_ignore_ascii_case(ext_str)) {
                    return lang.syntax.clone().unwrap_or_else(|| lang.id.clone());
                }
            }
            for (_, lsp) in pm.all_lsp_servers() {
                if lsp.extensions.iter().any(|e| e.eq_ignore_ascii_case(ext_str)) {
                    return lsp.language_id.clone();
                }
            }
        }
        crate::studio::lsp::language_for_path(path).to_string()
    }

    pub fn reload_run_configs(&mut self, cx: &mut Context<Self>) {
        self.run_configs =
            crate::studio::run_configs::RunConfigStore::load_or_default(&self.project_root);
        self.status_text = format!("Loaded {} run configuration(s)", self.run_configs.configs.len());
        self.notify_chrome(cx);
    }

    pub fn run_configuration(
        &mut self,
        id_or_name: &str,
        cx: &mut Context<Self>,
    ) -> Result<Vec<String>, String> {
        let plan = self.run_configs.resolve_execution_plan(id_or_name)?;
        let mut launched = Vec::new();
        let mut terminal_tabs = Vec::new();

        for cfg in plan {
            match cfg.kind {
                crate::studio::run_configs::RunConfigKind::Shell {
                    program,
                    args,
                    cwd,
                    env,
                } => {
                    let dir = cwd
                        .filter(|s| !s.trim().is_empty())
                        .map(std::path::PathBuf::from)
                        .unwrap_or_else(|| self.project_root.clone());
                    let mut tm = self
                        .terminal_manager
                        .lock()
                        .map_err(|_| "Terminal manager lock poisoned".to_string())?;
                    let term_id = tm.spawn_command(cfg.name.clone(), &program, &args, dir, &env)?;
                    launched.push(format!("{}:{term_id}", cfg.id));
                    terminal_tabs.push((term_id, cfg.name));
                }
                crate::studio::run_configs::RunConfigKind::Debug {
                    binary,
                    args,
                    cwd,
                    stop_on_entry,
                } => {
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
                        self.start_go_debug_session(
                            target_path,
                            cwd_override,
                            args,
                            stop_on_entry,
                            cx,
                        );
                    } else {
                        self.custom_program = binary;
                        self.custom_args = args.join(" ");
                        self.custom_cwd = cwd.unwrap_or_else(|| {
                            self.project_root.to_string_lossy().into_owned()
                        });
                        self.launch_with_debugger = true;
                        self.debug_stop_on_entry = stop_on_entry;
                        self.launch(cx);
                    }
                    launched.push(format!("{}:debug", cfg.id));
                }
                crate::studio::run_configs::RunConfigKind::DebugPlugin {
                    plugin_id,
                    mode,
                    sandbox_host,
                } => {
                    self.debug_plugin(&plugin_id, &mode, sandbox_host, cx);
                    launched.push(format!("plugin:{plugin_id}"));
                }
                crate::studio::run_configs::RunConfigKind::Compound { .. } => {}
            }
        }

        for (term_id, title) in terminal_tabs {
            self.open_terminal_tab(&term_id, &title, cx);
        }
        self.status_text = format!("Executed run config '{id_or_name}' ({} target(s))", launched.len());
        self.notify_all(cx);
        Ok(launched)
    }

    /// Defer AppKit keybinding/menu sync outside synchronous entity updates so AppKit
    /// `validateMenuItem:` callbacks cannot re-entrantly borrow `App` while `StudioState` updates.
    pub fn snapshot_plugin_menus_and_panels(
        &self,
    ) -> (
        Vec<(String, tul_plugin_abi::MenuContribution)>,
        Vec<(String, String, String)>,
    ) {
        let Ok(pm) = self.plugin_manager.try_lock() else {
            return (Vec::new(), Vec::new());
        };
        let menus = pm.all_menus();
        let panels = pm
            .all_panels()
            .into_iter()
            .map(|(pid, p)| (pid, p.id.clone(), p.title.clone()))
            .collect();
        (menus, panels)
    }

    fn schedule_settings_sync(
        &self,
        apply: impl FnOnce(
                &StudioSettings,
                &[(String, tul_plugin_abi::MenuContribution)],
                &[(String, String, String)],
                &mut App,
            ) + 'static,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |weak, cx| {
            let _ = cx.update(|cx| {
                if let Some((settings, plugin_menus, plugin_panels)) = weak.upgrade().map(|entity| {
                    let s = entity.read(cx);
                    let (pm, pp) = s.snapshot_plugin_menus_and_panels();
                    (s.settings.clone(), pm, pp)
                }) {
                    apply(&settings, &plugin_menus, &plugin_panels, cx);
                }
            });
        })
        .detach();
    }

    pub(crate) fn schedule_menu_refresh(&self, cx: &mut Context<Self>) {
        self.schedule_settings_sync(
            |settings, plugin_menus, plugin_panels, cx| {
                crate::studio::menus::apply_studio_menus(
                    build_studio_menus_with_context(settings, plugin_menus, plugin_panels),
                    cx,
                );
            },
            cx,
        );
    }

    pub(crate) fn schedule_keybindings_and_menus_refresh(&self, cx: &mut Context<Self>) {
        self.schedule_settings_sync(apply_studio_keybindings_and_menus_with_context, cx);
    }

    pub fn update_settings(
        &mut self,
        mutate: impl FnOnce(&mut StudioSettings),
        cx: &mut Context<Self>,
    ) {
        mutate(&mut self.settings);
        self.debug_stop_on_entry = self.settings.debug_stop_on_entry;
        self.settings_revision += 1;
        let eff = self.resolved_effective_theme(cx);
        let tag = self
            .preview_plugin_theme
            .as_ref()
            .map(|c| format!("preview:{}", c.id))
            .or_else(|| self.active_plugin_theme.as_ref().map(|c| c.id.clone()))
            .unwrap_or_else(|| self.settings.theme.clone());
        if let Some(ws) = self.workspace_entity() {
            let ws_theme = eff.clone();
            ws.update(cx, |w, cx| w.set_custom_theme(ws_theme, cx));
        }
        crate::studio::panels::sync_kit_theme_from_tul_theme(
            &eff,
            &tag,
            self.settings.editor_font_family.as_deref(),
            Some(self.settings.clamped_font_size()),
            self.settings.highlight_active_line,
            cx,
        );
        if let Err(err) = self.settings.save_default() {
            self.last_error = Some(err);
        }
        self.schedule_menu_refresh(cx);
        self.notify_all(cx);
    }

    pub fn set_custom_keybinding(
        &mut self,
        command_id: &str,
        shortcut: String,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let normalized = validate_keystroke_sequence(&shortcut)?;
        let default_norm = crate::studio::commands::find_command(command_id)
            .and_then(|c| c.default_shortcut)
            .and_then(|d| validate_keystroke_sequence(d).ok())
            .unwrap_or_default();
        if normalized == default_norm {
            self.settings.keybindings.remove(command_id);
        } else {
            self.settings
                .keybindings
                .insert(command_id.to_string(), normalized);
        }
        self.settings_revision += 1;
        if let Err(err) = self.settings.save_default() {
            self.last_error = Some(err);
        }
        self.schedule_keybindings_and_menus_refresh(cx);
        self.notify_all(cx);
        Ok(())
    }

    pub fn reset_keybinding(&mut self, command_id: &str, cx: &mut Context<Self>) {
        self.settings.keybindings.remove(command_id);
        self.settings_revision += 1;
        if let Err(err) = self.settings.save_default() {
            self.last_error = Some(err);
        }
        self.schedule_keybindings_and_menus_refresh(cx);
        self.notify_all(cx);
    }

    pub fn reset_all_keybindings(&mut self, cx: &mut Context<Self>) {
        self.settings.keybindings.clear();
        self.settings_revision += 1;
        if let Err(err) = self.settings.save_default() {
            self.last_error = Some(err);
        }
        self.schedule_keybindings_and_menus_refresh(cx);
        self.notify_all(cx);
    }

    pub fn workspace_entity(&self) -> Option<Entity<WorkspaceModel>> {
        self.workspace.as_ref().and_then(|w| w.upgrade())
    }

    pub fn reset_all_settings(&mut self, cx: &mut Context<Self>) {
        self.active_plugin_theme = None;
        self.settings = StudioSettings::default();
        self.debug_stop_on_entry = self.settings.debug_stop_on_entry;
        self.settings_revision += 1;
        let built = self.resolved_effective_theme(cx);
        if let Some(ws) = self.workspace_entity() {
            let ws_theme = built.clone();
            ws.update(cx, |w, cx| w.set_custom_theme(ws_theme, cx));
        }
        crate::studio::panels::sync_kit_theme_from_tul_theme(
            &built,
            &self.settings.theme,
            self.settings.editor_font_family.as_deref(),
            Some(self.settings.clamped_font_size()),
            self.settings.highlight_active_line,
            cx,
        );
        if let Err(err) = self.settings.save_default() {
            self.last_error = Some(err);
        }
        self.schedule_keybindings_and_menus_refresh(cx);
        self.notify_all(cx);
    }

    pub fn apply_theme(&mut self, theme_id: ThemeId, cx: &mut Context<Self>) {
        self.active_plugin_theme = None;
        self.settings.plugin_theme_id = None;
        self.settings.set_theme_id(theme_id);
        self.settings_revision += 1;
        let built = self.resolved_effective_theme(cx);
        if let Some(ws) = self.workspace_entity() {
            let ws_theme = built.clone();
            ws.update(cx, |w, cx| w.set_custom_theme(ws_theme, cx));
        }
        crate::studio::panels::sync_kit_theme_from_tul_theme(
            &built,
            &self.settings.theme,
            self.settings.editor_font_family.as_deref(),
            Some(self.settings.clamped_font_size()),
            self.settings.highlight_active_line,
            cx,
        );
        if let Err(err) = self.settings.save_default() {
            self.last_error = Some(err);
        }
        self.schedule_menu_refresh(cx);
        self.notify_all(cx);
    }

    pub fn cycle_theme(&mut self, cx: &mut Context<Self>) {
        let cur = self.settings.theme_id();
        let idx = ThemeId::ALL.iter().position(|t| *t == cur).unwrap_or(0);
        let next = ThemeId::ALL[(idx + 1) % ThemeId::ALL.len()];
        self.apply_theme(next, cx);
    }

    pub fn open_command_palette(&mut self, cx: &mut Context<Self>) {
        self.command_palette_open = true;
        self.command_palette_seq += 1;
        self.notify_chrome(cx);
    }

    pub fn open_command_palette_with_scope(
        &mut self,
        scope: crate::studio::search::SearchScope,
        cx: &mut Context<Self>,
    ) {
        self.pending_palette_scope = Some(scope);
        self.command_palette_open = true;
        self.command_palette_seq += 1;
        self.notify_chrome(cx);
    }

    pub fn close_command_palette(&mut self, cx: &mut Context<Self>) {
        if self.command_palette_open {
            self.command_palette_open = false;
            self.notify_chrome(cx);
        }
    }

    pub fn toggle_command_palette(&mut self, cx: &mut Context<Self>) {
        if self.command_palette_open {
            self.close_command_palette(cx);
        } else {
            self.open_command_palette(cx);
        }
    }

    pub fn dispatch_editor_command(&mut self, cmd: EditorCommand, cx: &mut Context<Self>) {
        if cmd == EditorCommand::ToggleSoftWrap {
            self.update_settings(|s| s.soft_wrap = !s.soft_wrap, cx);
            return;
        }
        self.editor_command_seq += 1;
        self.pending_editor_command = Some(cmd);
        self.notify_editor(cx);
    }

    pub fn reset_workspace_layout(&mut self, cx: &mut Context<Self>) {
        if let Some(ws) = self.workspace_entity() {
            let layout = crate::studio::studio_default_layout();
            let plugin_panels = self.snapshot_plugin_panel_descriptors();
            let _ = ws.update(cx, |w, cx| {
                let _ = w.load_layout(layout, cx);
                crate::studio::window_manager::attach_plugin_panels_snapshot(w, plugin_panels, cx);
            });
            self.status_text = "Workspace layout reset to default".to_string();
        }
        self.notify_all(cx);
    }

    pub(crate) fn snapshot_plugin_panel_descriptors(&self) -> Vec<(String, String, String)> {
        self.plugin_manager
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .all_panels()
            .into_iter()
            .map(|(pid, p)| (pid.to_string(), p.id.clone(), p.title.clone()))
            .collect()
    }

    pub fn close_active_tab(&mut self, cx: &mut Context<Self>) {
        if let Some(ws) = self.workspace_entity() {
            let closed = ws.update(cx, |w, cx| {
                let target_stack = w.engine.active_stack().cloned().filter(|sid| {
                    w.engine
                        .get_stack_by_id(sid)
                        .is_some_and(|n| !n.children.is_empty())
                });
                let entry = target_stack
                    .as_ref()
                    .and_then(|sid| w.engine.get_stack_by_id(sid))
                    .and_then(|stack| {
                        let sdata = stack.as_stack()?;
                        let cid = stack.children.get(sdata.active_child_index)?;
                        let comp = w.engine.get_component_by_id(cid)?.as_component()?;
                        comp.is_closeable.then(|| ClosedTabEntry {
                            component_name: comp.component_name.clone(),
                            title: comp.title.clone(),
                            state: comp.component_state.clone(),
                        })
                    });
                w.close_active_tab(cx);
                entry
            });
            if let Some(entry) = closed {
                self.record_closed_tab(entry);
            }
        }
        self.notify_all(cx);
    }

    pub fn record_closed_tab(&mut self, entry: ClosedTabEntry) {
        self.closed_tab_history.push(entry);
        if self.closed_tab_history.len() > 25 {
            self.closed_tab_history.remove(0);
        }
    }

    pub fn reopen_closed_tab(&mut self, cx: &mut Context<Self>) {
        let Some(entry) = self.closed_tab_history.pop() else {
            self.status_text = "No recently closed tabs to reopen".to_string();
            self.notify_chrome(cx);
            return;
        };
        if entry.component_name == "file_editor"
            && let Some(path_str) = entry.state.get("path").and_then(|v| v.as_str())
        {
            self.open_file_in_workspace(PathBuf::from(path_str), None, cx);
            return;
        }
        if let Some(ws) = self.workspace_entity() {
            ws.update(cx, |w, cx| {
                let target_stack = w.engine.active_stack().cloned();
                let mut cfg = tul_core::ItemConfig::component(entry.component_name, entry.title);
                if !entry.state.is_null() {
                    cfg = cfg.with_state(entry.state);
                }
                w.add_component(target_stack.as_ref(), cfg, cx);
            });
        }
        self.notify_all(cx);
    }

    pub fn close_all_tabs_in_active_stack(&mut self, cx: &mut Context<Self>) {
        if let Some(ws) = self.workspace_entity() {
            let entries = ws.update(cx, |w, cx| {
                let Some(sid) = w.engine.active_stack().cloned() else {
                    return Vec::new();
                };
                let captured: Vec<ClosedTabEntry> = w
                    .engine
                    .get_stack_by_id(&sid)
                    .map(|stack| {
                        stack
                            .children
                            .iter()
                            .filter_map(|cid| {
                                let comp = w.engine.get_component_by_id(cid)?.as_component()?;
                                comp.is_closeable.then(|| ClosedTabEntry {
                                    component_name: comp.component_name.clone(),
                                    title: comp.title.clone(),
                                    state: comp.component_state.clone(),
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                w.close_all_tabs(&sid, cx);
                captured
            });
            for entry in entries {
                self.record_closed_tab(entry);
            }
        }
        self.notify_all(cx);
    }

    pub fn open_settings_category(&mut self, category: &str, cx: &mut Context<Self>) {
        self.settings_requested_category = Some(category.to_string());
        self.settings_category_seq += 1;
        self.open_settings(cx);
        self.notify_project(cx);
        self.notify_chrome(cx);
    }

    pub fn request_save_all_files(&mut self, cx: &mut Context<Self>) {
        self.save_all_request_seq += 1;
        self.notify_editor(cx);
    }

    pub fn request_revert_active_file(&mut self, cx: &mut Context<Self>) {
        self.revert_request_seq += 1;
        self.notify_editor(cx);
    }

    pub fn create_new_file_dialog(studio: Entity<Self>, cx: &mut App) {
        let dir = studio.read(cx).project_root.clone();
        let rx = cx.prompt_for_new_path(&dir, Some("untitled.rs"));
        cx.spawn(async move |cx| {
            let Ok(Ok(Some(path))) = rx.await else {
                return;
            };
            let created = cx
                .background_executor()
                .spawn({
                    let path = path.clone();
                    async move {
                        if !path.exists() {
                            if let Some(parent) = path.parent() {
                                let _ = std::fs::create_dir_all(parent);
                            }
                            std::fs::write(&path, "").map(|_| path)
                        } else {
                            Ok(path)
                        }
                    }
                })
                .await;
            if let Ok(path) = created {
                cx.update(|cx| {
                    studio.update(cx, |s, cx| {
                        s.project_tree_revision += 1;
                        s.open_file_in_workspace(path, None, cx);
                    });
                });
            }
        })
        .detach();
    }

    pub fn open_context_menu(
        &mut self,
        anchor: gpui_kit::Point<gpui_kit::Pixels>,
        items: Vec<tul_ui::ContextMenuItem>,
        cx: &mut Context<Self>,
    ) {
        if items.is_empty() {
            return;
        }
        if let Some(ws) = self.workspace_entity() {
            let _ = ws.update(cx, |w, cx| w.close_context_menu(cx));
        }
        self.active_context_menu = Some(tul_ui::ContextMenuState::new(anchor, items));
        self.notify_chrome(cx);
    }

    pub fn close_context_menu(&mut self, cx: &mut Context<Self>) {
        if self.active_context_menu.take().is_some() {
            self.notify_chrome(cx);
        }
    }

    pub fn reveal_target_path(&self) -> PathBuf {
        self.active_file_path
            .clone()
            .unwrap_or_else(|| self.project_root.clone())
    }

    pub fn toggle_dock_by_tab_position(&mut self, pos: tul_core::TabPosition, cx: &mut Context<Self>) {
        if let Some(ws) = self.workspace_entity() {
            ws.update(cx, |w, cx| {
                let target = w.engine.get_all_stacks().into_iter().find(|sid| {
                    w.engine
                        .node(sid)
                        .and_then(|n| n.as_stack())
                        .is_some_and(|st| st.tab_position == pos)
                });
                if let Some(sid) = target {
                    w.toggle_minimize(&sid, cx);
                }
            });
        }
        self.notify_chrome(cx);
    }

    pub fn toggle_maximize_active_stack(&mut self, cx: &mut Context<Self>) {
        if let Some(ws) = self.workspace_entity() {
            ws.update(cx, |w, cx| {
                if let Some(sid) = w.engine.active_stack().cloned() {
                    w.toggle_maximize(&sid, cx);
                }
            });
        }
        self.notify_chrome(cx);
    }

    pub fn adjust_editor_font_size(&mut self, delta: f32, cx: &mut Context<Self>) {
        self.update_settings(
            |s| {
                s.editor_font_size = (s.editor_font_size + delta).clamp(10.0, 24.0);
            },
            cx,
        );
    }

    pub fn reset_editor_font_size(&mut self, cx: &mut Context<Self>) {
        self.update_settings(|s| s.editor_font_size = 13.0, cx);
    }

    pub fn active_panel_label(&self, cx: &App) -> Option<String> {
        let ws_entity = self.workspace_entity()?;
        let ws = ws_entity.read(cx);
        let sid = ws.engine.active_stack()?;
        let stack = ws.engine.get_stack_by_id(sid)?;
        let sdata = stack.as_stack()?;
        let cid = stack.children.get(sdata.active_child_index)?;
        let comp = ws.engine.get_component_by_id(cid)?.as_component()?;
        Some(format!("{} ({})", comp.title, comp.component_name))
    }

    pub fn active_theme_label(&self) -> String {
        if let Some(ref pt) = self.active_plugin_theme {
            format!("{} ({})", pt.name, pt.id)
        } else {
            format!(
                "{} ({})",
                self.settings.theme_id().display_name(),
                self.settings.theme
            )
        }
    }

    pub fn snapshot_active_context(
        &self,
        cx: &App,
        mcp_servers: Vec<tul_plugin_abi::McpServerSpec>,
    ) -> tul_plugin_abi::ActiveContext {
        let active_file_str = self
            .active_file_path
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned());
        let (cursor_line, cursor_col, raw_snippet) = self
            .active_editor_context
            .try_lock()
            .ok()
            .filter(|snap| snap.file_path == self.active_file_path)
            .map(|snap| (snap.cursor_line, snap.cursor_col, snap.selection_snippet.clone()))
            .unwrap_or((None, None, None));
        let selection_snippet = if active_file_str
            .as_deref()
            .is_some_and(tul_plugin_abi::is_secret_path)
        {
            None
        } else {
            raw_snippet
        };
        tul_plugin_abi::ActiveContext {
            workspace_root: self.project_root.to_string_lossy().into_owned(),
            active_file: active_file_str,
            mcp_servers,
            cursor_line,
            cursor_col,
            selection_snippet,
            active_panel: self.active_panel_label(cx),
            active_theme: Some(self.active_theme_label()),
            latest_layout_snapshot: self.latest_feedback_layout_snapshot.clone(),
            latest_screenshot: self.latest_feedback_screenshot.clone(),
        }
    }

    pub fn capture_feedback_snapshot(
        &mut self,
        include_screenshot: bool,
        pre_ctx: Option<tul_plugin_abi::ActiveContext>,
        cx: &mut Context<Self>,
    ) {
        let ctx = pre_ctx.unwrap_or_else(|| self.snapshot_active_context(cx, Vec::new()));
        let layout_config = self
            .workspace_entity()
            .map(|ws| ws.read(cx).engine.to_config());
        let ui_snapshot = crate::agent::capture_current_frame_snapshot(cx).ok();
        let project_root = self.project_root.clone();
        let ts_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        let sanitized_ctx = serde_json::json!({
            "workspace_root": ctx.workspace_root,
            "active_file": ctx.active_file,
            "cursor_line": ctx.cursor_line,
            "cursor_col": ctx.cursor_col,
            "active_panel": ctx.active_panel,
            "active_theme": ctx.active_theme,
        });
        let payload = serde_json::json!({
            "schema_version": 1,
            "captured_at_ms": ts_ms as u64,
            "context": sanitized_ctx,
            "workspace_layout": layout_config,
            "ui_snapshot": ui_snapshot,
        });

        cx.spawn(async move |weak, cx| {
            let png_bytes = if include_screenshot {
                crate::agent::capture_active_window_png(cx)
                    .await
                    .ok()
                    .map(|(_, _, bytes)| bytes)
            } else {
                None
            };
            let res = cx
                .background_executor()
                .spawn(async move {
                    write_feedback_snapshot_files(
                        &project_root,
                        ts_ms,
                        &payload,
                        png_bytes.as_deref(),
                    )
                })
                .await;
            let _ = weak.update(cx, |s, cx| {
                match res {
                    Ok((rel_layout, rel_shot)) => {
                        s.latest_feedback_layout_snapshot = Some(rel_layout.clone());
                        if let Some(ref shot) = rel_shot {
                            s.latest_feedback_screenshot = Some(shot.clone());
                        }
                        s.plugin_ui_revision += 1;
                        let msg = if rel_shot.is_some() {
                            format!("Saved layout snapshot + screenshot ({rel_layout})")
                        } else {
                            format!("Saved layout snapshot ({rel_layout})")
                        };
                        s.status_text = msg.clone();
                        if let Some(ws) = s.workspace_entity() {
                            ws.update(cx, |w, cx| w.show_toast(msg, tul_core::ToastKind::Success, cx));
                        }
                    }
                    Err(err) => {
                        s.status_text = format!("Snapshot capture failed: {err}");
                        if let Some(ws) = s.workspace_entity() {
                            ws.update(cx, |w, cx| {
                                w.show_toast(s.status_text.clone(), tul_core::ToastKind::Error, cx)
                            });
                        }
                    }
                }
                s.notify_chrome(cx);
            });
        })
        .detach();
    }

    pub fn handle_plugin_agent_handoff(
        &mut self,
        req: tul_plugin_abi::AgentHandoffRequest,
        cx: &mut Context<Self>,
    ) {
        let prompt = req.prompt.trim().to_string();
        if prompt.is_empty() {
            return;
        }
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(prompt.clone()));
        let acp_enabled = self
            .plugin_manager
            .try_lock()
            .ok()
            .is_some_and(|pm| pm.is_plugin_enabled("acp-chat-go"));
        if acp_enabled && req.open_agent_panel {
            self.open_or_activate_panel("plugin:acp-chat-go:acp-chat", "AI Chat (ACP)", cx);
            let pm = self.plugin_manager.clone();
            let active_ctx = self.snapshot_active_context(cx, Vec::new());
            cx.spawn(async move |weak, cx| {
                let sent = cx
                    .background_executor()
                    .spawn(async move {
                        let inst_arc = {
                            let guard = pm.lock().ok()?;
                            guard.plugin_handle("acp-chat-go")
                        }?;
                        let mut inst = inst_arc.lock().unwrap_or_else(|e| e.into_inner());
                        inst.set_active_context(active_ctx);
                        inst.dispatch_event(&tul_plugin_abi::UiEvent::InputSubmit {
                            id: "chat-input".to_string(),
                            value: prompt,
                        })
                        .ok()
                    })
                    .await;
                let _ = weak.update(cx, |s, cx| {
                    s.plugin_ui_revision += 1;
                    let msg = if sent == Some(true) {
                        "Handed off to Active Agent (ACP Chat) & copied to clipboard"
                    } else {
                        "Steering handoff saved & prompt copied to clipboard"
                    };
                    s.status_text = msg.to_string();
                    if let Some(ws) = s.workspace_entity() {
                        ws.update(cx, |w, cx| {
                            w.show_toast(msg.to_string(), tul_core::ToastKind::Success, cx)
                        });
                    }
                    s.notify_chrome(cx);
                });
            })
            .detach();
        } else {
            let msg = "Steering handoff saved & prompt copied to clipboard";
            self.status_text = msg.to_string();
            if let Some(ws) = self.workspace_entity() {
                ws.update(cx, |w, cx| {
                    w.show_toast(msg.to_string(), tul_core::ToastKind::Success, cx)
                });
            }
            self.notify_chrome(cx);
        }
    }

    pub fn dispatch_plugin_command(
        &mut self,
        plugin_id: String,
        command: String,
        cx: &mut Context<Self>,
    ) {
        let pm = self.plugin_manager.clone();
        let active_ctx = self.snapshot_active_context(cx, Vec::new());
        if plugin_id == "feedback-steer-rs"
            && (command == "feedback.capture" || command == "feedback.capture_screenshot")
        {
            self.capture_feedback_snapshot(
                command == "feedback.capture_screenshot",
                Some(active_ctx.clone()),
                cx,
            );
        }
        let panel_to_open: Option<(String, String)> = if command.ends_with(".open")
            || command.ends_with(".open_chat")
            || command.starts_with("feedback.capture")
        {
            self.plugin_manager.try_lock().ok().and_then(|mgr| {
                mgr.all_panels()
                    .into_iter()
                    .find(|(pid, _)| pid == &plugin_id)
                    .map(|(pid, p)| (format!("plugin:{pid}:{}", p.id), p.title.clone()))
            })
        } else {
            None
        };
        if let Some((comp_key, title)) = panel_to_open {
            self.open_or_activate_panel(&comp_key, &title, cx);
        }
        cx.spawn(async move |weak, cx| {
            let inst_arc = cx
                .background_executor()
                .spawn(async move {
                    let guard = pm.lock().ok()?;
                    guard.plugin_handle(&plugin_id)
                })
                .await;
            let Some(inst_arc) = inst_arc else {
                return;
            };
            let (clipboard, toasts, open_files, snapshot_req, agent_handoff) = cx
                .background_executor()
                .spawn({
                    let inst_arc = inst_arc.clone();
                    let active_ctx = active_ctx.clone();
                    async move {
                        let mut inst = inst_arc.lock().unwrap_or_else(|e| e.into_inner());
                        inst.set_active_context(active_ctx);
                        let _ = inst.dispatch_command(&command);
                        (
                            inst.take_clipboard(),
                            inst.drain_toasts(),
                            inst.drain_open_files(),
                            inst.take_snapshot_request(),
                            inst.take_agent_handoff(),
                        )
                    }
                })
                .await;
            let _ = weak.update(cx, |s, cx| {
                if let Some(text) = clipboard {
                    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text));
                }
                if let Some((kind, msg)) = toasts.into_iter().last() {
                    s.status_text = msg.clone();
                    let toast_kind = match kind.trim().to_ascii_lowercase().as_str() {
                        "error" => tul_core::ToastKind::Error,
                        "warning" | "warn" => tul_core::ToastKind::Warning,
                        "success" => tul_core::ToastKind::Success,
                        _ => tul_core::ToastKind::Info,
                    };
                    if let Some(ws) = s.workspace_entity() {
                        ws.update(cx, |w, cx| w.show_toast(msg, toast_kind, cx));
                    }
                }
                for req in open_files {
                    let target_path = if let Some(content) = req.content {
                        let dir = std::env::temp_dir().join("tul-studio-diff");
                        let _ = std::fs::create_dir_all(&dir);
                        let safe_name = req.path.replace(['/', '\\', ':'], "_");
                        let p = dir.join(safe_name);
                        let _ = std::fs::write(&p, content);
                        p
                    } else {
                        let p = std::path::PathBuf::from(&req.path);
                        if p.is_absolute() {
                            p
                        } else {
                            s.project_root.join(p)
                        }
                    };
                    s.open_file_in_workspace(target_path, req.line.map(|l| (l, 1)), cx);
                }
                if let Some(include_shot) = snapshot_req {
                    s.capture_feedback_snapshot(include_shot, Some(active_ctx.clone()), cx);
                }
                if let Some(handoff) = agent_handoff {
                    s.handle_plugin_agent_handoff(handoff, cx);
                }
                if let Ok(pm_g) = s.plugin_manager.try_lock() {
                    s.plugin_editor_decorations = pm_g.all_editor_decorations();
                }
                s.plugin_ui_revision += 1;
                s.notify_editor(cx);
                s.notify_chrome(cx);
            });
            for _ in 0..35 {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                let dirty = cx
                    .background_executor()
                    .spawn({
                        let inst_arc = inst_arc.clone();
                        let active_ctx = active_ctx.clone();
                        async move {
                            let mut inst = inst_arc.lock().unwrap_or_else(|e| e.into_inner());
                            inst.set_active_context(active_ctx);
                            matches!(inst.poll_tick(), Ok(true))
                        }
                    })
                    .await;
                if dirty {
                    let _ = weak.update(cx, |s, cx| {
                        if let Ok(pm_g) = s.plugin_manager.try_lock() {
                            s.plugin_editor_decorations = pm_g.all_editor_decorations();
                        }
                        s.plugin_ui_revision += 1;
                        s.notify_editor(cx);
                        s.notify_chrome(cx);
                    });
                }
            }
        })
        .detach();
    }

    pub fn shutdown_background_services(&mut self) {
        if let Some(flag) = self.perf_stop_flag.take() {
            flag.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        if let Some(flag) = self.pending_sandbox_cancel.take() {
            flag.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        self.lsp_manager.shutdown_all();
        if let Ok(mut tm) = self.terminal_manager.lock() {
            tm.shutdown_all();
        }
        if let Some(session) = self.debug_session.take() {
            session.disconnect();
        }
        if let Some(session) = self.session.take() {
            session.shutdown();
        }
    }

    pub fn is_connected(&self) -> bool {
        self.session.as_ref().is_some_and(|s| s.is_connected())
    }

    pub fn open_target_app_dialog(studio: Entity<Self>, cx: &mut App) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Select Target Application Binary".into()),
        });

        cx.spawn(async move |cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let path_str = path.to_string_lossy().into_owned();
            cx.update(|cx| {
                studio.update(cx, |s, cx| s.set_target_binary_path(path_str, cx));
            });
        })
        .detach();
    }

    pub fn set_target_binary_path(&mut self, path: String, cx: &mut Context<Self>) {
        self.selected_preset = TargetPreset::Custom;
        self.custom_program = path;
        self.program_revision += 1;
        self.last_error = None;
        let name = PathBuf::from(&self.custom_program)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.custom_program.clone());
        self.status_text = format!("Target selected: {name}");
        self.save_project_workspace_state(Some(cx));
        self.notify_all(cx);
    }

    pub fn reset_target_to_self(&mut self, cx: &mut Context<Self>) {
        self.set_target_binary_path(default_self_binary_path(), cx);
    }

    pub fn launch(&mut self, cx: &mut Context<Self>) {
        if self.launch_with_debugger {
            self.launch_with_debugger(cx);
            return;
        }
        if self.is_busy || self.is_running_script {
            return;
        }
        self.last_launched_with_debugger = false;
        if let Some(flag) = self.pending_sandbox_cancel.take() {
            flag.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        self.stop_live_profiling(cx);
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
                self.notify_all(cx);
                return;
            }
        };

        let old_session = self.session.take();
        self.repl = None;
        self.repl_busy = false;
        self.is_busy = true;
        self.last_error = None;
        self.agent_mode = AgentMode::Idle;
        self.windows.clear();
        self.snapshot = None;
        self.selected_element = None;
        self.selected_locator = None;
        self.hovered_element = None;
        self.status_text = format!("Launching {}...", self.selected_preset.label());
        self.notify_all(cx);

        let include_shot = self.live_preview_enabled;
        let preset_label = self.selected_preset.label();
        cx.spawn(async move |weak, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    if let Some(old) = old_session {
                        old.shutdown();
                    }
                    let session = Arc::new(SandboxSession::launch(cfg)?);
                    let frame_res = capture_frame(&session, 0, include_shot);
                    if let Err(ref err) = frame_res {
                        session.push_studio_log(format!("Initial capture failed: {err}"));
                    }
                    Ok::<_, String>((session, frame_res))
                })
                .await;

            let _ = weak.update(cx, |this, cx| {
                this.is_busy = false;
                match outcome {
                    Ok((session, frame_res)) => {
                        this.status_text = format!(
                            "Connected: {} (pid {})",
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
                        this.last_error = Some(err.clone());
                        this.status_text = format!("Failed to launch {preset_label}: {err}");
                    }
                }
                this.notify_all(cx);
            });
        })
        .detach();
    }

    pub fn stop(&mut self, cx: &mut Context<Self>) {
        self.stop_live_profiling(cx);
        if let Some(flag) = self.pending_sandbox_cancel.take() {
            flag.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        if self.debug_session.is_some() || self.debug_status.is_active() {
            self.debug_stop(cx);
        }
        let Some(old_session) = self.session.take() else {
            self.status_text = "Stopped".to_string();
            self.notify_all(cx);
            return;
        };
        self.repl = None;
        self.repl_busy = false;
        self.is_busy = true;
        self.agent_mode = AgentMode::Idle;
        self.status_text = "Stopping sandbox...".to_string();
        self.notify_all(cx);

        cx.spawn(async move |weak, cx| {
            cx.background_executor()
                .spawn(async move {
                    old_session.shutdown();
                })
                .await;
            let _ = weak.update(cx, |this, cx| {
                this.is_busy = false;
                this.latest_screenshot = None;
                this.latest_screenshot_size = None;
                this.trace_screenshots.clear();
                this.windows.clear();
                this.snapshot = None;
                this.selected_element = None;
                this.selected_locator = None;
                this.selected_history.clear();
                this.hovered_element = None;
                this.paint_flashing = false;
                this.event_monitor = false;
                this.focus_info = None;
                this.registered_states.clear();
                this.selected_state_name = None;
                this.selected_state_json = None;
                this.last_inspector_hover_key = None;
                this.hovered_preview_overlay = None;
                this.selected_preview_overlay = None;
                this.status_text = "Stopped".to_string();
                this.notify_all(cx);
            });
        })
        .detach();
    }

    pub fn restart(&mut self, cx: &mut Context<Self>) {
        if self.last_launched_with_debugger || self.launch_with_debugger {
            self.launch_with_debugger(cx);
        } else {
            self.launch(cx);
        }
    }

    pub fn set_live_preview_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.live_preview_enabled == enabled {
            return;
        }
        self.live_preview_enabled = enabled;
        if enabled {
            self.refresh_snapshot_and_screenshot(cx);
        } else {
            self.latest_screenshot_size = None;
            if let Some(prev) = self.latest_screenshot.take() {
                cx.drop_image(prev, None);
            }
        }
        self.notify_all(cx);
    }

    pub fn refresh_snapshot_and_screenshot(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.session.clone() else {
            return;
        };
        if !session.is_connected() {
            return;
        }
        let win_idx = self.active_window_index;
        let include_shot = self.live_preview_enabled;
        cx.spawn(async move |weak, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { capture_frame(&session, win_idx, include_shot) })
                .await;
            let _ = weak.update(cx, |this, cx| {
                match res {
                    Ok(frame) => {
                        this.last_error = None;
                        this.apply_captured_frame(frame, cx);
                    }
                    Err(err) => {
                        this.last_error = Some(err);
                    }
                }
                this.notify_all(cx);
            });
        })
        .detach();
    }

    pub fn take_screenshot(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.session.clone() else {
            return;
        };
        if !session.is_connected() {
            return;
        }
        let win_idx = self.active_window_index;
        cx.spawn(async move |weak, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let (w, h, b64) = session.page_at(win_idx).screenshot_base64()?;
                    let png = decode_png_base64(&b64)?;
                    let render_img = decode_png_to_render_image(&png)?;
                    Ok::<_, String>((w, h, render_img))
                })
                .await;
            let _ = weak.update(cx, |this, cx| {
                match res {
                    Ok((w, h, render_img)) => {
                        this.selected_trace_step = None;
                        this.latest_screenshot_size = Some((w, h));
                        if let Some(prev) = this.latest_screenshot.replace(render_img) {
                            cx.drop_image(prev, None);
                        }
                        this.last_error = None;
                    }
                    Err(err) => {
                        this.last_error = Some(err);
                    }
                }
                this.notify_all(cx);
            });
        })
        .detach();
    }

    pub fn resize_viewport(&mut self, width: f32, height: f32, cx: &mut Context<Self>) {
        self.viewport_w = width;
        self.viewport_h = height;
        let Some(session) = self.session.clone() else {
            self.notify_all(cx);
            return;
        };
        if !session.is_connected() {
            self.notify_all(cx);
            return;
        }
        let win_idx = self.active_window_index;
        let include_shot = self.live_preview_enabled;
        self.is_busy = true;
        self.status_text = format!("Resizing sandbox to {width:.0}×{height:.0}...");
        self.notify_all(cx);

        cx.spawn(async move |weak, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let info = session.page_at(win_idx).resize(width, height)?;
                    let frame = capture_frame(&session, win_idx, include_shot)?;
                    Ok::<_, String>((info, frame))
                })
                .await;

            let _ = weak.update(cx, |this, cx| {
                this.is_busy = false;
                match res {
                    Ok((info, frame)) => {
                        this.viewport_w = info.width;
                        this.viewport_h = info.height;
                        this.apply_captured_frame(frame, cx);
                        if let Some(ref sess) = this.session {
                            this.status_text = format!(
                                "Connected: {} (pid {}) • {:.0}×{:.0}",
                                sess.app_name(),
                                sess.app_pid(),
                                info.width,
                                info.height
                            );
                        }
                        this.last_error = None;
                    }
                    Err(err) => {
                        this.last_error = Some(err.clone());
                        this.status_text = format!("Resize failed: {err}");
                    }
                }
                this.notify_all(cx);
            });
        })
        .detach();
    }

    pub fn set_agent_mode(&mut self, mode: AgentMode, cx: &mut Context<Self>) {
        self.agent_mode = mode;
        if mode != AgentMode::PickLocator {
            self.hovered_element = None;
        }
        let Some(session) = self.session.clone() else {
            self.notify_all(cx);
            return;
        };
        if !session.is_connected() {
            self.notify_all(cx);
            return;
        }
        self.notify_all(cx);
        cx.spawn(async move |weak, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { session.page().set_mode(mode) })
                .await;
            let _ = weak.update(cx, |this, cx| {
                if let Err(err) = res {
                    this.last_error = Some(err);
                    this.agent_mode = AgentMode::Idle;
                }
                this.notify_all(cx);
            });
        })
        .detach();
    }


    pub fn select_trace_step(&mut self, idx: Option<usize>, cx: &mut Context<Self>) {
        self.selected_trace_step = idx;
        if let Some(i) = idx
            && !self.trace_screenshots.contains_key(&i)
            && let Some(ref trace) = self.run_trace
            && let Some(step) = trace.steps.get(i)
            && let Some(ref b64) = step.screenshot_png_base64
            && let Ok(bytes) = decode_png_base64(b64)
            && let Ok(render_img) = decode_png_to_render_image(&bytes)
        {
            self.trace_screenshots.insert(i, render_img);
        }
        self.notify_all(cx);
    }

    pub fn active_preview_image(&self) -> Option<(Arc<RenderImage>, Option<String>)> {
        if let Some(idx) = self.selected_trace_step
            && let Some(img_arc) = self.trace_screenshots.get(&idx)
        {
            let label = self
                .run_trace
                .as_ref()
                .and_then(|t| t.steps.get(idx))
                .map(|s| format!("Step {}: {}", idx + 1, s.summary));
            return Some((img_arc.clone(), label));
        }
        self.latest_screenshot
            .as_ref()
            .map(|img_arc| (img_arc.clone(), None))
    }

    pub(super) fn apply_captured_frame(&mut self, frame: CapturedFrame, cx: &mut Context<Self>) {
        self.windows = frame.windows;
        self.selected_trace_step = None;
        if let (Some(sz), Some(img)) = (frame.screenshot_size, frame.screenshot_image) {
            self.latest_screenshot_size = Some(sz);
            if let Some(prev) = self.latest_screenshot.replace(img) {
                cx.drop_image(prev, None);
            }
        }
        self.snapshot = Some(frame.snapshot);
    }

    fn poll_session_events(&mut self, cx: &mut Context<Self>) {
        self.poll_lsp_notifications(cx);
        self.poll_debug_events(cx);

        let Some(session) = self.session.clone() else {
            return;
        };

        let mut changed = false;
        let mut need_refresh = false;

        for event in session.drain_events() {
            changed = true;
            match event {
                AgentEvent::ElementHovered { element, .. } => {
                    self.hovered_element = element;
                }
                AgentEvent::ElementPicked {
                    window_index,
                    element,
                    suggested_locator,
                } => {
                    self.active_window_index = window_index;
                    let code = suggested_locator.to_rust_code();
                    self.record_selection(element, suggested_locator, cx);
                    self.hovered_element = None;
                    self.agent_mode = AgentMode::Idle;
                    session.push_studio_log(format!("Picked locator: {code}"));
                    need_refresh = true;
                }
                AgentEvent::RecordedStep { step } => {
                    let summary = step.summary();
                    append_recorded_step(&mut self.script.steps, step);
                    self.script_revision += 1;
                    session.push_studio_log(format!("Recorded: {summary}"));
                }
                AgentEvent::WindowChanged { .. } => {
                    need_refresh = true;
                }
                AgentEvent::ObservedEvent { kind, detail, .. } => {
                    session.push_studio_log(format!("[event:{kind}] {detail}"));
                }
            }
        }

        let next_logs = session.logs();
        let next_tail_ms = next_logs.last().map(|e| e.timestamp_ms);
        if next_logs.len() != self.last_polled_log_count
            || next_tail_ms != self.last_polled_log_tail_ms
        {
            self.last_polled_log_count = next_logs.len();
            self.last_polled_log_tail_ms = next_tail_ms;
            self.logs = next_logs;
            changed = true;
        }

        if !session.is_connected() && self.status_text.starts_with("Connected") {
            self.status_text = "Target disconnected".to_string();
            self.agent_mode = AgentMode::Idle;
            changed = true;
        }

        if changed {
            self.notify_all(cx);
        }
        if need_refresh && session.is_connected() {
            self.refresh_snapshot_and_screenshot(cx);
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct ActiveEditorContextSnapshot {
    pub file_path: Option<PathBuf>,
    pub cursor_line: Option<u32>,
    pub cursor_col: Option<u32>,
    pub selection_snippet: Option<String>,
}

pub(crate) fn write_feedback_snapshot_files(
    project_root: &std::path::Path,
    ts_ms: u128,
    payload: &serde_json::Value,
    png_bytes: Option<&[u8]>,
) -> Result<(String, Option<String>), String> {
    let dir = project_root.join(".tul-plan").join("snapshots");
    std::fs::create_dir_all(&dir).map_err(|e| format!("create snapshots dir: {e}"))?;

    let layout_name = format!("layout-{ts_ms}.json");
    let layout_path = dir.join(&layout_name);
    let layout_tmp = dir.join(format!("{layout_name}.tmp"));
    let json = serde_json::to_vec_pretty(payload).map_err(|e| format!("encode snapshot: {e}"))?;
    std::fs::write(&layout_tmp, json).map_err(|e| format!("write layout snapshot: {e}"))?;
    std::fs::rename(&layout_tmp, &layout_path)
        .map_err(|e| format!("commit layout snapshot: {e}"))?;
    let rel_layout = format!(".tul-plan/snapshots/{layout_name}");

    let rel_shot = if let Some(png) = png_bytes {
        let shot_name = format!("screenshot-{ts_ms}.png");
        let shot_path = dir.join(&shot_name);
        let shot_tmp = dir.join(format!("{shot_name}.tmp"));
        std::fs::write(&shot_tmp, png).map_err(|e| format!("write screenshot: {e}"))?;
        std::fs::rename(&shot_tmp, &shot_path).map_err(|e| format!("commit screenshot: {e}"))?;
        Some(format!(".tul-plan/snapshots/{shot_name}"))
    } else {
        None
    };

    Ok((rel_layout, rel_shot))
}

#[cfg(test)]
mod feedback_snapshot_tests {
    use super::*;

    #[test]
    fn write_feedback_snapshot_files_writes_json_and_optional_png() {
        let tmp = std::env::temp_dir().join(format!(
            "tul-feedback-snap-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        let payload = serde_json::json!({
            "schema_version": 1,
            "context": { "active_theme": "Orbit (orbit)" }
        });
        let (rel_layout, rel_shot) =
            write_feedback_snapshot_files(&tmp, 123456, &payload, Some(b"PNGDATA"))
                .expect("write snapshot files");
        assert_eq!(rel_layout, ".tul-plan/snapshots/layout-123456.json");
        assert_eq!(
            rel_shot.as_deref(),
            Some(".tul-plan/snapshots/screenshot-123456.png")
        );
        let raw_json = std::fs::read_to_string(tmp.join(&rel_layout)).unwrap();
        let back: serde_json::Value = serde_json::from_str(&raw_json).unwrap();
        assert_eq!(back["schema_version"], 1);
        assert_eq!(back["context"]["active_theme"], "Orbit (orbit)");
        assert_eq!(
            std::fs::read(tmp.join(rel_shot.unwrap())).unwrap(),
            b"PNGDATA"
        );
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
