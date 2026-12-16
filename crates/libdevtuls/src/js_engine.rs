//! Embedded V8 / TypeScript E2E test execution engine powered by `denoshim`.
//!
//! Exposes a Playwright-style `page` / `locator` / `expect` / `test` API to
//! sandboxed JavaScript and TypeScript scripts, forwarding every action and
//! assertion through [`SandboxSession`] and streaming live [`RunTrace`] updates.

use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use denoshim::deno_core;
use denoshim::deno_core::{op2, ModuleSpecifier, OpState};
use denoshim::deno_error::JsErrorBox;
use denoshim::{ConsoleLevel, ConsoleOutput, EngineOptions, Error as DenoError, JsEngine};
use serde::Deserialize;

use crate::audit::{
    audit_snapshot, build_layout_tree, build_render_tree, format_geometry_summary, scope_snapshot,
    verify_tree_nesting,
};
use crate::locator::LocatorQuery;
use crate::protocol::{AgentMode, RectDto, StyleOverrideDto};
use crate::runner::SandboxSession;
use crate::script::{AssertionKind, TestScript, TestStep};
use crate::trace::{RunTrace, StepStatus, StepTrace};

/// Callback invoked whenever a [`RunTrace`] is updated during script execution.
pub type TraceProgressCallback = Arc<dyn Fn(&RunTrace) + Send + Sync>;

/// Configuration options for [`run_js_test`].
#[derive(Clone, Debug)]
pub struct JsRunOptions {
    /// Display name recorded in [`RunTrace::script_name`].
    pub script_name: String,
    /// Maximum wall-clock execution time for the entire JS/TS script.
    pub timeout: Duration,
    /// Default auto-wait timeout for individual Playwright actions and assertions.
    pub default_step_timeout: Duration,
    /// When `true`, transpiles the script as TypeScript (`.ts`); otherwise `.js`.
    pub is_typescript: bool,
}

impl Default for JsRunOptions {
    fn default() -> Self {
        Self {
            script_name: "script.ts".to_string(),
            timeout: Duration::from_secs(30),
            default_step_timeout: Duration::from_secs(5),
            is_typescript: true,
        }
    }
}

pub(crate) struct JsEngineState {
    pub(crate) session: Arc<SandboxSession>,
    pub(crate) default_step_timeout: Duration,
    pub(crate) trace: Arc<Mutex<RunTrace>>,
    pub(crate) on_progress: Option<TraceProgressCallback>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum PageOpRequest {
    Snapshot,
    Windows,
    Audit,
    LayoutTree,
    RenderTree,
    Query {
        locator: LocatorQuery,
    },
    Element {
        locator: LocatorQuery,
    },
    TextContent {
        locator: LocatorQuery,
    },
    ClickPoint {
        x: f32,
        y: f32,
    },
    DragPoints {
        from_x: f32,
        from_y: f32,
        to_x: f32,
        to_y: f32,
        steps: usize,
    },
    Highlight {
        bounds: Option<RectDto>,
        label: Option<String>,
        duration_ms: u64,
    },
    HighlightBoxModel {
        bounds: RectDto,
        #[serde(default)]
        parent_bounds: Option<RectDto>,
        #[serde(default)]
        label: Option<String>,
        duration_ms: u64,
    },
    SetPaintFlashing {
        enabled: bool,
    },
    SetEventMonitor {
        enabled: bool,
    },
    FocusInfo,
    ListStates,
    GetState {
        name: String,
    },
    ListCommands,
    InvokeCommand {
        name: String,
        #[serde(default)]
        args: serde_json::Value,
    },
    AuditScope {
        #[serde(default)]
        scope_id: Option<String>,
    },
    GeometrySummary {
        #[serde(default)]
        scope_id: Option<String>,
    },
    VerifyNesting {
        prefix: String,
        #[serde(default)]
        min_indent: Option<f32>,
        #[serde(default)]
        scope_id: Option<String>,
    },
    SetStyleOverride {
        id: String,
        #[serde(default)]
        style: Option<StyleOverrideDto>,
    },
    ListStyleOverrides,
    SetMode {
        mode: String,
    },
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn emit_progress(trace: &Arc<Mutex<RunTrace>>, on_progress: &Option<TraceProgressCallback>) {
    if let Some(cb) = on_progress
        && let Ok(guard) = trace.lock()
    {
        cb(&guard);
    }
}

#[op2]
#[serde]
fn op_tul_step(
    state: &mut OpState,
    #[serde] step: TestStep,
) -> Result<serde_json::Value, JsErrorBox> {
    let (session, step_timeout, trace, on_progress) = {
        let ctx = state.borrow::<JsEngineState>();
        (
            ctx.session.clone(),
            ctx.default_step_timeout,
            ctx.trace.clone(),
            ctx.on_progress.clone(),
        )
    };

    let idx = {
        let mut guard = trace
            .lock()
            .map_err(|_| JsErrorBox::generic("RunTrace lock poisoned"))?;
        let idx = guard.steps.len();
        guard.steps.push(StepTrace {
            index: idx,
            summary: step.summary(),
            step: step.clone(),
            status: StepStatus::Running,
            duration_ms: 0,
            error: None,
            matched_element: None,
            screenshot_png_base64: None,
        });
        idx
    };
    emit_progress(&trace, &on_progress);

    let page = session.page().with_timeout(step_timeout);
    let step_start = Instant::now();
    let outcome = session.execute_script_step(&page, &step);
    let elapsed_ms = step_start.elapsed().as_millis() as u64;

    match outcome {
        Ok((matched, shot)) => {
            if let Ok(mut guard) = trace.lock()
                && let Some(entry) = guard.steps.get_mut(idx)
            {
                entry.status = StepStatus::Passed;
                entry.duration_ms = elapsed_ms;
                entry.matched_element = matched.clone();
                entry.screenshot_png_base64 = shot.clone();
            }
            emit_progress(&trace, &on_progress);
            Ok(serde_json::json!({
                "matched": matched,
                "screenshot_png_base64": shot,
            }))
        }
        Err(err) => {
            let failure_shot = page.screenshot_base64().ok().map(|(_, _, b64)| b64);
            if let Ok(mut guard) = trace.lock() {
                if let Some(entry) = guard.steps.get_mut(idx) {
                    entry.status = StepStatus::Failed;
                    entry.duration_ms = elapsed_ms;
                    entry.error = Some(err.clone());
                    entry.screenshot_png_base64 = failure_shot;
                }
                guard.passed = false;
            }
            emit_progress(&trace, &on_progress);
            Err(JsErrorBox::generic(err))
        }
    }
}

#[op2]
#[serde]
fn op_tul_page_op(
    state: &mut OpState,
    #[serde] op: PageOpRequest,
) -> Result<serde_json::Value, JsErrorBox> {
    let (session, step_timeout) = {
        let ctx = state.borrow::<JsEngineState>();
        (ctx.session.clone(), ctx.default_step_timeout)
    };
    let page = session.page().with_timeout(step_timeout);

    let value = match op {
        PageOpRequest::Snapshot => {
            let snap = page.snapshot().map_err(JsErrorBox::generic)?;
            serde_json::to_value(snap).map_err(|e| JsErrorBox::generic(e.to_string()))?
        }
        PageOpRequest::Windows => {
            let wins = page.windows().map_err(JsErrorBox::generic)?;
            serde_json::to_value(wins).map_err(|e| JsErrorBox::generic(e.to_string()))?
        }
        PageOpRequest::Audit => {
            let snap = page.snapshot().map_err(JsErrorBox::generic)?;
            let report = audit_snapshot(&snap);
            serde_json::to_value(report).map_err(|e| JsErrorBox::generic(e.to_string()))?
        }
        PageOpRequest::LayoutTree => {
            let snap = page.snapshot().map_err(JsErrorBox::generic)?;
            let tree = build_layout_tree(&snap);
            serde_json::to_value(tree).map_err(|e| JsErrorBox::generic(e.to_string()))?
        }
        PageOpRequest::RenderTree => {
            let snap = page.snapshot().map_err(JsErrorBox::generic)?;
            let tree = build_render_tree(&snap);
            serde_json::to_value(tree).map_err(|e| JsErrorBox::generic(e.to_string()))?
        }
        PageOpRequest::Query { locator } => {
            let els = page.locator(locator).all().map_err(JsErrorBox::generic)?;
            serde_json::to_value(els).map_err(|e| JsErrorBox::generic(e.to_string()))?
        }
        PageOpRequest::Element { locator } => {
            let el = page
                .locator(locator)
                .element()
                .map_err(JsErrorBox::generic)?;
            serde_json::to_value(el).map_err(|e| JsErrorBox::generic(e.to_string()))?
        }
        PageOpRequest::TextContent { locator } => {
            let el = page
                .locator(locator)
                .element()
                .map_err(JsErrorBox::generic)?;
            let txt = el.text.or(el.label);
            serde_json::to_value(txt).map_err(|e| JsErrorBox::generic(e.to_string()))?
        }
        PageOpRequest::ClickPoint { x, y } => {
            let ack = page.click_point(x, y).map_err(JsErrorBox::generic)?;
            serde_json::to_value(ack).map_err(|e| JsErrorBox::generic(e.to_string()))?
        }
        PageOpRequest::DragPoints {
            from_x,
            from_y,
            to_x,
            to_y,
            steps,
        } => {
            let ack = page
                .drag_points((from_x, from_y), (to_x, to_y), steps)
                .map_err(JsErrorBox::generic)?;
            serde_json::to_value(ack).map_err(|e| JsErrorBox::generic(e.to_string()))?
        }
        PageOpRequest::Highlight {
            bounds,
            label,
            duration_ms,
        } => {
            page.highlight(bounds, label.as_deref(), duration_ms)
                .map_err(JsErrorBox::generic)?;
            serde_json::Value::Null
        }
        PageOpRequest::HighlightBoxModel {
            bounds,
            parent_bounds,
            label,
            duration_ms,
        } => {
            page.highlight_box_model(bounds, parent_bounds, label.as_deref(), duration_ms)
                .map_err(JsErrorBox::generic)?;
            serde_json::Value::Null
        }
        PageOpRequest::SetPaintFlashing { enabled } => {
            page.set_paint_flashing(enabled)
                .map_err(JsErrorBox::generic)?;
            serde_json::Value::Null
        }
        PageOpRequest::SetEventMonitor { enabled } => {
            page.set_event_monitor(enabled)
                .map_err(JsErrorBox::generic)?;
            serde_json::Value::Null
        }
        PageOpRequest::FocusInfo => {
            let info = page.focus_info().map_err(JsErrorBox::generic)?;
            serde_json::to_value(info).map_err(|e| JsErrorBox::generic(e.to_string()))?
        }
        PageOpRequest::ListStates => {
            let states = page.list_states().map_err(JsErrorBox::generic)?;
            serde_json::to_value(states).map_err(|e| JsErrorBox::generic(e.to_string()))?
        }
        PageOpRequest::GetState { name } => page.get_state(&name).map_err(JsErrorBox::generic)?,
        PageOpRequest::ListCommands => {
            let cmds = page.list_commands().map_err(JsErrorBox::generic)?;
            serde_json::to_value(cmds).map_err(|e| JsErrorBox::generic(e.to_string()))?
        }
        PageOpRequest::InvokeCommand { name, args } => page
            .invoke_command(&name, args)
            .map_err(JsErrorBox::generic)?,
        PageOpRequest::AuditScope { scope_id } => {
            let snap = page.snapshot().map_err(JsErrorBox::generic)?;
            let scoped = match scope_id {
                Some(ref id) if !id.is_empty() => {
                    scope_snapshot(&snap, id).map_err(JsErrorBox::generic)?
                }
                _ => snap,
            };
            let report = audit_snapshot(&scoped);
            serde_json::to_value(report).map_err(|e| JsErrorBox::generic(e.to_string()))?
        }
        PageOpRequest::GeometrySummary { scope_id } => {
            let snap = page.snapshot().map_err(JsErrorBox::generic)?;
            let scoped = match scope_id {
                Some(ref id) if !id.is_empty() => {
                    scope_snapshot(&snap, id).map_err(JsErrorBox::generic)?
                }
                _ => snap,
            };
            serde_json::Value::String(format_geometry_summary(&scoped))
        }
        PageOpRequest::VerifyNesting {
            prefix,
            min_indent,
            scope_id,
        } => {
            let snap = page.snapshot().map_err(JsErrorBox::generic)?;
            let scoped = match scope_id {
                Some(ref id) if !id.is_empty() => {
                    scope_snapshot(&snap, id).map_err(JsErrorBox::generic)?
                }
                _ => snap,
            };
            let report = verify_tree_nesting(&scoped, &prefix, min_indent.unwrap_or(8.0));
            serde_json::to_value(report).map_err(|e| JsErrorBox::generic(e.to_string()))?
        }
        PageOpRequest::SetStyleOverride { id, style } => {
            page.set_style_override(&id, style)
                .map_err(JsErrorBox::generic)?;
            serde_json::Value::Null
        }
        PageOpRequest::ListStyleOverrides => {
            let map = page.list_style_overrides().map_err(JsErrorBox::generic)?;
            serde_json::to_value(map).map_err(|e| JsErrorBox::generic(e.to_string()))?
        }
        PageOpRequest::SetMode { mode } => {
            let parsed = match mode.to_lowercase().as_str() {
                "idle" => AgentMode::Idle,
                "pick_locator" | "pick" | "inspect" => AgentMode::PickLocator,
                "record" => AgentMode::Record,
                other => {
                    return Err(JsErrorBox::generic(format!(
                        "Unknown agent mode: {other:?}"
                    )))
                }
            };
            page.set_mode(parsed).map_err(JsErrorBox::generic)?;
            serde_json::Value::Null
        }
    };

    Ok(value)
}

#[op2(fast)]
fn op_tul_test_marker(state: &mut OpState, #[string] name: String, #[string] phase: String) {
    let session = state.borrow::<JsEngineState>().session.clone();
    session.push_studio_log(format!("[test] {phase}: {name}"));
}

denoshim::deno_core::extension!(
    tul_studio,
    ops = [op_tul_step, op_tul_page_op, op_tul_test_marker],
    esm_entry_point = "ext:tul_studio/js_prelude.js",
    esm = [dir "src", "js_prelude.js"],
);

pub(crate) fn init_extension() -> denoshim::deno_core::Extension {
    tul_studio::init()
}

/// Executes a sandboxed JavaScript or TypeScript E2E test script against `session`.
///
/// The script runs on a dedicated OS thread with its own V8 isolate and
/// current-thread Tokio runtime. `console.*` output is forwarded to
/// `session.push_studio_log`, and live [`RunTrace`] progress is streamed via
/// `on_progress`.
pub fn run_js_test(
    session: &Arc<SandboxSession>,
    source: &str,
    opts: JsRunOptions,
    on_progress: Option<TraceProgressCallback>,
) -> RunTrace {
    denoshim::init_platform();

    let session = session.clone();
    let source = source.to_string();

    let handle = std::thread::Builder::new()
        .name("tul-studio-js-engine".to_string())
        .spawn(move || run_js_test_on_thread(session, source, opts, on_progress));

    match handle {
        Ok(join) => match join.join() {
            Ok(trace) => trace,
            Err(_) => RunTrace {
                script_name: "script".to_string(),
                started_at_ms: now_ms(),
                total_duration_ms: 0,
                passed: false,
                steps: vec![StepTrace {
                    index: 0,
                    summary: "JS Engine Panic".to_string(),
                    step: TestStep::WaitMs { ms: 0 },
                    status: StepStatus::Failed,
                    duration_ms: 0,
                    error: Some("JS engine worker thread panicked".to_string()),
                    matched_element: None,
                    screenshot_png_base64: None,
                }],
            },
        },
        Err(e) => RunTrace {
            script_name: "script".to_string(),
            started_at_ms: now_ms(),
            total_duration_ms: 0,
            passed: false,
            steps: vec![StepTrace {
                index: 0,
                summary: "JS Engine Thread Error".to_string(),
                step: TestStep::WaitMs { ms: 0 },
                status: StepStatus::Failed,
                duration_ms: 0,
                error: Some(format!("Failed to spawn JS engine thread: {e}")),
                matched_element: None,
                screenshot_png_base64: None,
            }],
        },
    }
}

fn run_js_test_on_thread(
    session: Arc<SandboxSession>,
    source: String,
    opts: JsRunOptions,
    on_progress: Option<TraceProgressCallback>,
) -> RunTrace {
    let run_start = Instant::now();
    let trace = Arc::new(Mutex::new(RunTrace {
        script_name: opts.script_name.clone(),
        started_at_ms: now_ms(),
        total_duration_ms: 0,
        passed: true,
        steps: Vec::new(),
    }));
    emit_progress(&trace, &on_progress);

    let rt = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            record_synthetic_failure(&session, &trace, "Runtime Init Error", e.to_string());
            finalize_trace(&trace, run_start, &on_progress);
            return clone_trace(&trace);
        }
    };

    rt.block_on(async {
        let log_session = session.clone();
        let console = ConsoleOutput::Callback(Rc::new(move |level, message| {
            let tag = match level {
                ConsoleLevel::Debug => "debug",
                ConsoleLevel::Info => "log",
                ConsoleLevel::Warn => "warn",
                ConsoleLevel::Error => "error",
            };
            for line in message.lines() {
                log_session.push_studio_log(format!("[js:{tag}] {line}"));
            }
        }));

        let mut engine = match JsEngine::new(EngineOptions {
            extensions: vec![tul_studio::init()],
            console,
            ..Default::default()
        }) {
            Ok(engine) => engine,
            Err(err) => {
                record_synthetic_failure(&session, &trace, "Engine Init Error", err.to_string());
                return;
            }
        };

        engine.op_state().borrow_mut().put(JsEngineState {
            session: session.clone(),
            default_step_timeout: opts.default_step_timeout,
            trace: trace.clone(),
            on_progress: on_progress.clone(),
        });

        let _deadline = match engine.terminator().deadline(opts.timeout) {
            Ok(d) => Some(d),
            Err(err) => {
                record_synthetic_failure(&session, &trace, "Deadline Error", err.to_string());
                return;
            }
        };

        let spec_url = if opts.is_typescript {
            "file:///tul-studio/test.ts"
        } else {
            "file:///tul-studio/test.js"
        };
        let specifier = match ModuleSpecifier::parse(spec_url) {
            Ok(s) => s,
            Err(err) => {
                record_synthetic_failure(&session, &trace, "Specifier Error", err.to_string());
                return;
            }
        };

        if let Err(err) = engine.load_module(&specifier, source).await {
            let already_failed = trace
                .lock()
                .map(|g| g.steps.iter().any(|s| s.status == StepStatus::Failed))
                .unwrap_or(false);

            if !already_failed {
                let (summary, msg) = match &err {
                    DenoError::Terminated(reason) => (
                        "Execution Timed Out".to_string(),
                        format!("Script terminated ({reason}) after {:?}", opts.timeout),
                    ),
                    _ => ("Script Error".to_string(), err.to_string()),
                };
                record_synthetic_failure(&session, &trace, &summary, msg);
            } else if let Ok(mut guard) = trace.lock() {
                guard.passed = false;
            }
        }
    });

    finalize_trace(&trace, run_start, &on_progress);
    clone_trace(&trace)
}

fn record_synthetic_failure(
    session: &SandboxSession,
    trace: &Arc<Mutex<RunTrace>>,
    summary: &str,
    error: String,
) {
    let shot = if session.is_connected() {
        session
            .page()
            .screenshot_base64()
            .ok()
            .map(|(_, _, b64)| b64)
    } else {
        None
    };

    if let Ok(mut guard) = trace.lock() {
        let idx = guard.steps.len();
        guard.passed = false;
        guard.steps.push(StepTrace {
            index: idx,
            summary: summary.to_string(),
            step: TestStep::WaitMs { ms: 0 },
            status: StepStatus::Failed,
            duration_ms: 0,
            error: Some(error),
            matched_element: None,
            screenshot_png_base64: shot,
        });
    }
}

fn finalize_trace(
    trace: &Arc<Mutex<RunTrace>>,
    run_start: Instant,
    on_progress: &Option<TraceProgressCallback>,
) {
    if let Ok(mut guard) = trace.lock() {
        guard.total_duration_ms = run_start.elapsed().as_millis() as u64;
    }
    emit_progress(trace, on_progress);
}

fn clone_trace(trace: &Arc<Mutex<RunTrace>>) -> RunTrace {
    trace
        .lock()
        .map(|g| g.clone())
        .unwrap_or_else(|_| RunTrace {
            script_name: "script".to_string(),
            started_at_ms: now_ms(),
            total_duration_ms: 0,
            passed: false,
            steps: Vec::new(),
        })
}

/// Converts a declarative [`TestScript`] into an idiomatic Playwright-style TypeScript test.
pub fn generate_ts_test(script: &TestScript) -> String {
    let mut out = String::new();
    out.push_str(&format!("// {}\n", script.name));
    if !script.description.is_empty() {
        out.push_str(&format!("// {}\n", script.description));
    }
    out.push('\n');
    out.push_str(&format!("await test({:?}, async () => {{\n", script.name));

    if let Some((w, h)) = script.viewport {
        out.push_str(&format!("  await page.resize({w:.0}, {h:.0});\n"));
    }

    for step in &script.steps {
        out.push_str("  ");
        out.push_str(&step_to_ts(step));
        out.push('\n');
    }

    out.push_str("});\n");
    out
}

fn locator_to_ts(query: &LocatorQuery) -> String {
    match query {
        LocatorQuery::ById { id } => format!("page.getById({id:?})"),
        LocatorQuery::ByRole { role, name, exact } => match name {
            Some(n) => format!("page.getByRole({role:?}, {n:?}, {exact})"),
            None => format!("page.getByRole({role:?})"),
        },
        LocatorQuery::ByLabel { label, exact } => {
            if *exact {
                format!("page.getByLabel({label:?}, true)")
            } else {
                format!("page.getByLabel({label:?})")
            }
        }
        LocatorQuery::ByText { text, exact } => {
            if *exact {
                format!("page.getByText({text:?}, true)")
            } else {
                format!("page.getByText({text:?})")
            }
        }
        LocatorQuery::ByPlaceholder { placeholder, exact } => {
            if *exact {
                format!("page.getByPlaceholder({placeholder:?}, true)")
            } else {
                format!("page.getByPlaceholder({placeholder:?})")
            }
        }
        LocatorQuery::ByPath { path } => format!("page.getByPath({path:?})"),
        LocatorQuery::Within { scope, inner } => {
            format!("{}.within({})", locator_to_ts(inner), locator_to_ts(scope))
        }
        LocatorQuery::FilterText { inner, text, exact } => {
            format!("{}.filterText({text:?}, {exact})", locator_to_ts(inner))
        }
        LocatorQuery::FilterVisible { inner } => {
            format!("{}.filterVisible()", locator_to_ts(inner))
        }
        LocatorQuery::Nth { inner, index } => {
            format!("{}.nth({index})", locator_to_ts(inner))
        }
        LocatorQuery::First { inner } => format!("{}.first()", locator_to_ts(inner)),
        LocatorQuery::Last { inner } => format!("{}.last()", locator_to_ts(inner)),
    }
}

fn step_to_ts(step: &TestStep) -> String {
    match step {
        TestStep::Resize { width, height } => {
            format!("await page.resize({width:.0}, {height:.0});")
        }
        TestStep::Click { locator } => format!("await {}.click();", locator_to_ts(locator)),
        TestStep::DoubleClick { locator } => {
            format!("await {}.doubleClick();", locator_to_ts(locator))
        }
        TestStep::RightClick { locator } => {
            format!("await {}.rightClick();", locator_to_ts(locator))
        }
        TestStep::Hover { locator } => format!("await {}.hover();", locator_to_ts(locator)),
        TestStep::Fill { locator, value } => {
            format!("await {}.fill({value:?});", locator_to_ts(locator))
        }
        TestStep::TypeText { locator, text } => match locator {
            Some(loc) => format!("await {}.typeText({text:?});", locator_to_ts(loc)),
            None => format!("await page.typeText({text:?});"),
        },
        TestStep::Press { key } => format!("await page.press({key:?});"),
        TestStep::DragTo { from, to } => {
            format!(
                "await {}.dragTo({});",
                locator_to_ts(from),
                locator_to_ts(to)
            )
        }
        TestStep::Scroll {
            locator,
            delta_x,
            delta_y,
        } => {
            format!(
                "await {}.scroll({delta_x:.0}, {delta_y:.0});",
                locator_to_ts(locator)
            )
        }
        TestStep::WaitMs { ms } => format!("await page.waitForTimeout({ms});"),
        TestStep::Screenshot { name } => match name {
            Some(n) => format!("await page.screenshot({n:?});"),
            None => "await page.screenshot();".to_string(),
        },
        TestStep::Assert { locator, assertion } => {
            let loc = locator_to_ts(locator);
            match assertion {
                AssertionKind::ToBeVisible => format!("await expect({loc}).toBeVisible();"),
                AssertionKind::ToBeHidden => format!("await expect({loc}).toBeHidden();"),
                AssertionKind::ToExist => format!("await expect({loc}).toExist();"),
                AssertionKind::ToHaveCount { count } => {
                    format!("await expect({loc}).toHaveCount({count});")
                }
                AssertionKind::ToHaveText { text, exact: true } => {
                    format!("await expect({loc}).toHaveText({text:?});")
                }
                AssertionKind::ToHaveText { text, exact: false } => {
                    format!("await expect({loc}).toContainText({text:?});")
                }
                AssertionKind::ToHaveValue { value } => {
                    format!("await expect({loc}).toHaveValue({value:?});")
                }
                AssertionKind::ToBeChecked { expected: true } => {
                    format!("await expect({loc}).toBeChecked();")
                }
                AssertionKind::ToBeChecked { expected: false } => {
                    format!("await expect({loc}).toBeUnchecked();")
                }
                AssertionKind::ToBeDisabled { expected: true } => {
                    format!("await expect({loc}).toBeDisabled();")
                }
                AssertionKind::ToBeDisabled { expected: false } => {
                    format!("await expect({loc}).toBeEnabled();")
                }
                AssertionKind::ToBeFocused => format!("await expect({loc}).toBeFocused();"),
                AssertionKind::ToHaveBoundsMin {
                    min_width,
                    min_height,
                } => format!(
                    "await expect({loc}).toHaveBoundsMin({min_width:.0}, {min_height:.0});"
                ),
            }
        }
    }
}

/// Built-in TypeScript preset exercising the Demo App profile form flow.
pub fn demo_form_ts() -> String {
    r#"// Demo App — Profile Form Flow (TypeScript)
interface Profile {
  name: string;
  email: string;
}

const profile: Profile = {
  name: "Ada Lovelace",
  email: "ada@analytical.org",
};

await test("Demo App — Profile Form Flow", async () => {
  await page.resize(1100, 760);
  await expect(page.getById("submit-btn")).toBeDisabled();

  console.log("Filling profile for", profile.name);
  await page.getById("name-input").fill(profile.name);
  await page.getById("email-input").fill(profile.email);
  await page.getById("terms-checkbox").click();

  await expect(page.getById("terms-checkbox")).toBeChecked();
  await expect(page.getById("submit-btn")).toBeEnabled();

  await page.getById("submit-btn").click();
  await expect(page.getById("status-banner")).toContainText(
    `Saved ${profile.name} (${profile.email})`
  );
  await page.screenshot("profile-submitted");
});
"#
    .to_string()
}

/// Built-in TypeScript preset exercising counter increments, task creation, and viewport resize.
pub fn demo_tasks_and_resize_ts() -> String {
    r#"// Demo App — Tasks & Responsive Resize (TypeScript)
await test("Demo App — Tasks & Responsive Resize", async () => {
  await page.resize(1200, 800);

  for (let i = 0; i < 2; i++) {
    await page.getById("inc-btn").click();
  }
  await expect(page.getById("counter-value")).toContainText("Count: 2");

  const tasks: string[] = ["Inspect tree", "Run headless E2E"];
  for (const title of tasks) {
    await page.getById("task-input").fill(title);
    await page.getById("add-task-btn").click();
  }

  await expect(page.getById("task-count")).toContainText("4 tasks");
  await expect(page.getByText("Inspect tree")).toBeVisible();
  await expect(page.getByText("Run headless E2E")).toBeVisible();

  await page.resize(820, 620);
  await expect(page.getById("viewport-readout")).toContainText("820x620");
  await page.screenshot("resized-820x620");
});
"#
    .to_string()
}

/// Built-in TypeScript smoke test for TulPaint.
pub fn tul_paint_smoke_ts() -> String {
    r#"// TulPaint — Smoke Check (TypeScript)
await test("TulPaint — Smoke Check", async () => {
  await page.resize(1280, 800);
  await expect(page.getById("paint-artboard")).toBeVisible();
  await expect(page.getById("strip-tool-Brush")).toBeVisible();
  await expect(page.getById("strip-tool-Rectangle")).toBeVisible();

  await page.getById("strip-tool-Rectangle").click();
  await expect(page.getById("paint-active-tool")).toContainText("Rectangle");
  await page.getById("strip-tool-Brush").click();
  await expect(page.getById("paint-active-tool")).toContainText("Brush");
  await page.screenshot("tul-paint-smoke");
});
"#
    .to_string()
}

/// Script language kind discovered inside a test suite folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SuiteScriptKind {
    TypeScript,
    JavaScript,
    Json,
}

impl SuiteScriptKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::TypeScript => "TS",
            Self::JavaScript => "JS",
            Self::Json => "JSON",
        }
    }
}

/// A single test script file loaded from a suite directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SuiteScript {
    pub name: String,
    pub relative_path: String,
    pub path: PathBuf,
    pub kind: SuiteScriptKind,
    pub content: String,
}

/// Recursively loads `.ts`, `.mts`, `.js`, `.mjs`, and `.json` test scripts from `dir`.
pub fn load_suite_folder(dir: &Path) -> Result<Vec<SuiteScript>, String> {
    if !dir.exists() {
        return Err(format!("Suite folder does not exist: {}", dir.display()));
    }
    if !dir.is_dir() {
        return Err(format!("Suite path is not a directory: {}", dir.display()));
    }

    let mut files = Vec::new();
    collect_suite_files(dir, dir, &mut files)?;
    files.sort_by(|a, b| a.relative_path.cmp(&b.relative_path));

    if files.is_empty() {
        return Err(format!(
            "No .ts, .js, or .json test scripts found in {}",
            dir.display()
        ));
    }
    Ok(files)
}

fn collect_suite_files(
    root: &Path,
    current: &Path,
    out: &mut Vec<SuiteScript>,
) -> Result<(), String> {
    let entries = fs::read_dir(current)
        .map_err(|e| format!("Failed to read folder {}: {e}", current.display()))?;

    for entry in entries {
        let entry = entry.map_err(|e| format!("Directory entry error: {e}"))?;
        let path = entry.path();
        let file_name = entry.file_name().to_string_lossy().into_owned();

        if path.is_dir() {
            if file_name.starts_with('.')
                || file_name == "node_modules"
                || file_name == "target"
            {
                continue;
            }
            collect_suite_files(root, &path, out)?;
            continue;
        }

        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .map(str::to_ascii_lowercase);
        let Some(kind) = ext.as_deref().and_then(|e| match e {
            "ts" | "mts" => Some(SuiteScriptKind::TypeScript),
            "js" | "mjs" => Some(SuiteScriptKind::JavaScript),
            "json" => Some(SuiteScriptKind::Json),
            _ => None,
        }) else {
            continue;
        };

        let content = fs::read_to_string(&path)
            .map_err(|e| format!("Failed to read {}: {e}", path.display()))?;
        let relative_path = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| relative_path.clone());

        out.push(SuiteScript {
            name,
            relative_path,
            path,
            kind,
            content,
        });
    }
    Ok(())
}

/// Executes a [`SuiteScript`] (TypeScript, JavaScript, or declarative JSON) against `session`.
pub fn run_suite_script(
    session: &Arc<SandboxSession>,
    script: &SuiteScript,
    mut opts: JsRunOptions,
    on_progress: Option<TraceProgressCallback>,
) -> RunTrace {
    opts.script_name = script.relative_path.clone();
    match script.kind {
        SuiteScriptKind::TypeScript => {
            opts.is_typescript = true;
            run_js_test(session, &script.content, opts, on_progress)
        }
        SuiteScriptKind::JavaScript => {
            opts.is_typescript = false;
            run_js_test(session, &script.content, opts, on_progress)
        }
        SuiteScriptKind::Json => match serde_json::from_str::<TestScript>(&script.content) {
            Ok(parsed) => {
                if let Some(cb) = on_progress {
                    let cb_ref = |trace: &RunTrace| cb(trace);
                    session.run_script(&parsed, Some(&cb_ref))
                } else {
                    session.run_script(&parsed, None)
                }
            }
            Err(err) => RunTrace {
                script_name: script.relative_path.clone(),
                started_at_ms: now_ms(),
                total_duration_ms: 0,
                passed: false,
                steps: vec![StepTrace {
                    index: 0,
                    summary: "JSON Parse Error".to_string(),
                    step: TestStep::WaitMs { ms: 0 },
                    status: StepStatus::Failed,
                    duration_ms: 0,
                    error: Some(format!("Invalid TestScript JSON in {}: {err}", script.relative_path)),
                    matched_element: None,
                    screenshot_png_base64: None,
                }],
            },
        },
    }
}
