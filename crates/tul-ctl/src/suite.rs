use std::fs;
use std::path::{Path, PathBuf};

use libdevtuls::{
    audit_snapshot, broker_eval, broker_repl_reset, broker_rpc, fetch_snapshot, AgentRequest,
    AuditSeverity,
};
use serde::Serialize;

use crate::commands::{
    fetch_contrast_issues, format_audit_sarif, write_or_print_text, xml_escape,
    ViewportRestoreGuard,
};
use crate::{parse_common_flags, parse_viewport, write_or_print_json};

#[derive(Clone, Debug, Serialize)]
pub struct SuiteScriptResult {
    pub script: String,
    pub ok: bool,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct SuiteReport {
    pub total: usize,
    pub passed: usize,
    pub failed: usize,
    pub results: Vec<SuiteScriptResult>,
}

#[derive(Clone, Debug, Serialize)]
pub struct MatrixCell {
    pub theme: String,
    pub viewport: String,
    pub layout_issues: usize,
    pub contrast_issues: usize,
    pub error_count: usize,
    pub warning_count: usize,
    pub messages: Vec<String>,
}

pub fn discover_suite_scripts(dir: &Path) -> Result<Vec<PathBuf>, String> {
    if !dir.is_dir() {
        return Err(format!("Suite directory does not exist: {}", dir.display()));
    }
    let mut scripts = Vec::new();
    let entries = fs::read_dir(dir).map_err(|e| format!("Failed to read {}: {e}", dir.display()))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file()
            && let Some(ext) = path.extension().and_then(|s| s.to_str())
            && matches!(ext, "js" | "ts")
        {
            scripts.push(path);
        }
    }
    scripts.sort();
    Ok(scripts)
}

pub fn render_failure_bundle_html(
    script_name: &str,
    error: &str,
    audit_summary: Option<&str>,
) -> String {
    let audit_block = match audit_summary {
        Some(summary) => format!(
            "<h2>Layout Audit Summary</h2><pre>{}</pre>",
            xml_escape(summary)
        ),
        None => String::new(),
    };
    format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head><meta charset=\"UTF-8\"><title>E2E Failure: {name}</title>\n<style>body{{font-family:system-ui,sans-serif;background:#0f172a;color:#e2e8f0;padding:24px;}}pre{{background:#1e293b;padding:12px;border-radius:8px;overflow:auto;}}h1{{color:#f87171;}}</style>\n</head>\n<body>\n<h1>E2E Failure: {name}</h1>\n<h2>Error</h2>\n<pre>{err}</pre>\n{audit_block}\n</body>\n</html>\n",
        name = xml_escape(script_name),
        err = xml_escape(error),
    )
}

pub fn render_matrix_html(cells: &[MatrixCell]) -> String {
    let mut rows = String::new();
    for cell in cells {
        let status = if cell.error_count > 0 {
            "<span class=\"pill fail\">FAIL</span>"
        } else if cell.warning_count > 0 {
            "<span class=\"pill warn\">WARN</span>"
        } else {
            "<span class=\"pill pass\">PASS</span>"
        };
        let msgs = if cell.messages.is_empty() {
            "<em>No issues</em>".to_string()
        } else {
            cell.messages
                .iter()
                .map(|m| format!("<div>{}</div>", xml_escape(m)))
                .collect::<Vec<_>>()
                .join("")
        };
        rows.push_str(&format!(
            "<tr><td><code>{}</code></td><td><code>{}</code></td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>\n",
            xml_escape(&cell.theme),
            xml_escape(&cell.viewport),
            status,
            cell.layout_issues,
            cell.contrast_issues,
            msgs
        ));
    }

    format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head><meta charset=\"UTF-8\"><title>tul-ctl Matrix Audit</title>\n<style>body{{font-family:system-ui,sans-serif;background:#0f172a;color:#e2e8f0;padding:24px;}}table{{width:100%;border-collapse:collapse;}}th,td{{border:1px solid #334155;padding:8px 10px;text-align:left;vertical-align:top;}}th{{background:#1e293b;}}.pill{{padding:2px 8px;border-radius:999px;font-size:12px;font-weight:700;}}.pass{{background:#14532d;color:#86efac;}}.warn{{background:#78350f;color:#fde68a;}}.fail{{background:#7f1d1d;color:#fca5a5;}}</style>\n</head>\n<body>\n<h1>tul-ctl Multi-Theme &times; Multi-Viewport Matrix</h1>\n<table><thead><tr><th>Theme</th><th>Viewport</th><th>Status</th><th>Layout</th><th>Contrast</th><th>Details</th></tr></thead><tbody>\n{rows}</tbody></table>\n</body>\n</html>\n"
    )
}

pub(crate) fn cmd_run_suite(args: &[String]) -> Result<(), String> {
    let (name, win, rest) = parse_common_flags(args)?;
    let mut dir = None::<PathBuf>;
    let mut isolate = false;
    let mut bundle_on_fail = None::<PathBuf>;
    let mut out = None::<PathBuf>;

    let mut i = 0;
    while i < rest.len() {
        match rest[i].as_str() {
            "--isolate" => isolate = true,
            "--bundle-on-fail" => {
                i += 1;
                bundle_on_fail = Some(PathBuf::from(
                    rest.get(i).ok_or("Missing value for --bundle-on-fail")?,
                ));
            }
            "--out" => {
                i += 1;
                out = Some(PathBuf::from(rest.get(i).ok_or("Missing value for --out")?));
            }
            arg if arg.starts_with('-') => return Err(format!("Unknown run-suite flag: {arg}")),
            pos if dir.is_none() => dir = Some(PathBuf::from(pos)),
            other => return Err(format!("Unexpected argument: {other}")),
        }
        i += 1;
    }

    let dir = dir.ok_or("Missing suite directory: tul-ctl run-suite <dir>")?;
    let scripts = discover_suite_scripts(&dir)?;
    if scripts.is_empty() {
        return Err(format!("No .js/.ts scripts found in {}", dir.display()));
    }

    let mut results = Vec::with_capacity(scripts.len());
    let mut passed = 0usize;
    let mut failed = 0usize;

    for script in &scripts {
        let script_name = script
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("script")
            .to_string();
        if isolate {
            let _ = broker_repl_reset(&name);
        }
        let code = fs::read_to_string(script)
            .map_err(|e| format!("Failed to read {}: {e}", script.display()))?;
        let outcome = broker_eval(&name, &code, None);
        let (ok, err_msg) = match outcome {
            Ok(res) if res.ok => (true, None),
            Ok(res) => (false, res.error.or(Some("Script returned ok=false".into()))),
            Err(e) => (false, Some(e)),
        };

        if ok {
            passed += 1;
        } else {
            failed += 1;
            if let Some(ref bundle_dir) = bundle_on_fail {
                fs::create_dir_all(bundle_dir).map_err(|e| e.to_string())?;
                let stem = script
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("script");
                let err_text = err_msg.as_deref().unwrap_or("unknown error");
                let audit_summary = fetch_snapshot(&name, win).ok().map(|snap| {
                    let report = audit_snapshot(&snap);
                    let sarif = format_audit_sarif(&[("", &report, None)]);
                    let _ = fs::write(
                        bundle_dir.join(format!("{stem}_audit.sarif")),
                        serde_json::to_string_pretty(&sarif).unwrap_or_default(),
                    );
                    format!("{} issue(s) across {} element(s)", report.issue_count, report.total_elements)
                });
                let html = render_failure_bundle_html(&script_name, err_text, audit_summary.as_deref());
                let _ = fs::write(bundle_dir.join(format!("{stem}_failure.html")), html);
            }
        }
        results.push(SuiteScriptResult {
            script: script_name,
            ok,
            error: err_msg,
        });
    }

    let summary = SuiteReport {
        total: scripts.len(),
        passed,
        failed,
        results,
    };
    write_or_print_json(&summary, out.as_deref())?;
    if failed > 0 {
        Err(format!("Suite failed: {failed}/{} script(s) failed", scripts.len()))
    } else {
        Ok(())
    }
}

pub(crate) fn cmd_matrix(args: &[String]) -> Result<(), String> {
    let (name, win, rest) = parse_common_flags(args)?;
    let mut themes = Vec::<String>::new();
    let mut viewports = Vec::<(f32, f32)>::new();
    let mut contrast = false;
    let mut out = None::<PathBuf>;

    let mut i = 0;
    while i < rest.len() {
        match rest[i].as_str() {
            "--themes" => {
                i += 1;
                let list = rest.get(i).ok_or("Missing value for --themes")?;
                for t in list.split(',') {
                    let trimmed = t.trim();
                    if !trimmed.is_empty() {
                        themes.push(trimmed.to_string());
                    }
                }
            }
            "--viewports" => {
                i += 1;
                let list = rest.get(i).ok_or("Missing value for --viewports")?;
                for vp in list.split(',') {
                    let trimmed = vp.trim();
                    if !trimmed.is_empty() {
                        viewports.push(parse_viewport(trimmed)?);
                    }
                }
            }
            "--contrast" => contrast = true,
            "--out" => {
                i += 1;
                out = Some(PathBuf::from(rest.get(i).ok_or("Missing value for --out")?));
            }
            other => return Err(format!("Unknown matrix flag: {other}")),
        }
        i += 1;
    }

    if themes.is_empty() {
        themes.push("default".to_string());
    }
    if viewports.is_empty() {
        viewports.push((1280.0, 800.0));
        viewports.push((1440.0, 900.0));
    }

    let orig = fetch_snapshot(&name, win)?;
    let _guard = ViewportRestoreGuard {
        name: &name,
        win,
        orig_w: orig.window.width,
        orig_h: orig.window.height,
    };

    let mut cells = Vec::with_capacity(themes.len() * viewports.len());
    for theme in &themes {
        if theme != "default" {
            let _ = broker_rpc(
                &name,
                AgentRequest::InvokeCommand {
                    name: "set_theme".to_string(),
                    args: serde_json::json!({ "theme": theme }),
                },
            );
        }
        for (vw, vh) in &viewports {
            let _ = broker_rpc(
                &name,
                AgentRequest::ResizeWindow {
                    window_index: Some(win),
                    width: *vw,
                    height: *vh,
                },
            )?;
            let snap = fetch_snapshot(&name, win)?;
            let report = audit_snapshot(&snap);
            let ci = if contrast {
                fetch_contrast_issues(&name, win, &snap)?
            } else {
                Vec::new()
            };
            let mut error_count = 0usize;
            let mut warning_count = 0usize;
            let mut messages = Vec::new();
            for issue in report.issues.iter().chain(ci.iter()) {
                match issue.severity {
                    AuditSeverity::Error => error_count += 1,
                    AuditSeverity::Warning => warning_count += 1,
                    AuditSeverity::Info => {}
                }
                messages.push(format!("[{}] {}", issue.kind, issue.message));
            }
            cells.push(MatrixCell {
                theme: theme.clone(),
                viewport: format!("{}x{}", *vw as u32, *vh as u32),
                layout_issues: report.issue_count,
                contrast_issues: ci.len(),
                error_count,
                warning_count,
                messages,
            });
        }
    }
    drop(_guard);

    let wants_html = out
        .as_deref()
        .and_then(|p| p.extension().and_then(|s| s.to_str()))
        .is_some_and(|e| e.eq_ignore_ascii_case("html"));
    if wants_html {
        let html = render_matrix_html(&cells);
        write_or_print_text(&html, out.as_deref())
    } else {
        write_or_print_json(&cells, out.as_deref())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discover_suite_scripts_sorts_js_and_ts_only() {
        let dir = std::env::temp_dir().join(format!("tul-suite-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("02_second.ts"), "").unwrap();
        fs::write(dir.join("01_first.js"), "").unwrap();
        fs::write(dir.join("notes.md"), "").unwrap();

        let scripts = discover_suite_scripts(&dir).unwrap();
        let names: Vec<_> = scripts
            .iter()
            .map(|p| p.file_name().unwrap().to_str().unwrap())
            .collect();
        assert_eq!(names, vec!["01_first.js", "02_second.ts"]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn render_failure_bundle_html_escapes_special_chars() {
        let html = render_failure_bundle_html("01_bad.ts", "err <tag> & \"q\"", Some("ok"));
        assert!(html.contains("01_bad.ts"));
        assert!(html.contains("err &lt;tag&gt; &amp; &quot;q&quot;"));
        assert!(html.contains("Layout Audit Summary"));
    }

    #[test]
    fn render_matrix_html_builds_grid_and_escapes_messages() {
        let cells = vec![
            MatrixCell {
                theme: "orbit".into(),
                viewport: "1280x800".into(),
                layout_issues: 0,
                contrast_issues: 0,
                error_count: 0,
                warning_count: 0,
                messages: vec![],
            },
            MatrixCell {
                theme: "retro".into(),
                viewport: "800x600".into(),
                layout_issues: 1,
                contrast_issues: 0,
                error_count: 1,
                warning_count: 0,
                messages: vec!["[overlap] A & B <clip>".into()],
            },
        ];
        let html = render_matrix_html(&cells);
        assert!(html.contains("orbit"));
        assert!(html.contains("PASS"));
        assert!(html.contains("FAIL"));
        assert!(html.contains("[overlap] A &amp; B &lt;clip&gt;"));
    }
}
