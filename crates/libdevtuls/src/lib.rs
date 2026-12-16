//! **libdevtuls** — Shared GPUI DevTools runtime, IPC broker, layout auditor,
//! Playwright-style automation API, and persistent JS/TS REPL engine.

#[cfg(feature = "agent")]
pub mod agent;
pub mod audit;
pub mod broker;
pub mod client;
pub mod codegen;
pub mod diff;
pub mod js_engine;
pub mod locator;
pub mod perf;
pub mod protocol;
pub mod repl;
pub mod runner;
pub mod script;
pub mod trace;

pub use audit::{
    annotate_audit_screenshot, audit_contrast_from_png, audit_snapshot, build_layout_tree,
    build_render_tree, crop_node_screenshot, format_geometry_summary, scope_snapshot,
    verify_tree_nesting, AuditIssue, AuditSeverity, InsetsDto, LayoutAuditReport, LayoutTreeNode,
    RenderNodeKind, RenderTreeNode, TreeNestingEdge, TreeNestingReport,
};
pub use broker::{
    broker_complete, broker_eval, broker_repl_reset, broker_rpc, fetch_snapshot,
    list_active_sessions, read_session_file, run_attach_broker_daemon, run_broker_daemon,
    send_broker, session_file_path, sessions_dir, stop_session, write_session_file, BrokerCmd,
    BrokerRequest, BrokerResponse, SessionDescriptor,
};
pub use client::{expect, Expect, Locator, Page};
pub use codegen::generate_rust_test;
pub use diff::{
    diff_layouts, diff_screenshots_png, ElementDelta, LayoutDiffReport, ScreenshotDiffReport,
};
pub use js_engine::{
    generate_ts_test, load_suite_folder, run_js_test, run_suite_script, JsRunOptions, SuiteScript,
    SuiteScriptKind,
};
pub use locator::{evaluate_query, hit_test_element, suggest_for_element, LocatorQuery};
pub use perf::{
    build_perf_report, capture_perf_sample, run_perf_benchmark, InsightSeverity, LatencyStats,
    PerfInsight, PerfReport, PerfSample, ProcessStats, UiComplexityStats,
};
pub use protocol::{
    ActionAck, AgentEvent, AgentMode, AgentRequest, AgentResponse, ElementInfo, FocusInfoDto,
    ModifiersDto, MouseButtonDto, RectDto, RpcError, StyleOverrideDto, TargetDescriptor, TextInfo,
    UiSnapshot, WindowInfo, WireMessage, ENV_DEVTOOLS_LISTEN, ENV_STUDIO_ADDR, ENV_STUDIO_SESSION,
    ENV_STUDIO_VIEWPORT, PROTOCOL_VERSION,
};
pub use repl::{JsReplSession, ReplEvalResult, ReplHistory};
pub use runner::{
    list_discoverable_targets, remove_target_file, resolve_workspace_binary, target_file_path,
    targets_dir, write_target_file, LaunchConfig, LogEntry, LogSource, SandboxListener,
    SandboxSession,
};
pub use script::{
    append_recorded_step, demo_form_script, demo_tasks_and_resize_script, evaluate_assertion,
    tul_demo_workspace_script, AssertionKind, TestScript, TestStep,
};
pub use trace::{RunTrace, StepStatus, StepTrace};
