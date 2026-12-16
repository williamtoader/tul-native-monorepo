use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

use super::{CargoDebugTarget, DebugTargetKind};

pub fn discover_cargo_targets(project_root: &Path) -> Result<Vec<CargoDebugTarget>, String> {
    if !project_root.join("Cargo.toml").is_file() {
        return Ok(Vec::new());
    }
    let out = Command::new("cargo")
        .args(["metadata", "--no-deps", "--format-version", "1"])
        .current_dir(project_root)
        .output()
        .map_err(|e| format!("Failed to run cargo metadata: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!("cargo metadata failed: {err}"));
    }

    let meta: Value = serde_json::from_slice(&out.stdout)
        .map_err(|e| format!("Invalid cargo metadata JSON: {e}"))?;

    let member_ids: HashSet<String> = meta
        .get("workspace_members")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();

    let mut targets = Vec::new();
    if let Some(packages) = meta.get("packages").and_then(|v| v.as_array()) {
        for pkg in packages {
            let pkg_id = pkg.get("id").and_then(|v| v.as_str()).unwrap_or("");
            if !member_ids.is_empty() && !member_ids.contains(pkg_id) {
                continue;
            }
            let pkg_name = pkg
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("pkg")
                .to_string();
            let Some(pkg_targets) = pkg.get("targets").and_then(|v| v.as_array()) else {
                continue;
            };
            for tgt in pkg_targets {
                let kinds: Vec<&str> = tgt
                    .get("kind")
                    .and_then(|v| v.as_array())
                    .map(|arr| arr.iter().filter_map(|k| k.as_str()).collect())
                    .unwrap_or_default();
                let kind = if kinds.contains(&"bin") {
                    DebugTargetKind::Bin
                } else if kinds.contains(&"example") {
                    DebugTargetKind::Example
                } else if kinds.contains(&"test") {
                    DebugTargetKind::Test
                } else {
                    continue;
                };
                let name = tgt
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let src_path = tgt
                    .get("src_path")
                    .and_then(|v| v.as_str())
                    .map(PathBuf::from)
                    .unwrap_or_default();
                if !name.is_empty() {
                    targets.push(CargoDebugTarget {
                        package: pkg_name.clone(),
                        name,
                        kind,
                        src_path,
                    });
                }
            }
        }
    }

    targets.sort_by_key(|t| {
        let rank = match t.kind {
            DebugTargetKind::Bin => 0,
            DebugTargetKind::Example => 1,
            DebugTargetKind::Test => 2,
        };
        (rank, t.package.clone(), t.name.clone())
    });

    Ok(targets)
}

/// Extract the compiled binary path from `cargo build --message-format=json` stdout.
pub fn parse_cargo_artifact_executable(stdout: &str, target_name: &str) -> Option<PathBuf> {
    let mut fallback: Option<PathBuf> = None;
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        if val.get("reason").and_then(|v| v.as_str()) != Some("compiler-artifact") {
            continue;
        }
        let Some(exe) = val.get("executable").and_then(|v| v.as_str()) else {
            continue;
        };
        let exe_path = PathBuf::from(exe);
        let name = val
            .get("target")
            .and_then(|t| t.get("name"))
            .and_then(|n| n.as_str());
        if name == Some(target_name) {
            return Some(exe_path);
        }
        fallback = Some(exe_path);
    }
    fallback
}

pub fn build_cargo_target(
    project_root: &Path,
    target: &CargoDebugTarget,
) -> Result<(PathBuf, Vec<String>), String> {
    let mut cmd = Command::new("cargo");
    cmd.current_dir(project_root);
    match target.kind {
        DebugTargetKind::Bin => {
            cmd.args([
                "build",
                "--message-format=json",
                "-p",
                &target.package,
                "--bin",
                &target.name,
            ]);
        }
        DebugTargetKind::Example => {
            cmd.args([
                "build",
                "--message-format=json",
                "-p",
                &target.package,
                "--example",
                &target.name,
            ]);
        }
        DebugTargetKind::Test => {
            cmd.args([
                "test",
                "--no-run",
                "--message-format=json",
                "-p",
                &target.package,
                "--test",
                &target.name,
            ]);
        }
    }

    let out = cmd
        .output()
        .map_err(|e| format!("Failed to invoke cargo build: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);

    let mut logs: Vec<String> = stderr
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(str::to_string)
        .collect();

    for line in stdout.lines() {
        if let Ok(val) = serde_json::from_str::<Value>(line) {
            if val.get("reason").and_then(|v| v.as_str()) == Some("compiler-message") {
                if let Some(rendered) = val
                    .get("message")
                    .and_then(|m| m.get("rendered"))
                    .and_then(|r| r.as_str())
                {
                    logs.push(rendered.trim_end().to_string());
                }
            }
        }
    }

    if !out.status.success() {
        let summary = if logs.is_empty() {
            "cargo build exited with non-zero status".to_string()
        } else {
            logs.join("\n")
        };
        return Err(summary);
    }

    let exe = parse_cargo_artifact_executable(&stdout, &target.name).ok_or_else(|| {
        format!(
            "Cargo build succeeded for `{}` but no executable artifact was reported",
            target.name
        )
    })?;

    Ok((exe, logs))
}
