use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub code: &'static str,
    pub severity: &'static str,
    pub file: String,
    pub line: usize,
    pub message: &'static str,
}

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == "target" || name == ".git" || name == "linux-fixes-to-be-merged" || name == "tul-lint" {
            continue;
        }
        if path.is_dir() {
            collect_rs_files(&path, out);
        } else if path.extension().and_then(|s| s.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

pub fn lint_source(rel_path: &str, src: &str) -> Vec<Finding> {
    let mut findings = Vec::new();
    let lines: Vec<&str> = src.lines().collect();
    let mut in_render_fn = false;
    let mut in_test_mod = false;

    for (idx, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with("#[cfg(test)]") {
            in_test_mod = true;
        }
        if in_test_mod {
            continue;
        }
        if trimmed.contains("fn render(") {
            in_render_fn = true;
        } else if trimmed.starts_with("fn ") || trimmed.starts_with("pub fn ") || trimmed.starts_with("impl ") {
            in_render_fn = false;
        }

        // E001: synchronous window.remove_window() inside render() without defer
        if in_render_fn && trimmed.contains("window.remove_window()") {
            let start = idx.saturating_sub(2);
            let ctx = lines[start..=idx].join("\n");
            if !ctx.contains("defer(") {
                findings.push(Finding {
                    code: "E001",
                    severity: "error",
                    file: rel_path.to_string(),
                    line: idx + 1,
                    message: "window.remove_window() called synchronously inside render() without window.defer(...)",
                });
            }
        }

        // E002: stty shelling in tul-ctl
        if rel_path.contains("tul-ctl") && trimmed.contains("Command::new(\"stty\")") {
            findings.push(Finding {
                code: "E002",
                severity: "error",
                file: rel_path.to_string(),
                line: idx + 1,
                message: "Shelling out to stty is forbidden; use native termios/crossterm",
            });
        }

        // W001: std::thread::sleep inside background_executor().spawn
        if trimmed.contains("std::thread::sleep") {
            let start = idx.saturating_sub(15);
            let ctx = lines[start..=idx].join("\n");
            if ctx.contains("background_executor()") {
                findings.push(Finding {
                    code: "W001",
                    severity: "warning",
                    file: rel_path.to_string(),
                    line: idx + 1,
                    message: "std::thread::sleep inside background_executor().spawn blocks shared worker threads; use executor.timer(...).await",
                });
            }
        }

        // W002: .lock().unwrap() in DAP/LSP transport clients
        if (rel_path.ends_with("tul-dap/src/dap.rs") || rel_path.ends_with("lsp/client.rs"))
            && trimmed.contains(".lock().unwrap()")
        {
            findings.push(Finding {
                code: "W002",
                severity: "warning",
                file: rel_path.to_string(),
                line: idx + 1,
                message: "Avoid .lock().unwrap() in DAP/LSP transport; use .lock().unwrap_or_else(|e| e.into_inner())",
            });
        }

        // E003: .test_support() without .id(...) in surrounding chain
        if trimmed.contains(".test_support(") {
            let start = idx.saturating_sub(20);
            let end = (idx + 4).min(lines.len().saturating_sub(1));
            let ctx = lines[start..=end].join("\n");
            let has_id = ctx.contains(".id(")
                || ctx.contains("Button::new(")
                || ctx.contains("swatch_tile(")
                || ctx.contains("icon_button(");
            if !has_id {
                findings.push(Finding {
                    code: "E003",
                    severity: "error",
                    file: rel_path.to_string(),
                    line: idx + 1,
                    message: ".test_support() called without .id(...) in surrounding chain (causes non-unwinding prepaint panic)",
                });
            }
        }

        // W003: blocking std::fs calls inside render()
        if in_render_fn
            && (trimmed.contains("std::fs::read(")
                || trimmed.contains("std::fs::read_to_string(")
                || trimmed.contains("std::fs::write(")
                || trimmed.contains("std::fs::read_dir("))
        {
            findings.push(Finding {
                code: "W003",
                severity: "warning",
                file: rel_path.to_string(),
                line: idx + 1,
                message: "Blocking std::fs I/O inside render() stalls UI frames; move to background task or cached state",
            });
        }
    }

    findings
}

fn collect_tree_files(root: &Path, cur: &Path, out: &mut std::collections::BTreeMap<String, PathBuf>) {
    let Ok(entries) = fs::read_dir(cur) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if matches!(name.as_str(), "target" | ".git" | ".DS_Store" | ".tul-plan") {
            continue;
        }
        if path.is_dir() {
            collect_tree_files(root, &path, out);
        } else if let Ok(rel) = path.strip_prefix(root) {
            out.insert(rel.to_string_lossy().replace('\\', "/"), path);
        }
    }
}

fn extract_cfg_lines(text: &str) -> std::collections::BTreeSet<String> {
    text.lines()
        .map(str::trim)
        .filter(|l| l.contains("#[cfg("))
        .map(ToString::to_string)
        .collect()
}

pub fn build_xcheck_report(baseline: &Path, candidate: &Path) -> Result<String, String> {
    if !baseline.exists() {
        return Err(format!("Baseline path does not exist: {}", baseline.display()));
    }
    if !candidate.exists() {
        return Err(format!("Candidate path does not exist: {}", candidate.display()));
    }
    let mut base_files = std::collections::BTreeMap::new();
    let mut cand_files = std::collections::BTreeMap::new();
    collect_tree_files(baseline, baseline, &mut base_files);
    collect_tree_files(candidate, candidate, &mut cand_files);

    let mut added = Vec::new();
    let mut removed = Vec::new();
    let mut modified = Vec::new();
    let mut cfg_deltas = Vec::new();

    for rel in base_files.keys() {
        if !cand_files.contains_key(rel) {
            removed.push(rel.clone());
        }
    }
    for (rel, cand_path) in &cand_files {
        match base_files.get(rel) {
            None => added.push(rel.clone()),
            Some(base_path) => {
                let b_bytes = fs::read(base_path).unwrap_or_default();
                let c_bytes = fs::read(cand_path).unwrap_or_default();
                if b_bytes != c_bytes {
                    modified.push(rel.clone());
                    if rel.ends_with(".rs") {
                        let b_cfgs = extract_cfg_lines(&String::from_utf8_lossy(&b_bytes));
                        let c_cfgs = extract_cfg_lines(&String::from_utf8_lossy(&c_bytes));
                        let only_base: Vec<_> = b_cfgs.difference(&c_cfgs).cloned().collect();
                        let only_cand: Vec<_> = c_cfgs.difference(&b_cfgs).cloned().collect();
                        if !only_base.is_empty() || !only_cand.is_empty() {
                            cfg_deltas.push((rel.clone(), only_base, only_cand));
                        }
                    }
                }
            }
        }
    }

    let mut md = format!(
        "# tul-xcheck Report\n\n- **Baseline:** `{}` ({} files)\n- **Candidate:** `{}` ({} files)\n- **Summary:** {} added, {} removed, {} modified, {} with `#[cfg(...)]` deltas\n\n",
        baseline.display(),
        base_files.len(),
        candidate.display(),
        cand_files.len(),
        added.len(),
        removed.len(),
        modified.len(),
        cfg_deltas.len()
    );
    if !added.is_empty() {
        md.push_str("## Added Files\n");
        for f in &added {
            md.push_str(&format!("- `{f}`\n"));
        }
        md.push('\n');
    }
    if !removed.is_empty() {
        md.push_str("## Removed Files\n");
        for f in &removed {
            md.push_str(&format!("- `{f}`\n"));
        }
        md.push('\n');
    }
    if !modified.is_empty() {
        md.push_str("## Modified Files\n");
        for f in &modified {
            md.push_str(&format!("- `{f}`\n"));
        }
        md.push('\n');
    }
    if !cfg_deltas.is_empty() {
        md.push_str("## Platform `#[cfg(...)]` Deltas\n");
        for (rel, only_base, only_cand) in &cfg_deltas {
            md.push_str(&format!("### `{rel}`\n"));
            for c in only_base {
                md.push_str(&format!("- `-` `{c}`\n"));
            }
            for c in only_cand {
                md.push_str(&format!("- `+` `{c}`\n"));
            }
        }
        md.push('\n');
    }
    Ok(md)
}

fn run_xcheck(args: &[String]) -> Result<(), String> {
    let mut baseline = None::<PathBuf>;
    let mut candidate = None::<PathBuf>;
    let mut out = None::<PathBuf>;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--baseline" => {
                i += 1;
                baseline = Some(PathBuf::from(args.get(i).ok_or("Missing value for --baseline")?));
            }
            "--candidate" => {
                i += 1;
                candidate = Some(PathBuf::from(args.get(i).ok_or("Missing value for --candidate")?));
            }
            "--out" => {
                i += 1;
                out = Some(PathBuf::from(args.get(i).ok_or("Missing value for --out")?));
            }
            "--help" | "-h" => {
                println!("USAGE: tul-lint xcheck --baseline <dir> --candidate <dir> [--out <path>]");
                return Ok(());
            }
            other => return Err(format!("Unknown xcheck flag: {other}")),
        }
        i += 1;
    }
    let baseline = baseline.ok_or("Missing required --baseline <dir>")?;
    let candidate = candidate.ok_or("Missing required --candidate <dir>")?;
    let report = build_xcheck_report(&baseline, &candidate)?;
    if let Some(path) = out {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        fs::write(&path, &report).map_err(|e| format!("Failed to write {}: {e}", path.display()))?;
        println!("Wrote xcheck report to {}", path.display());
    } else {
        print!("{report}");
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("xcheck") {
        if let Err(e) = run_xcheck(&args[1..]) {
            eprintln!("tul-lint xcheck error: {e}");
            std::process::exit(1);
        }
        return;
    }
    let strict = args.iter().any(|a| a == "--strict");
    let root = Path::new("crates");
    let mut files = Vec::new();
    collect_rs_files(root, &mut files);
    files.sort();

    let mut all = Vec::new();
    for path in files {
        if let Ok(src) = fs::read_to_string(&path) {
            let rel = path.display().to_string();
            all.extend(lint_source(&rel, &src));
        }
    }

    let errors = all.iter().filter(|f| f.severity == "error").count();
    let warnings = all.iter().filter(|f| f.severity == "warning").count();

    for f in &all {
        println!("[{}] {}:{}: {} ({})", f.code, f.file, f.line, f.message, f.severity);
    }
    println!(
        "tul-lint: scanned workspace ({} error(s), {} warning(s))",
        errors, warnings
    );

    if errors > 0 || (strict && warnings > 0) {
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catches_sync_remove_window_in_render_and_allows_deferred() {
        let bad = "impl Render for V {\n fn render(&mut self) {\n  window.remove_window();\n }\n}\n";
        let f_bad = lint_source("crates/tul-gpui/src/views/workspace.rs", bad);
        assert_eq!(f_bad.len(), 1);
        assert_eq!(f_bad[0].code, "E001");

        let good = "impl Render for V {\n fn render(&mut self) {\n  window.defer(cx, |w, _| {\n   w.remove_window();\n  });\n }\n}\n";
        let f_good = lint_source("crates/tul-gpui/src/views/workspace.rs", good);
        assert!(f_good.is_empty());
    }

    #[test]
    fn catches_stty_and_unwrap_lock_regressions() {
        let stty = "Command::new(\"stty\");\n";
        assert_eq!(lint_source("crates/tul-ctl/src/tty.rs", stty)[0].code, "E002");

        let lock = "self.pending.lock().unwrap();\n";
        assert_eq!(lint_source("crates/tul-dap/src/dap.rs", lock)[0].code, "W002");
    }

    #[test]
    fn catches_unided_test_support_and_blocking_fs_in_render() {
        let bad_ts = "div().test_support(\"btn\", cx);\n";
        let f_ts = lint_source("crates/tul-studio/src/studio/panels/settings.rs", bad_ts);
        assert_eq!(f_ts.len(), 1);
        assert_eq!(f_ts[0].code, "E003");

        let good_ts = "div().id(\"btn\").test_support(\"btn\", cx);\n";
        assert!(lint_source("crates/tul-studio/src/studio/panels/settings.rs", good_ts).is_empty());

        let bad_fs = "impl Render for V {\n fn render(&mut self) {\n  let _ = std::fs::read_to_string(\"a.txt\");\n }\n}\n";
        let f_fs = lint_source("crates/tul-studio/src/studio/panels/settings.rs", bad_fs);
        assert_eq!(f_fs.len(), 1);
        assert_eq!(f_fs[0].code, "W003");
    }

    #[test]
    fn xcheck_reports_added_removed_modified_and_cfg_deltas() {
        let root = std::env::temp_dir().join(format!("tul-xcheck-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let base = root.join("base");
        let cand = root.join("cand");
        fs::create_dir_all(base.join("target")).unwrap();
        fs::create_dir_all(&cand).unwrap();

        fs::write(base.join("target/ignored.rs"), "ignored").unwrap();
        fs::write(base.join("removed.rs"), "fn old() {}").unwrap();
        fs::write(base.join("lib.rs"), "#[cfg(target_os = \"macos\")]\nfn a() {}").unwrap();

        fs::write(cand.join("added.rs"), "fn new() {}").unwrap();
        fs::write(cand.join("lib.rs"), "#[cfg(target_os = \"linux\")]\nfn a() {}").unwrap();

        let report = build_xcheck_report(&base, &cand).unwrap();
        assert!(report.contains("1 added, 1 removed, 1 modified, 1 with `#[cfg(...)]` deltas"));
        assert!(report.contains("`added.rs`"));
        assert!(report.contains("`removed.rs`"));
        assert!(report.contains("`#[cfg(target_os = \"macos\")]`"));
        assert!(report.contains("`#[cfg(target_os = \"linux\")]`"));
        assert!(!report.contains("ignored.rs"));

        let _ = fs::remove_dir_all(&root);
    }
}
