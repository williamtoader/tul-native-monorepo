use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use libdevtuls::{
    annotate_audit_screenshot, audit_contrast_from_png, audit_snapshot, broker_eval,
    broker_repl_reset, broker_rpc, build_layout_tree, build_render_tree, crop_node_screenshot,
    diff_layouts, diff_screenshots_png, fetch_snapshot, format_geometry_summary,
    list_active_sessions, list_discoverable_targets, read_session_file,
    run_attach_broker_daemon, run_broker_daemon, scope_snapshot, send_broker, session_file_path,
    stop_session, verify_tree_nesting, AgentRequest, AgentResponse, AuditSeverity, BrokerCmd,
    LayoutAuditReport, ModifiersDto, MouseButtonDto, RectDto, TargetDescriptor,
    UiSnapshot,
};
use tul_dap::{
    discover_lldb_dap, Breakpoint, DebugEvent, DebugSession, DebugVariable,
};

use crate::{
    parse_common_flags, parse_locator_target, parse_viewport, print_repl_result,
    write_or_print_json, ParsedTarget,
};

pub(crate) fn run_daemon(args: &[String]) -> Result<(), String> {
    let mut name = "default".to_string();
    let mut program = None::<String>;
    let mut viewport = Some((1440.0_f32, 900.0_f32));
    let mut cwd = None::<PathBuf>;
    let mut app_args = Vec::<String>::new();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--name" => {
                i += 1;
                name = args.get(i).ok_or("Missing value for --name")?.clone();
            }
            "--program" => {
                i += 1;
                program = Some(args.get(i).ok_or("Missing value for --program")?.clone());
            }
            "--viewport" => {
                i += 1;
                viewport = Some(parse_viewport(
                    args.get(i).ok_or("Missing value for --viewport")?,
                )?);
            }
            "--cwd" => {
                i += 1;
                cwd = Some(PathBuf::from(
                    args.get(i).ok_or("Missing value for --cwd")?,
                ));
            }
            "--arg" => {
                i += 1;
                app_args.push(args.get(i).ok_or("Missing value for --arg")?.clone());
            }
            other => return Err(format!("Unknown daemon flag: {other}")),
        }
        i += 1;
    }

    let program = program.ok_or("Missing --program for _daemon")?;
    run_broker_daemon(name, program, app_args, viewport, cwd)
}

fn redact_tokens(val: serde_json::Value) -> serde_json::Value {
    match val {
        serde_json::Value::Object(map) => {
            let redacted = map
                .into_iter()
                .map(|(k, v)| {
                    if k == "token" {
                        (k, serde_json::Value::String("<redacted>".to_string()))
                    } else {
                        (k, redact_tokens(v))
                    }
                })
                .collect();
            serde_json::Value::Object(redacted)
        }
        serde_json::Value::Array(arr) => {
            serde_json::Value::Array(arr.into_iter().map(redact_tokens).collect())
        }
        other => other,
    }
}

pub(crate) fn run_attach_daemon(args: &[String]) -> Result<(), String> {
    let mut name = "default".to_string();
    let mut pid = None::<u32>;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--name" => {
                i += 1;
                name = args.get(i).ok_or("Missing --name")?.clone();
            }
            "--pid" => {
                i += 1;
                pid = Some(
                    args.get(i)
                        .ok_or("Missing --pid")?
                        .parse()
                        .map_err(|_| "Invalid --pid")?,
                );
            }
            other => return Err(format!("Unknown attach daemon flag: {other}")),
        }
        i += 1;
    }

    let pid = pid.ok_or("Missing --pid")?;
    let target = list_discoverable_targets()
        .into_iter()
        .find(|t| t.pid == pid)
        .ok_or_else(|| format!("Target PID {pid} not found in discoverable targets"))?;
    run_attach_broker_daemon(name, target)
}

fn ensure_session_slot_free(name: &str) -> Result<(), String> {
    let session_path = session_file_path(name)?;
    if let Ok(existing) = read_session_file(name) {
        if send_broker(&existing, BrokerCmd::Status).is_ok() {
            return Err(format!(
                "Session {name:?} is already running (app_pid={}). Stop it first with `tul-ctl stop --name {name}`.",
                existing.app_pid
            ));
        }
        let _ = fs::remove_file(&session_path);
    }
    Ok(())
}

fn wait_for_broker_ready(name: &str, child: &mut std::process::Child) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(25);
    loop {
        if let Ok(desc) = read_session_file(name)
            && desc.broker_pid == child.id()
            && send_broker(&desc, BrokerCmd::Status).is_ok()
        {
            let redacted = redact_tokens(serde_json::to_value(&desc).unwrap());
            println!("{}", serde_json::to_string_pretty(&redacted).unwrap());
            return Ok(());
        }
        if let Ok(Some(status)) = child.try_wait() {
            return Err(format!(
                "tul-ctl daemon exited early ({status}) before target connected"
            ));
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Timed out waiting for tul-ctl daemon and target app startup".to_string());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

pub(crate) fn cmd_targets() -> Result<(), String> {
    let targets = list_discoverable_targets();
    let redacted = redact_tokens(serde_json::to_value(&targets).unwrap());
    println!("{}", serde_json::to_string_pretty(&redacted).unwrap());
    Ok(())
}

pub(crate) fn cmd_attach(args: &[String]) -> Result<(), String> {
    let mut name = "default".to_string();
    let mut pid = None::<u32>;
    let mut app_filter = None::<String>;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--name" => {
                i += 1;
                name = args.get(i).ok_or("Missing value for --name")?.clone();
            }
            "--pid" => {
                i += 1;
                pid = Some(
                    args.get(i)
                        .ok_or("Missing value for --pid")?
                        .parse()
                        .map_err(|_| "Invalid --pid")?,
                );
            }
            "--app" => {
                i += 1;
                app_filter = Some(
                    args.get(i)
                        .ok_or("Missing value for --app")?
                        .to_lowercase(),
                );
            }
            other => return Err(format!("Unknown attach flag: {other}")),
        }
        i += 1;
    }

    ensure_session_slot_free(&name)?;
    let targets = list_discoverable_targets();
    let matches: Vec<TargetDescriptor> = targets
        .into_iter()
        .filter(|t| pid.is_none_or(|p| t.pid == p))
        .filter(|t| {
            app_filter
                .as_ref()
                .is_none_or(|f| t.app_name.to_lowercase().contains(f))
        })
        .collect();

    let target = match matches.len() {
        0 => {
            return Err(
                "No discoverable TUL_DEVTOOLS=1 targets matched. Launch target app with `TUL_DEVTOOLS=1`."
                    .to_string(),
            )
        }
        1 => matches.into_iter().next().unwrap(),
        n => {
            return Err(format!(
                "Ambiguous: {n} targets match. Pass --pid <pid> or --app <name>. Run `tul-ctl targets`."
            ))
        }
    };

    let exe = env::current_exe().map_err(|e| format!("Failed to locate tul-ctl binary: {e}"))?;
    let mut child = Command::new(exe)
        .arg("_attach_daemon")
        .arg("--name")
        .arg(&name)
        .arg("--pid")
        .arg(target.pid.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Failed to spawn tul-ctl attach daemon: {e}"))?;

    wait_for_broker_ready(&name, &mut child)
}

pub(crate) fn cmd_start(args: &[String]) -> Result<(), String> {
    let mut name = "default".to_string();
    let mut viewport = "1440x900".to_string();
    let mut cwd = None::<String>;
    let mut app_args = Vec::<String>::new();
    let mut program = None::<String>;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--name" => {
                i += 1;
                name = args.get(i).ok_or("Missing value for --name")?.clone();
            }
            "--viewport" => {
                i += 1;
                viewport = args.get(i).ok_or("Missing value for --viewport")?.clone();
                parse_viewport(&viewport)?;
            }
            "--cwd" => {
                i += 1;
                cwd = Some(args.get(i).ok_or("Missing value for --cwd")?.clone());
            }
            "--arg" => {
                i += 1;
                app_args.push(args.get(i).ok_or("Missing value for --arg")?.clone());
            }
            flag if flag.starts_with('-') => {
                return Err(format!("Unknown start flag: {flag}"));
            }
            pos => {
                if program.is_none() {
                    program = Some(pos.to_string());
                } else {
                    app_args.push(pos.to_string());
                }
            }
        }
        i += 1;
    }

    let program = program
        .ok_or("Usage: tul-ctl start <binary> [--name default] [--viewport 1440x900]")?;
    ensure_session_slot_free(&name)?;

    let exe = env::current_exe().map_err(|e| format!("Failed to locate tul-ctl binary: {e}"))?;
    let mut cmd = Command::new(exe);
    cmd.arg("_daemon")
        .arg("--name")
        .arg(&name)
        .arg("--program")
        .arg(&program)
        .arg("--viewport")
        .arg(&viewport);
    if let Some(dir) = cwd {
        cmd.arg("--cwd").arg(dir);
    }
    for a in app_args {
        cmd.arg("--arg").arg(a);
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to spawn tul-ctl daemon: {e}"))?;

    wait_for_broker_ready(&name, &mut child)
}

pub(crate) fn cmd_stop(args: &[String]) -> Result<(), String> {
    let mut name = "default".to_string();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--name" => {
                i += 1;
                name = args.get(i).ok_or("Missing value for --name")?.clone();
            }
            other => return Err(format!("Unknown stop flag: {other}")),
        }
        i += 1;
    }

    match stop_session(&name) {
        Ok(data) => {
            println!("{}", serde_json::to_string_pretty(&data).unwrap());
            Ok(())
        }
        Err(e) => Err(format!("Cleaned up session {name:?}, stop warning: {e}")),
    }
}

pub(crate) fn cmd_list() -> Result<(), String> {
    let active = list_active_sessions();
    let redacted = redact_tokens(serde_json::to_value(&active).unwrap());
    println!("{}", serde_json::to_string_pretty(&redacted).unwrap());
    Ok(())
}

pub(crate) fn cmd_doctor(args: &[String]) -> Result<(), String> {
    let mut binary: Option<PathBuf> = None;
    let mut as_json = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--binary" => {
                i += 1;
                binary = Some(PathBuf::from(args.get(i).ok_or("Missing value for --binary")?));
            }
            "--json" => as_json = true,
            "--help" | "-h" => {
                println!("USAGE: tul-ctl doctor [--binary <path>] [--json]");
                return Ok(());
            }
            other => return Err(format!("Unknown doctor flag: {other}")),
        }
        i += 1;
    }

    let sessions_dir = libdevtuls::sessions_dir();
    let targets_dir = libdevtuls::targets_dir();
    let lldb_dap = discover_lldb_dap();
    let developer_dir = env::var("DEVELOPER_DIR").ok();

    let rust_analyzer_ok = Command::new("rust-analyzer")
        .arg("--version")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .is_ok_and(|o| o.status.success());

    let binary_check = binary.as_ref().map(|p| {
        let exists = p.is_file();
        let dsym = p.with_extension("dSYM");
        let has_dsym = dsym.exists() || p.parent().is_some_and(|dir| dir.join(format!("{}.dSYM", p.file_name().and_then(|n| n.to_str()).unwrap_or(""))).exists());
        serde_json::json!({
            "path": p.display().to_string(),
            "exists": exists,
            "has_dsym": has_dsym,
        })
    });

    let report = serde_json::json!({
        "sessions_dir": sessions_dir.display().to_string(),
        "targets_dir": targets_dir.display().to_string(),
        "lldb_dap": lldb_dap.as_ref().map(|p| p.display().to_string()),
        "developer_dir": developer_dir,
        "rust_analyzer_ok": rust_analyzer_ok,
        "binary": binary_check,
    });

    if as_json {
        println!("{}", serde_json::to_string_pretty(&report).unwrap());
    } else {
        println!("tul-ctl doctor:");
        println!("  sessions_dir : {}", sessions_dir.display());
        println!("  targets_dir  : {}", targets_dir.display());
        println!(
            "  lldb-dap     : {}",
            lldb_dap
                .as_ref()
                .map(|p| format!("✓ {}", p.display()))
                .unwrap_or_else(|| "✗ not found".to_string())
        );
        println!(
            "  DEVELOPER_DIR: {}",
            developer_dir.as_deref().unwrap_or("(unset)")
        );
        println!(
            "  rust-analyzer: {}",
            if rust_analyzer_ok {
                "✓ ok"
            } else {
                "✗ unavailable (run: rustup component add rust-analyzer)"
            }
        );
        if let Some(ref b) = binary_check {
            println!("  binary       : {}", b);
        }
    }
    Ok(())
}


pub(crate) fn cmd_layout(args: &[String]) -> Result<(), String> {
    let (name, win, rest) = parse_common_flags(args)?;
    let mut tree_mode = false;
    let mut render_tree_mode = false;
    let mut compact_mode = false;
    let mut scope_id = None::<String>;
    let mut filter = None::<String>;
    let mut out = None::<PathBuf>;

    let mut i = 0;
    while i < rest.len() {
        match rest[i].as_str() {
            "--tree" => tree_mode = true,
            "--render-tree" => render_tree_mode = true,
            "--compact" => compact_mode = true,
            "--scope" => {
                i += 1;
                scope_id = Some(rest.get(i).ok_or("Missing value for --scope")?.clone());
            }
            "--filter" => {
                i += 1;
                filter = Some(rest.get(i).ok_or("Missing value for --filter")?.to_lowercase());
            }
            "--out" => {
                i += 1;
                out = Some(PathBuf::from(rest.get(i).ok_or("Missing value for --out")?));
            }
            other => return Err(format!("Unknown layout flag: {other}")),
        }
        i += 1;
    }

    let mut snap = fetch_snapshot(&name, win)?;
    if let Some(ref sid) = scope_id {
        snap = scope_snapshot(&snap, sid)?;
    }
    if let Some(ref needle) = filter {
        snap.elements.retain(|el| {
            el.id.to_lowercase().contains(needle)
                || el
                    .role
                    .as_deref()
                    .is_some_and(|r| r.to_lowercase().contains(needle))
                || el
                    .text
                    .as_deref()
                    .is_some_and(|t| t.to_lowercase().contains(needle))
                || el
                    .label
                    .as_deref()
                    .is_some_and(|l| l.to_lowercase().contains(needle))
        });
    }

    if compact_mode {
        let summary = format_geometry_summary(&snap);
        if let Some(ref path) = out {
            if let Some(parent) = path.parent()
                && !parent.as_os_str().is_empty()
            {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            fs::write(path, summary.as_bytes()).map_err(|e| e.to_string())?;
            println!(
                "{}",
                serde_json::json!({ "out": path.display().to_string(), "bytes": summary.len() })
            );
        } else {
            print!("{summary}");
        }
        Ok(())
    } else if render_tree_mode {
        let render_tree = build_render_tree(&snap);
        let payload = serde_json::json!({
            "window": snap.window,
            "root_count": render_tree.len(),
            "render_tree": render_tree,
        });
        write_or_print_json(&payload, out.as_deref())
    } else if tree_mode {
        let tree = build_layout_tree(&snap);
        let payload = serde_json::json!({
            "window": snap.window,
            "element_count": snap.elements.len(),
            "tree": tree,
        });
        write_or_print_json(&payload, out.as_deref())
    } else {
        write_or_print_json(&snap, out.as_deref())
    }
}

fn fetch_screenshot_png(name: &str, win: usize) -> Result<Vec<u8>, String> {
    let AgentResponse::Screenshot { png_base64, .. } = broker_rpc(
        name,
        AgentRequest::Screenshot {
            window_index: Some(win),
        },
    )?
    else {
        return Err("Unexpected screenshot response".to_string());
    };
    BASE64
        .decode(png_base64)
        .map_err(|e| format!("Invalid PNG base64: {e}"))
}

pub(crate) fn fetch_contrast_issues(
    name: &str,
    win: usize,
    snap: &UiSnapshot,
) -> Result<Vec<libdevtuls::AuditIssue>, String> {
    let png_bytes = fetch_screenshot_png(name, win)?;
    audit_contrast_from_png(&png_bytes, snap)
}

#[derive(Clone, Copy)]
enum FailOnSeverity {
    Error,
    Warning,
}

impl FailOnSeverity {
    fn parse(raw: &str) -> Result<Self, String> {
        match raw.to_ascii_lowercase().as_str() {
            "error" | "errors" => Ok(Self::Error),
            "warning" | "warnings" | "warn" => Ok(Self::Warning),
            other => Err(format!(
                "Invalid --fail-on value {other:?}; expected `error` or `warning`"
            )),
        }
    }

    fn matches(self, sev: AuditSeverity) -> bool {
        match self {
            Self::Error => matches!(sev, AuditSeverity::Error),
            Self::Warning => matches!(sev, AuditSeverity::Error | AuditSeverity::Warning),
        }
    }
}

fn check_audit_fail_on(
    report: &LayoutAuditReport,
    contrast_issues: Option<&[libdevtuls::AuditIssue]>,
    threshold: Option<FailOnSeverity>,
) -> Result<(), String> {
    let Some(thresh) = threshold else {
        return Ok(());
    };
    let layout_failing = report
        .issues
        .iter()
        .filter(|i| thresh.matches(i.severity))
        .count();
    let contrast_failing = contrast_issues
        .unwrap_or(&[])
        .iter()
        .filter(|i| thresh.matches(i.severity))
        .count();
    let failing = layout_failing + contrast_failing;
    if failing > 0 {
        Err(format!(
            "Audit failed threshold check with {failing} matching issue(s)"
        ))
    } else {
        Ok(())
    }
}

pub(crate) struct ViewportRestoreGuard<'a> {
    pub(crate) name: &'a str,
    pub(crate) win: usize,
    pub(crate) orig_w: f32,
    pub(crate) orig_h: f32,
}

impl Drop for ViewportRestoreGuard<'_> {
    fn drop(&mut self) {
        let _ = broker_rpc(
            self.name,
            AgentRequest::ResizeWindow {
                window_index: Some(self.win),
                width: self.orig_w,
                height: self.orig_h,
            },
        );
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AuditFormat {
    Json,
    Sarif,
    Junit,
}

impl AuditFormat {
    fn parse(raw: &str) -> Result<Self, String> {
        match raw.to_ascii_lowercase().as_str() {
            "json" => Ok(Self::Json),
            "sarif" => Ok(Self::Sarif),
            "junit" | "xml" => Ok(Self::Junit),
            other => Err(format!(
                "Invalid --format value {other:?}; expected `json`, `sarif`, or `junit`"
            )),
        }
    }
}

pub(crate) fn write_or_print_text(text: &str, out: Option<&Path>) -> Result<(), String> {
    if let Some(path) = out {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        fs::write(path, text).map_err(|e| format!("Failed to write {}: {e}", path.display()))?;
    } else {
        println!("{text}");
    }
    Ok(())
}

fn sarif_level(sev: AuditSeverity) -> &'static str {
    match sev {
        AuditSeverity::Error => "error",
        AuditSeverity::Warning => "warning",
        AuditSeverity::Info => "note",
    }
}

pub(crate) fn format_audit_sarif(
    entries: &[(&str, &LayoutAuditReport, Option<&[libdevtuls::AuditIssue]>)],
) -> serde_json::Value {
    let mut seen_rules = std::collections::BTreeSet::<String>::new();
    let mut results = Vec::new();

    for (viewport, report, contrast_issues) in entries {
        for issue in report
            .issues
            .iter()
            .chain(contrast_issues.unwrap_or(&[]).iter())
        {
            seen_rules.insert(issue.kind.clone());
            let msg = if viewport.is_empty() {
                issue.message.clone()
            } else {
                format!("[{viewport}] {}", issue.message)
            };
            let mut result = serde_json::json!({
                "ruleId": issue.kind,
                "level": sarif_level(issue.severity),
                "message": { "text": msg },
            });
            if !issue.element_ids.is_empty() {
                let logical: Vec<_> = issue
                    .element_ids
                    .iter()
                    .map(|id| {
                        serde_json::json!({
                            "fullyQualifiedName": id,
                            "kind": "ui-element",
                        })
                    })
                    .collect();
                result["locations"] = serde_json::json!([{
                    "logicalLocations": logical,
                }]);
            }
            let mut props = serde_json::Map::new();
            if !viewport.is_empty() {
                props.insert("viewport".into(), serde_json::Value::String((*viewport).into()));
            }
            if !issue.element_ids.is_empty() {
                props.insert(
                    "element_ids".into(),
                    serde_json::to_value(&issue.element_ids).unwrap_or_default(),
                );
            }
            if let Some(bounds) = issue.bounds {
                props.insert(
                    "bounds".into(),
                    serde_json::to_value(bounds).unwrap_or_default(),
                );
            }
            if !props.is_empty() {
                result["properties"] = serde_json::Value::Object(props);
            }
            results.push(result);
        }
    }

    let rules: Vec<_> = seen_rules
        .into_iter()
        .map(|id| {
            serde_json::json!({
                "id": id,
                "shortDescription": { "text": id },
            })
        })
        .collect();

    serde_json::json!({
        "$schema": "https://json.schemastore.org/sarif-2.1.0.json",
        "version": "2.1.0",
        "runs": [{
            "tool": {
                "driver": {
                    "name": "tul-ctl audit",
                    "version": env!("CARGO_PKG_VERSION"),
                    "rules": rules,
                }
            },
            "results": results,
        }]
    })
}

pub(crate) fn xml_escape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            other => out.push(other),
        }
    }
    out
}

fn format_audit_junit(
    entries: &[(&str, &LayoutAuditReport, Option<&[libdevtuls::AuditIssue]>)],
) -> String {
    let mut total_tests = 0usize;
    let mut total_failures = 0usize;
    let mut suites_xml = String::new();

    for (viewport, report, contrast_issues) in entries {
        let suite_name = if viewport.is_empty() {
            "tul-ctl.audit".to_string()
        } else {
            format!("tul-ctl.audit.{viewport}")
        };
        let issues: Vec<&libdevtuls::AuditIssue> = report
            .issues
            .iter()
            .chain(contrast_issues.unwrap_or(&[]).iter())
            .collect();

        if issues.is_empty() {
            total_tests += 1;
            suites_xml.push_str(&format!(
                "  <testsuite name=\"{}\" tests=\"1\" failures=\"0\" errors=\"0\" skipped=\"0\">\n",
                xml_escape(&suite_name)
            ));
            suites_xml.push_str(&format!(
                "    <testcase classname=\"{}\" name=\"layout_and_contrast\"/>\n",
                xml_escape(&suite_name)
            ));
            suites_xml.push_str("  </testsuite>\n");
            continue;
        }

        let suite_tests = issues.len();
        let suite_failures = issues
            .iter()
            .filter(|i| matches!(i.severity, AuditSeverity::Error | AuditSeverity::Warning))
            .count();
        total_tests += suite_tests;
        total_failures += suite_failures;

        suites_xml.push_str(&format!(
            "  <testsuite name=\"{}\" tests=\"{suite_tests}\" failures=\"{suite_failures}\" errors=\"0\" skipped=\"0\">\n",
            xml_escape(&suite_name)
        ));
        for (idx, issue) in issues.iter().enumerate() {
            let elem_label = if issue.element_ids.is_empty() {
                format!("issue_{}", idx + 1)
            } else {
                issue.element_ids.join(",")
            };
            let case_name = format!("{}:{elem_label}", issue.kind);
            suites_xml.push_str(&format!(
                "    <testcase classname=\"{}\" name=\"{}\">\n",
                xml_escape(&suite_name),
                xml_escape(&case_name)
            ));
            let detail = if issue.element_ids.is_empty() {
                issue.message.clone()
            } else {
                format!("{} (elements: {})", issue.message, issue.element_ids.join(", "))
            };
            if matches!(issue.severity, AuditSeverity::Error | AuditSeverity::Warning) {
                suites_xml.push_str(&format!(
                    "      <failure type=\"{}\" message=\"{}\">{}</failure>\n",
                    xml_escape(&issue.kind),
                    xml_escape(&issue.message),
                    xml_escape(&detail)
                ));
            } else {
                suites_xml.push_str(&format!(
                    "      <system-out>{}</system-out>\n",
                    xml_escape(&detail)
                ));
            }
            suites_xml.push_str("    </testcase>\n");
        }
        suites_xml.push_str("  </testsuite>\n");
    }

    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<testsuites tests=\"{total_tests}\" failures=\"{total_failures}\" errors=\"0\">\n{suites_xml}</testsuites>"
    )
}

pub(crate) fn cmd_audit(args: &[String]) -> Result<(), String> {
    let (name, win, rest) = parse_common_flags(args)?;
    let mut out = None::<PathBuf>;
    let mut annotate_out = None::<PathBuf>;
    let mut scope_id = None::<String>;
    let mut fail_on = None::<FailOnSeverity>;
    let mut format = AuditFormat::Json;
    let mut viewports = Vec::<(f32, f32)>::new();
    let mut contrast = false;
    let mut i = 0;
    while i < rest.len() {
        match rest[i].as_str() {
            "--out" => {
                i += 1;
                out = Some(PathBuf::from(rest.get(i).ok_or("Missing value for --out")?));
            }
            "--annotate-out" => {
                i += 1;
                annotate_out = Some(PathBuf::from(
                    rest.get(i).ok_or("Missing value for --annotate-out")?,
                ));
            }
            "--scope" => {
                i += 1;
                scope_id = Some(rest.get(i).ok_or("Missing value for --scope")?.clone());
            }
            "--fail-on" => {
                i += 1;
                fail_on = Some(FailOnSeverity::parse(
                    rest.get(i).ok_or("Missing value for --fail-on")?,
                )?);
            }
            "--format" => {
                i += 1;
                format = AuditFormat::parse(rest.get(i).ok_or("Missing value for --format")?)?;
            }
            "--viewports" => {
                i += 1;
                let list = rest.get(i).ok_or("Missing value for --viewports")?;
                for part in list.split(',') {
                    let trimmed = part.trim();
                    if !trimmed.is_empty() {
                        viewports.push(parse_viewport(trimmed)?);
                    }
                }
            }
            "--contrast" => contrast = true,
            other => return Err(format!("Unknown audit flag: {other}")),
        }
        i += 1;
    }

    if viewports.is_empty() {
        let full_snap = fetch_snapshot(&name, win)?;
        let (scoped_snap, scope_bounds) = if let Some(ref sid) = scope_id {
            let scoped = scope_snapshot(&full_snap, sid)?;
            let bounds = full_snap
                .elements
                .iter()
                .find(|el| el.id == *sid)
                .map(|el| el.bounds);
            (scoped, bounds)
        } else {
            (full_snap, None)
        };
        let report = audit_snapshot(&scoped_snap);

        let need_png = annotate_out.is_some() || contrast;
        let cached_png = if need_png {
            Some(fetch_screenshot_png(&name, win)?)
        } else {
            None
        };

        let annotated_path = if let Some(ref png_out) = annotate_out {
            let raw_png = cached_png.as_deref().expect("cached PNG");
            let pad = if scope_bounds.is_some() { 12.0 } else { 0.0 };
            let (ann_bytes, _, _) = annotate_audit_screenshot(
                raw_png,
                &scoped_snap,
                &report,
                scope_bounds,
                pad,
            )?;
            if let Some(parent) = png_out.parent()
                && !parent.as_os_str().is_empty()
            {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            fs::write(png_out, &ann_bytes)
                .map_err(|e| format!("Failed to write {}: {e}", png_out.display()))?;
            Some(png_out.display().to_string())
        } else {
            None
        };

        let contrast_issues = if contrast {
            let raw_png = cached_png.as_deref().expect("cached PNG");
            Some(audit_contrast_from_png(raw_png, &scoped_snap)?)
        } else {
            None
        };

        match format {
            AuditFormat::Json => {
                if contrast || annotated_path.is_some() {
                    let mut payload = serde_json::json!({
                        "layout": &report,
                    });
                    if let Some(ref ci) = contrast_issues {
                        payload["contrast_issues"] = serde_json::to_value(ci).unwrap();
                    }
                    if let Some(ap) = annotated_path {
                        payload["annotated_out"] = serde_json::Value::String(ap);
                    }
                    write_or_print_json(&payload, out.as_deref())?;
                } else {
                    write_or_print_json(&report, out.as_deref())?;
                }
            }
            AuditFormat::Sarif => {
                let sarif = format_audit_sarif(&[("", &report, contrast_issues.as_deref())]);
                write_or_print_json(&sarif, out.as_deref())?;
            }
            AuditFormat::Junit => {
                let xml = format_audit_junit(&[("", &report, contrast_issues.as_deref())]);
                write_or_print_text(&xml, out.as_deref())?;
            }
        }
        return check_audit_fail_on(&report, contrast_issues.as_deref(), fail_on);
    }

    let orig = fetch_snapshot(&name, win)?;
    let _viewport_guard = ViewportRestoreGuard {
        name: &name,
        win,
        orig_w: orig.window.width,
        orig_h: orig.window.height,
    };
    let mut results = Vec::with_capacity(viewports.len());
    let mut checks: Vec<(LayoutAuditReport, Option<Vec<libdevtuls::AuditIssue>>)> =
        Vec::with_capacity(viewports.len());
    for (vw, vh) in &viewports {
        let _ = broker_rpc(
            &name,
            AgentRequest::ResizeWindow {
                window_index: Some(win),
                width: *vw,
                height: *vh,
            },
        )?;
        let full_snap = fetch_snapshot(&name, win)?;
        let scoped_snap = if let Some(ref sid) = scope_id {
            scope_snapshot(&full_snap, sid)?
        } else {
            full_snap
        };
        let report = audit_snapshot(&scoped_snap);
        let contrast_issues = if contrast {
            Some(fetch_contrast_issues(&name, win, &scoped_snap)?)
        } else {
            None
        };
        results.push(serde_json::json!({
            "viewport": format!("{}x{}", *vw as u32, *vh as u32),
            "layout": &report,
            "contrast_issues": &contrast_issues,
        }));
        checks.push((report, contrast_issues));
    }
    drop(_viewport_guard);
    match format {
        AuditFormat::Json => write_or_print_json(&results, out.as_deref())?,
        AuditFormat::Sarif => {
            let entries: Vec<(String, &LayoutAuditReport, Option<&[libdevtuls::AuditIssue]>)> =
                viewports
                    .iter()
                    .zip(checks.iter())
                    .map(|((vw, vh), (r, ci))| {
                        (format!("{}x{}", *vw as u32, *vh as u32), r, ci.as_deref())
                    })
                    .collect();
            let borrowed: Vec<(&str, &LayoutAuditReport, Option<&[libdevtuls::AuditIssue]>)> =
                entries
                    .iter()
                    .map(|(vp, r, ci)| (vp.as_str(), *r, *ci))
                    .collect();
            let sarif = format_audit_sarif(&borrowed);
            write_or_print_json(&sarif, out.as_deref())?;
        }
        AuditFormat::Junit => {
            let entries: Vec<(String, &LayoutAuditReport, Option<&[libdevtuls::AuditIssue]>)> =
                viewports
                    .iter()
                    .zip(checks.iter())
                    .map(|((vw, vh), (r, ci))| {
                        (format!("{}x{}", *vw as u32, *vh as u32), r, ci.as_deref())
                    })
                    .collect();
            let borrowed: Vec<(&str, &LayoutAuditReport, Option<&[libdevtuls::AuditIssue]>)> =
                entries
                    .iter()
                    .map(|(vp, r, ci)| (vp.as_str(), *r, *ci))
                    .collect();
            let xml = format_audit_junit(&borrowed);
            write_or_print_text(&xml, out.as_deref())?;
        }
    }
    for (r, ci) in &checks {
        check_audit_fail_on(r, ci.as_deref(), fail_on)?;
    }
    Ok(())
}

pub(crate) fn cmd_nesting(args: &[String]) -> Result<(), String> {
    let (name, win, rest) = parse_common_flags(args)?;
    let mut prefix = None::<String>;
    let mut scope_id = None::<String>;
    let mut min_indent = 8.0_f32;
    let mut out = None::<PathBuf>;

    let mut i = 0;
    while i < rest.len() {
        match rest[i].as_str() {
            "--prefix" => {
                i += 1;
                prefix = Some(rest.get(i).ok_or("Missing value for --prefix")?.clone());
            }
            "--scope" => {
                i += 1;
                scope_id = Some(rest.get(i).ok_or("Missing value for --scope")?.clone());
            }
            "--min-indent" => {
                i += 1;
                min_indent = rest
                    .get(i)
                    .ok_or("Missing value for --min-indent")?
                    .parse()
                    .map_err(|_| "Invalid --min-indent")?;
            }
            "--out" => {
                i += 1;
                out = Some(PathBuf::from(rest.get(i).ok_or("Missing value for --out")?));
            }
            other => return Err(format!("Unknown nesting flag: {other}")),
        }
        i += 1;
    }

    let prefix = prefix.ok_or(
        "Usage: tul-ctl nesting [--name default] [--win 0] --prefix <id-prefix> [--scope <id>] [--min-indent 8] [--out <path>]",
    )?;
    let mut snap = fetch_snapshot(&name, win)?;
    if let Some(ref sid) = scope_id {
        snap = scope_snapshot(&snap, sid)?;
    }
    let report = verify_tree_nesting(&snap, &prefix, min_indent);
    write_or_print_json(&report, out.as_deref())?;
    if !report.ok {
        return Err(format!(
            "Tree nesting failed with {} violation(s)",
            report.violations.len()
        ));
    }
    Ok(())
}

pub(crate) fn cmd_invoke_command(args: &[String]) -> Result<(), String> {
    let (name, _win, rest) = parse_common_flags(args)?;
    let mut cmd_name = None::<String>;
    let mut cmd_args = serde_json::json!({});

    let mut i = 0;
    while i < rest.len() {
        match rest[i].as_str() {
            "--args" => {
                i += 1;
                let raw = rest.get(i).ok_or("Missing value for --args")?;
                cmd_args = serde_json::from_str(raw)
                    .map_err(|e| format!("Invalid JSON for --args: {e}"))?;
            }
            flag if flag.starts_with('-') => {
                return Err(format!("Unknown cmd flag: {flag}"));
            }
            pos => {
                if cmd_name.is_none() {
                    cmd_name = Some(pos.to_string());
                } else {
                    return Err(format!("Unexpected positional argument {pos:?}"));
                }
            }
        }
        i += 1;
    }

    match cmd_name {
        None => {
            let resp = broker_rpc(&name, AgentRequest::ListCommands)?;
            println!("{}", serde_json::to_string_pretty(&resp).unwrap());
            Ok(())
        }
        Some(cname) => {
            let resp = broker_rpc(
                &name,
                AgentRequest::InvokeCommand {
                    name: cname,
                    args: cmd_args,
                },
            )?;
            println!("{}", serde_json::to_string_pretty(&resp).unwrap());
            Ok(())
        }
    }
}

pub(crate) fn cmd_reload_plugin(args: &[String]) -> Result<(), String> {
    let (name, _win, rest) = parse_common_flags(args)?;
    let mut plugin_id = None::<String>;
    let mut reset_state = false;

    let mut i = 0;
    while i < rest.len() {
        match rest[i].as_str() {
            "--reset-state" => reset_state = true,
            "--id" => {
                i += 1;
                plugin_id = Some(rest.get(i).ok_or("Missing value for --id")?.clone());
            }
            flag if flag.starts_with('-') => {
                return Err(format!("Unknown reload-plugin flag: {flag}"));
            }
            pos => {
                if plugin_id.is_none() {
                    plugin_id = Some(pos.to_string());
                } else {
                    return Err(format!("Unexpected positional argument {pos:?}"));
                }
            }
        }
        i += 1;
    }

    let resp = broker_rpc(
        &name,
        AgentRequest::InvokeCommand {
            name: "plugins.reload".to_string(),
            args: serde_json::json!({
                "plugin_id": plugin_id,
                "reset_state": reset_state,
            }),
        },
    )?;
    println!("{}", serde_json::to_string_pretty(&resp).unwrap());
    Ok(())
}

fn expand_probe_vars(
    session: &DebugSession,
    vars: &mut [DebugVariable],
    depth_left: usize,
    budget: &mut usize,
) {
    if depth_left == 0 || *budget == 0 {
        return;
    }
    for v in vars {
        if *budget == 0 {
            break;
        }
        if v.variables_reference > 0 {
            *budget -= 1;
            if let Ok(mut children) = session.variables(v.variables_reference) {
                expand_probe_vars(session, &mut children, depth_left - 1, budget);
                v.children = children;
                v.children_loaded = true;
                v.expanded = true;
            }
        }
    }
}

pub(crate) fn cmd_dap_probe(args: &[String]) -> Result<(), String> {
    let mut program = None::<PathBuf>;
    let mut attach_pid = None::<u32>;
    let mut bps_raw = Vec::<String>::new();
    let mut stop_on_entry = false;
    let mut depth = 3usize;
    let mut prog_args = Vec::<String>::new();
    let mut cwd = None::<PathBuf>;
    let mut timeout_ms = 15_000u64;
    let mut out = None::<PathBuf>;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--pid" => {
                i += 1;
                attach_pid = Some(
                    args.get(i)
                        .ok_or("Missing value for --pid")?
                        .parse::<u32>()
                        .map_err(|_| "Invalid --pid")?,
                );
            }
            "--bp" => {
                i += 1;
                bps_raw.push(args.get(i).ok_or("Missing value for --bp")?.clone());
            }
            "--stop-on-entry" => stop_on_entry = true,
            "--depth" => {
                i += 1;
                depth = args
                    .get(i)
                    .ok_or("Missing value for --depth")?
                    .parse::<usize>()
                    .map_err(|_| "Invalid --depth")?
                    .min(8);
            }
            "--arg" => {
                i += 1;
                prog_args.push(args.get(i).ok_or("Missing value for --arg")?.clone());
            }
            "--cwd" => {
                i += 1;
                cwd = Some(PathBuf::from(args.get(i).ok_or("Missing value for --cwd")?));
            }
            "--timeout-ms" => {
                i += 1;
                timeout_ms = args
                    .get(i)
                    .ok_or("Missing value for --timeout-ms")?
                    .parse()
                    .map_err(|_| "Invalid --timeout-ms")?;
            }
            "--out" => {
                i += 1;
                out = Some(PathBuf::from(args.get(i).ok_or("Missing value for --out")?));
            }
            flag if flag.starts_with('-') => {
                return Err(format!("Unknown dap-probe flag: {flag}"));
            }
            pos => {
                if program.is_none() {
                    program = Some(PathBuf::from(pos));
                } else {
                    prog_args.push(pos.to_string());
                }
            }
        }
        i += 1;
    }

    if program.is_none() && attach_pid.is_none() {
        return Err(
            "Usage: tul-ctl dap-probe (<binary> | --pid <pid>) [--bp <file:line>]... [--stop-on-entry] [--depth 3] [--arg <v>]... [--cwd <dir>] [--timeout-ms 15000] [--out <path.json>]".to_string(),
        );
    }
    let adapter_path = discover_lldb_dap().ok_or_else(|| {
        "Could not find lldb-dap / lldb-vscode / codelldb on system".to_string()
    })?;
    let cwd_dir = cwd.unwrap_or_else(|| env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let project_root = cwd_dir.clone();

    let mut bps_map: HashMap<PathBuf, Vec<Breakpoint>> = HashMap::new();
    let mut next_bp_id = 1u64;
    for spec in bps_raw {
        let (file_str, line_str) = spec
            .rsplit_once(':')
            .ok_or_else(|| format!("Invalid --bp {spec:?}; expected <file:line>"))?;
        let line: u32 = line_str
            .parse()
            .map_err(|_| format!("Invalid breakpoint line in {spec:?}"))?;
        let p = Path::new(file_str);
        let canon = fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        bps_map.entry(canon.clone()).or_default().push(Breakpoint {
            id: next_bp_id,
            path: canon,
            line,
            enabled: true,
            condition: None,
            verified: false,
            message: None,
        });
        next_bp_id += 1;
    }

    let session = if let Some(pid) = attach_pid {
        DebugSession::attach(&adapter_path, pid, &cwd_dir, &project_root, &bps_map)?
    } else {
        DebugSession::launch(
            &adapter_path,
            program.as_ref().expect("program checked"),
            &prog_args,
            &cwd_dir,
            &project_root,
            &bps_map,
            stop_on_entry,
            &[],
        )?
    };

    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    let mut stopped_info: Option<(i64, String)> = None;
    let mut exit_info: Option<String> = None;
    let wait_for_bp = attach_pid.is_some() && !bps_map.is_empty();

    while Instant::now() < deadline && stopped_info.is_none() && exit_info.is_none() {
        for ev in session.drain_events() {
            match ev {
                DebugEvent::Stopped { thread_id, reason } => {
                    if wait_for_bp && reason != "breakpoint" {
                        let _ = session.continue_exec(thread_id);
                    } else {
                        stopped_info = Some((thread_id, reason));
                        break;
                    }
                }
                DebugEvent::Exited { exit_code } => {
                    exit_info = Some(format!("exited ({})", exit_code.unwrap_or(0)));
                }
                DebugEvent::Terminated => {
                    if exit_info.is_none() {
                        exit_info = Some("terminated".to_string());
                    }
                }
                _ => {}
            }
        }
        if stopped_info.is_none() && exit_info.is_none() {
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    let result = if let Some((tid, reason)) = stopped_info {
        let threads = session.threads().unwrap_or_default();
        let max_thread_name_len = threads
            .iter()
            .map(|t| t.name.chars().count())
            .max()
            .unwrap_or(0);
        let frames = session.stack_trace(tid).unwrap_or_default();
        let best_idx = frames
            .iter()
            .position(|f| !f.is_library && f.source_path.is_some())
            .or_else(|| if frames.is_empty() { None } else { Some(0) });
        let mut scopes = if let Some(idx) = best_idx {
            session.scopes(frames[idx].id).unwrap_or_default()
        } else {
            Vec::new()
        };
        let mut budget = 500usize;
        for sc in &mut scopes {
            expand_probe_vars(&session, &mut sc.variables, depth, &mut budget);
        }
        let payload = serde_json::json!({
            "adapter": adapter_path.display().to_string(),
            "program": program.as_ref().map(|p| p.display().to_string()),
            "pid": attach_pid,
            "stopped": { "thread_id": tid, "reason": reason },
            "max_thread_name_len": max_thread_name_len,
            "threads": threads,
            "frames": frames,
            "selected_frame_idx": best_idx,
            "scopes": scopes,
            "dap_trace": session.dap_trace(),
        });
        write_or_print_json(&payload, out.as_deref())
    } else if let Some(status) = exit_info {
        Err(format!("Target ended before stopping at breakpoint: {status}"))
    } else {
        Err(format!(
            "Timed out after {timeout_ms}ms waiting for breakpoint/stop event"
        ))
    };

    session.disconnect();
    result
}

pub(crate) fn cmd_state(args: &[String]) -> Result<(), String> {
    let (name, _win, rest) = parse_common_flags(args)?;
    match rest.as_slice() {
        [] => {
            let resp = broker_rpc(&name, AgentRequest::ListStates)?;
            println!("{}", serde_json::to_string_pretty(&resp).unwrap());
            Ok(())
        }
        [state_name] => {
            let resp = broker_rpc(
                &name,
                AgentRequest::GetState {
                    name: state_name.clone(),
                },
            )?;
            println!("{}", serde_json::to_string_pretty(&resp).unwrap());
            Ok(())
        }
        _ => Err("Usage: tul-ctl state [--name default] [<state_name>]".to_string()),
    }
}

pub(crate) fn cmd_focus(args: &[String]) -> Result<(), String> {
    let (name, win, rest) = parse_common_flags(args)?;
    if !rest.is_empty() {
        return Err(format!("Unknown focus flags: {rest:?}"));
    }
    let resp = broker_rpc(
        &name,
        AgentRequest::GetFocusInfo {
            window_index: Some(win),
        },
    )?;
    println!("{}", serde_json::to_string_pretty(&resp).unwrap());
    Ok(())
}

pub(crate) fn cmd_paint_flash(args: &[String]) -> Result<(), String> {
    let (name, _win, rest) = parse_common_flags(args)?;
    let flag = rest
        .first()
        .ok_or("Usage: tul-ctl paint-flash [--name default] <on|off>")?;
    let enabled = match flag.to_lowercase().as_str() {
        "on" | "true" | "1" => true,
        "off" | "false" | "0" => false,
        other => return Err(format!("Expected on|off, got {other:?}")),
    };
    let resp = broker_rpc(&name, AgentRequest::SetPaintFlashing { enabled })?;
    println!("{}", serde_json::to_string_pretty(&resp).unwrap());
    Ok(())
}

pub(crate) fn cmd_diff(args: &[String]) -> Result<(), String> {
    let mut positional = Vec::<String>::new();
    let mut out_png = None::<PathBuf>;
    let mut threshold = 8u8;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out" => {
                i += 1;
                out_png = Some(PathBuf::from(args.get(i).ok_or("Missing --out")?));
            }
            "--threshold" => {
                i += 1;
                threshold = args
                    .get(i)
                    .ok_or("Missing --threshold")?
                    .parse()
                    .map_err(|_| "Invalid --threshold")?;
            }
            other if other.starts_with('-') => {
                return Err(format!("Unknown diff flag: {other}"));
            }
            pos => positional.push(pos.to_string()),
        }
        i += 1;
    }
    if positional.len() != 2 {
        return Err(
            "Usage: tul-ctl diff <baseline.png> <current.png> [--out <diff.png>] [--threshold 8]"
                .to_string(),
        );
    }
    let base_bytes = fs::read(&positional[0])
        .map_err(|e| format!("Failed to read baseline {}: {e}", positional[0]))?;
    let curr_bytes = fs::read(&positional[1])
        .map_err(|e| format!("Failed to read current {}: {e}", positional[1]))?;
    let report = diff_screenshots_png(&base_bytes, &curr_bytes, threshold)?;
    if let Some(ref path) = out_png {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        fs::write(path, &report.diff_png)
            .map_err(|e| format!("Failed to write {}: {e}", path.display()))?;
    }
    println!("{}", serde_json::to_string_pretty(&report).unwrap());
    Ok(())
}

pub(crate) fn cmd_layout_diff(args: &[String]) -> Result<(), String> {
    let mut positional = Vec::<String>::new();
    let mut tolerance = 1.0_f32;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--tolerance" => {
                i += 1;
                tolerance = args
                    .get(i)
                    .ok_or("Missing --tolerance")?
                    .parse()
                    .map_err(|_| "Invalid --tolerance")?;
            }
            other if other.starts_with('-') => {
                return Err(format!("Unknown layout-diff flag: {other}"));
            }
            pos => positional.push(pos.to_string()),
        }
        i += 1;
    }
    if positional.len() != 2 {
        return Err(
            "Usage: tul-ctl layout-diff <baseline.json> <current.json> [--tolerance 1.0]"
                .to_string(),
        );
    }
    let base_raw = fs::read_to_string(&positional[0])
        .map_err(|e| format!("Failed to read {}: {e}", positional[0]))?;
    let curr_raw = fs::read_to_string(&positional[1])
        .map_err(|e| format!("Failed to read {}: {e}", positional[1]))?;
    let base: UiSnapshot = serde_json::from_str(&base_raw)
        .map_err(|e| format!("Invalid baseline UiSnapshot JSON: {e}"))?;
    let curr: UiSnapshot = serde_json::from_str(&curr_raw)
        .map_err(|e| format!("Invalid current UiSnapshot JSON: {e}"))?;
    let report = diff_layouts(&base, &curr, tolerance);
    println!("{}", serde_json::to_string_pretty(&report).unwrap());
    Ok(())
}


pub(crate) fn cmd_shot(args: &[String]) -> Result<(), String> {
    let (name, win, rest) = parse_common_flags(args)?;
    let ParsedTarget {
        query, leftover, ..
    } = parse_locator_target(&rest)?;
    let mut pad = 0.0_f32;
    let mut annotate = false;
    let mut out = None::<PathBuf>;

    let mut i = 0;
    while i < leftover.len() {
        match leftover[i].as_str() {
            "--pad" => {
                i += 1;
                pad = leftover
                    .get(i)
                    .ok_or("Missing value for --pad")?
                    .parse()
                    .map_err(|_| "Invalid --pad value")?;
            }
            "--annotate" => annotate = true,
            "--out" => {
                i += 1;
                out = Some(PathBuf::from(
                    leftover.get(i).ok_or("Missing value for --out")?,
                ));
            }
            other => return Err(format!("Unknown shot flag: {other}")),
        }
        i += 1;
    }

    let out = out.ok_or("Missing required --out <path.png> for shot")?;
    let snap = fetch_snapshot(&name, win)?;

    let target_el = if let Some(q) = query {
        match broker_rpc(
            &name,
            AgentRequest::Query {
                window_index: Some(win),
                query: q.clone(),
            },
        )? {
            AgentResponse::Matches(mut matches) => {
                if matches.is_empty() {
                    return Err(format!("No element matched locator {q:?}"));
                }
                Some(matches.remove(0))
            }
            other => return Err(format!("Unexpected Query response: {other:?}")),
        }
    } else {
        None
    };

    let (png_w, png_h, b64) = match broker_rpc(
        &name,
        AgentRequest::Screenshot {
            window_index: Some(win),
        },
    )? {
        AgentResponse::Screenshot {
            width,
            height,
            png_base64,
        } => (width, height, png_base64),
        other => return Err(format!("Unexpected Screenshot response: {other:?}")),
    };

    let raw_png = BASE64
        .decode(b64.as_bytes())
        .map_err(|e| format!("Invalid PNG base64: {e}"))?;

    let (final_png, out_w, out_h, target_rect) = if let Some(ref el) = target_el {
        let extra_rects: Vec<RectDto> = if annotate {
            audit_snapshot(&snap)
                .issues
                .into_iter()
                .filter_map(|iss| iss.bounds)
                .filter(|b| {
                    b.x >= el.bounds.x - 4.0
                        && b.y >= el.bounds.y - 4.0
                        && b.x + b.width <= el.bounds.x + el.bounds.width + 4.0
                        && b.y + b.height <= el.bounds.y + el.bounds.height + 4.0
                })
                .collect()
        } else {
            Vec::new()
        };
        let (cropped, cw, ch) = crop_node_screenshot(
            &raw_png,
            &snap.window,
            el.bounds,
            pad,
            annotate,
            &extra_rects,
        )?;
        (cropped, cw, ch, Some(el.bounds))
    } else {
        (raw_png, png_w, png_h, None)
    };

    if let Some(parent) = out.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(&out, &final_png).map_err(|e| format!("Failed to write {}: {e}", out.display()))?;

    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({
            "out": out.display().to_string(),
            "width": out_w,
            "height": out_h,
            "window": snap.window,
            "target_bounds": target_rect,
        }))
        .unwrap()
    );
    Ok(())
}

pub(crate) fn cmd_click(args: &[String]) -> Result<(), String> {
    let (name, win, rest) = parse_common_flags(args)?;
    let ParsedTarget {
        query,
        point,
        leftover,
    } = parse_locator_target(&rest)?;
    let mut click_count = 1usize;
    let mut button = MouseButtonDto::Left;

    let mut i = 0;
    while i < leftover.len() {
        match leftover[i].as_str() {
            "--double" => click_count = 2,
            "--right" => button = MouseButtonDto::Right,
            other => return Err(format!("Unknown click flag: {other}")),
        }
        i += 1;
    }

    if query.is_none() && point.is_none() {
        return Err("Provide --id, --text, or --point x,y for click".to_string());
    }

    let resp = broker_rpc(
        &name,
        AgentRequest::Click {
            window_index: Some(win),
            query,
            point,
            button,
            click_count,
            modifiers: ModifiersDto::default(),
        },
    )?;
    println!("{}", serde_json::to_string_pretty(&resp).unwrap());
    Ok(())
}

pub(crate) fn cmd_hover(args: &[String]) -> Result<(), String> {
    let (name, win, rest) = parse_common_flags(args)?;
    let ParsedTarget {
        query,
        point,
        leftover,
    } = parse_locator_target(&rest)?;
    if !leftover.is_empty() {
        return Err(format!("Unknown hover flags: {:?}", leftover));
    }
    if query.is_none() && point.is_none() {
        return Err("Provide --id, --text, or --point x,y for hover".to_string());
    }
    let resp = broker_rpc(
        &name,
        AgentRequest::Hover {
            window_index: Some(win),
            query,
            point,
        },
    )?;
    println!("{}", serde_json::to_string_pretty(&resp).unwrap());
    Ok(())
}

pub(crate) fn cmd_fill(args: &[String]) -> Result<(), String> {
    let (name, win, rest) = parse_common_flags(args)?;
    let ParsedTarget {
        query, leftover, ..
    } = parse_locator_target(&rest)?;
    let query = query.ok_or("Provide --id or --text for fill")?;
    let value = leftover
        .first()
        .ok_or("Provide value argument for fill")?
        .clone();
    let resp = broker_rpc(
        &name,
        AgentRequest::Fill {
            window_index: Some(win),
            query,
            value,
        },
    )?;
    println!("{}", serde_json::to_string_pretty(&resp).unwrap());
    Ok(())
}

pub(crate) fn cmd_press(args: &[String]) -> Result<(), String> {
    let (name, win, rest) = parse_common_flags(args)?;
    let key = rest
        .first()
        .ok_or("Usage: tul-ctl press [--name default] <key>")?
        .clone();
    let resp = broker_rpc(
        &name,
        AgentRequest::Press {
            window_index: Some(win),
            key,
        },
    )?;
    println!("{}", serde_json::to_string_pretty(&resp).unwrap());
    Ok(())
}

pub(crate) fn cmd_scroll(args: &[String]) -> Result<(), String> {
    let (name, win, rest) = parse_common_flags(args)?;
    let ParsedTarget {
        query,
        point,
        leftover,
    } = parse_locator_target(&rest)?;
    let mut dx = 0.0_f32;
    let mut dy = 0.0_f32;
    let mut i = 0;
    while i < leftover.len() {
        match leftover[i].as_str() {
            "--dx" => {
                i += 1;
                dx = leftover
                    .get(i)
                    .ok_or("Missing --dx")?
                    .parse()
                    .map_err(|_| "Invalid --dx")?;
            }
            "--dy" => {
                i += 1;
                dy = leftover
                    .get(i)
                    .ok_or("Missing --dy")?
                    .parse()
                    .map_err(|_| "Invalid --dy")?;
            }
            other => return Err(format!("Unknown scroll flag: {other}")),
        }
        i += 1;
    }
    if !dx.is_finite() || !dy.is_finite() {
        return Err("--dx and --dy must be finite".to_string());
    }
    if query.is_none() && point.is_none() {
        return Err("Provide --id, --text, or --point x,y for scroll".to_string());
    }
    let resp = broker_rpc(
        &name,
        AgentRequest::Scroll {
            window_index: Some(win),
            query,
            point,
            delta_x: dx,
            delta_y: dy,
        },
    )?;
    println!("{}", serde_json::to_string_pretty(&resp).unwrap());
    Ok(())
}

pub(crate) fn cmd_resize(args: &[String]) -> Result<(), String> {
    let (name, win, rest) = parse_common_flags(args)?;
    if rest.len() != 2 {
        return Err("Usage: tul-ctl resize [--name default] <width> <height>".to_string());
    }
    let width: f32 = rest[0].parse().map_err(|_| "Invalid width")?;
    let height: f32 = rest[1].parse().map_err(|_| "Invalid height")?;
    if !width.is_finite() || !height.is_finite() || width < 100.0 || height < 100.0 {
        return Err("Width and height must be finite and >= 100".to_string());
    }
    let resp = broker_rpc(
        &name,
        AgentRequest::ResizeWindow {
            window_index: Some(win),
            width,
            height,
        },
    )?;
    println!("{}", serde_json::to_string_pretty(&resp).unwrap());
    Ok(())
}

pub(crate) fn cmd_highlight(args: &[String]) -> Result<(), String> {
    let (name, win, rest) = parse_common_flags(args)?;
    let ParsedTarget {
        query, leftover, ..
    } = parse_locator_target(&rest)?;
    let mut label = None::<String>;
    let mut duration_ms = 1200u64;

    let mut i = 0;
    while i < leftover.len() {
        match leftover[i].as_str() {
            "--label" => {
                i += 1;
                label = Some(leftover.get(i).ok_or("Missing --label")?.clone());
            }
            "--ms" => {
                i += 1;
                duration_ms = leftover
                    .get(i)
                    .ok_or("Missing --ms")?
                    .parse()
                    .map_err(|_| "Invalid --ms")?;
            }
            other => return Err(format!("Unknown highlight flag: {other}")),
        }
        i += 1;
    }

    let bounds = if let Some(q) = query {
        match broker_rpc(
            &name,
            AgentRequest::Query {
                window_index: Some(win),
                query: q.clone(),
            },
        )? {
            AgentResponse::Matches(matches) => matches.into_iter().next().map(|m| m.bounds),
            _ => None,
        }
    } else {
        None
    };

    let resp = broker_rpc(
        &name,
        AgentRequest::Highlight {
            window_index: Some(win),
            bounds,
            label,
            duration_ms,
        },
    )?;
    println!("{}", serde_json::to_string_pretty(&resp).unwrap());
    Ok(())
}


pub(crate) fn cmd_eval(args: &[String]) -> Result<(), String> {
    let (name, _win, rest) = parse_common_flags(args)?;
    let mut raw_json = false;
    let mut timeout_ms = None::<u64>;
    let mut reset = false;
    let mut code_parts = Vec::new();

    let mut i = 0;
    let mut end_of_opts = false;
    while i < rest.len() {
        if end_of_opts {
            code_parts.push(rest[i].clone());
            i += 1;
            continue;
        }
        match rest[i].as_str() {
            "--" => end_of_opts = true,
            "--json" | "--raw" => raw_json = true,
            "--reset" => reset = true,
            "--timeout-ms" => {
                i += 1;
                timeout_ms = Some(
                    rest.get(i)
                        .ok_or("Missing --timeout-ms")?
                        .parse()
                        .map_err(|_| "Invalid --timeout-ms")?,
                );
            }
            other => code_parts.push(other.to_string()),
        }
        i += 1;
    }

    if reset {
        broker_repl_reset(&name)?;
        if code_parts.is_empty() {
            println!("{}", serde_json::json!({ "reset": true }));
            return Ok(());
        }
    }

    let code = code_parts.join(" ");
    if code.trim().is_empty() {
        return Err("Usage: tul-ctl eval [--name default] [--json] [--reset] \"<js>\"".to_string());
    }

    let res = broker_eval(&name, &code, timeout_ms)?;
    if raw_json {
        println!("{}", serde_json::to_string_pretty(&res).unwrap());
        if !res.ok {
            std::process::exit(1);
        }
        return Ok(());
    }

    print_repl_result(&res);
    if !res.ok {
        std::process::exit(1);
    }
    Ok(())
}

pub(crate) fn cmd_replay(args: &[String]) -> Result<(), String> {
    let mut trace_path = None::<PathBuf>;
    let mut fault = tul_dap::FaultMode::None;
    let mut out = None::<PathBuf>;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--trace" => {
                i += 1;
                trace_path = Some(PathBuf::from(
                    args.get(i).ok_or("Missing value for --trace")?,
                ));
            }
            "--fault" => {
                i += 1;
                fault = tul_dap::FaultMode::parse(
                    args.get(i).ok_or("Missing value for --fault")?,
                )?;
            }
            "--out" => {
                i += 1;
                out = Some(PathBuf::from(args.get(i).ok_or("Missing value for --out")?));
            }
            other => return Err(format!("Unknown replay flag: {other}")),
        }
        i += 1;
    }
    let trace_path = trace_path.ok_or("Missing required --trace <path.ndjson>")?;
    let raw = fs::read_to_string(&trace_path)
        .map_err(|e| format!("Failed to read {}: {e}", trace_path.display()))?;
    let frames = tul_dap::parse_ndjson_trace(&raw)?;
    let report = tul_dap::replay_frames_with_fault(&frames, fault);
    write_or_print_json(&report, out.as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;
    use libdevtuls::WindowInfo;

    #[test]
    fn redact_tokens_recursively_masks_nested_and_array_tokens() {
        let val = serde_json::json!({
            "name": "s1",
            "token": "secret-1",
            "nested": [{ "token": "secret-2", "ok": true }]
        });
        let out = redact_tokens(val);
        assert_eq!(out["token"], "<redacted>");
        assert_eq!(out["nested"][0]["token"], "<redacted>");
        assert_eq!(out["nested"][0]["ok"], true);
    }

    #[test]
    fn check_audit_fail_on_includes_contrast_issues() {
        let report = LayoutAuditReport {
            window: WindowInfo {
                index: 0,
                window_id: 1,
                origin_x: 0.0,
                origin_y: 0.0,
                width: 800.0,
                height: 600.0,
                is_active: true,
            },
            total_elements: 1,
            visible_elements: 1,
            issue_count: 0,
            overlap_count: 0,
            out_of_bounds_count: 0,
            tiny_target_count: 0,
            overflow_count: 0,
            ancestor_overflow_count: 0,
            missing_label_count: 0,
            text_overlap_count: 0,
            issues: vec![],
        };
        let contrast = vec![libdevtuls::AuditIssue {
            severity: AuditSeverity::Warning,
            kind: "low_contrast".into(),
            message: "contrast 2.1 < 4.5".into(),
            element_ids: vec!["btn".into()],
            bounds: None,
        }];

        assert!(check_audit_fail_on(&report, Some(&contrast), Some(FailOnSeverity::Error)).is_ok());
        assert!(check_audit_fail_on(&report, Some(&contrast), Some(FailOnSeverity::Warning)).is_err());
    }

    #[test]
    fn format_audit_sarif_emits_valid_v210_structure() {
        let report = LayoutAuditReport {
            window: WindowInfo {
                index: 0,
                window_id: 1,
                origin_x: 0.0,
                origin_y: 0.0,
                width: 800.0,
                height: 600.0,
                is_active: true,
            },
            total_elements: 2,
            visible_elements: 2,
            issue_count: 1,
            overlap_count: 1,
            out_of_bounds_count: 0,
            tiny_target_count: 0,
            overflow_count: 0,
            ancestor_overflow_count: 0,
            missing_label_count: 0,
            text_overlap_count: 0,
            issues: vec![libdevtuls::AuditIssue {
                severity: AuditSeverity::Error,
                kind: "overlap".into(),
                message: "Elements overlap".into(),
                element_ids: vec!["btn-a".into(), "btn-b".into()],
                bounds: None,
            }],
        };
        let contrast = vec![libdevtuls::AuditIssue {
            severity: AuditSeverity::Warning,
            kind: "low_contrast".into(),
            message: "Contrast 2.1 < 4.5".into(),
            element_ids: vec!["btn-a".into()],
            bounds: None,
        }];
        let sarif = format_audit_sarif(&[("800x600", &report, Some(&contrast))]);
        assert_eq!(sarif["version"], "2.1.0");
        assert_eq!(sarif["runs"][0]["tool"]["driver"]["name"], "tul-ctl audit");
        let rules = sarif["runs"][0]["tool"]["driver"]["rules"].as_array().unwrap();
        assert_eq!(rules.len(), 2);
        let results = sarif["runs"][0]["results"].as_array().unwrap();
        assert_eq!(results.len(), 2);
        assert_eq!(results[0]["level"], "error");
        assert_eq!(results[1]["level"], "warning");
        assert!(results[0]["message"]["text"].as_str().unwrap().contains("[800x600]"));
    }

    #[test]
    fn format_audit_junit_escapes_xml_and_counts_failures() {
        let report = LayoutAuditReport {
            window: WindowInfo {
                index: 0,
                window_id: 1,
                origin_x: 0.0,
                origin_y: 0.0,
                width: 800.0,
                height: 600.0,
                is_active: true,
            },
            total_elements: 1,
            visible_elements: 1,
            issue_count: 1,
            overlap_count: 0,
            out_of_bounds_count: 0,
            tiny_target_count: 1,
            overflow_count: 0,
            ancestor_overflow_count: 0,
            missing_label_count: 0,
            text_overlap_count: 0,
            issues: vec![libdevtuls::AuditIssue {
                severity: AuditSeverity::Warning,
                kind: "tiny_target".into(),
                message: "Target < 24x24 & hard to click".into(),
                element_ids: vec!["icon\"1".into()],
                bounds: None,
            }],
        };
        let xml = format_audit_junit(&[("", &report, None)]);
        assert!(xml.contains("<testsuites tests=\"1\" failures=\"1\" errors=\"0\">"));
        assert!(xml.contains("Target &lt; 24x24 &amp; hard to click"));
        assert!(xml.contains("icon&quot;1"));
    }
}

