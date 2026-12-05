mod devtools_ops;
mod perf_ops;
mod runner_ops;

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::{App, Context, Entity, PathPromptOptions, RenderImage};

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
use crate::trace::RunTrace;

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
            Self::TulDemo => "TulRUST Demo",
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

pub struct StudioState {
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
}

impl StudioState {
    pub fn new(cx: &mut Context<Self>) -> Self {
        cx.spawn(async move |weak, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(60))
                    .await;
                let res = weak.update(cx, |this, cx| {
                    this.poll_session_events(cx);
                });
                if res.is_err() {
                    break;
                }
            }
        })
        .detach();

        Self {
            session: None,
            selected_preset: TargetPreset::Custom,
            custom_program: default_self_binary_path(),
            program_revision: 1,
            custom_args: String::new(),
            custom_cwd: String::new(),
            viewport_w: 1100.0,
            viewport_h: 760.0,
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
        cx.notify();
    }

    pub fn reset_target_to_self(&mut self, cx: &mut Context<Self>) {
        self.set_target_binary_path(default_self_binary_path(), cx);
    }

    pub fn launch(&mut self, cx: &mut Context<Self>) {
        if self.is_busy || self.is_running_script {
            return;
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
                cx.notify();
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
        cx.notify();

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
                cx.notify();
            });
        })
        .detach();
    }

    pub fn stop(&mut self, cx: &mut Context<Self>) {
        self.stop_live_profiling(cx);
        let Some(old_session) = self.session.take() else {
            return;
        };
        self.repl = None;
        self.repl_busy = false;
        self.is_busy = true;
        self.agent_mode = AgentMode::Idle;
        self.status_text = "Stopping sandbox...".to_string();
        cx.notify();

        cx.spawn(async move |weak, cx| {
            cx.background_executor()
                .spawn(async move {
                    old_session.shutdown();
                })
                .await;
            let _ = weak.update(cx, |this, cx| {
                this.is_busy = false;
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
                cx.notify();
            });
        })
        .detach();
    }

    pub fn restart(&mut self, cx: &mut Context<Self>) {
        self.launch(cx);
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
        cx.notify();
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
                cx.notify();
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
                cx.notify();
            });
        })
        .detach();
    }

    pub fn resize_viewport(&mut self, width: f32, height: f32, cx: &mut Context<Self>) {
        self.viewport_w = width;
        self.viewport_h = height;
        let Some(session) = self.session.clone() else {
            cx.notify();
            return;
        };
        if !session.is_connected() {
            cx.notify();
            return;
        }
        let win_idx = self.active_window_index;
        let include_shot = self.live_preview_enabled;
        self.is_busy = true;
        self.status_text = format!("Resizing sandbox to {width:.0}×{height:.0}...");
        cx.notify();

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
                cx.notify();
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
            cx.notify();
            return;
        };
        if !session.is_connected() {
            cx.notify();
            return;
        }
        cx.notify();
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
                cx.notify();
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
        cx.notify();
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
            cx.notify();
        }
        if need_refresh && session.is_connected() {
            self.refresh_snapshot_and_screenshot(cx);
        }
    }
}
