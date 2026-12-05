use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use libdevtuls::{
    audit_contrast_from_png, audit_snapshot, broker_eval, broker_repl_reset, broker_rpc,
    build_layout_tree, build_render_tree, crop_node_screenshot, diff_layouts, diff_screenshots_png,
    fetch_snapshot, list_active_sessions, list_discoverable_targets, read_session_file,
    run_attach_broker_daemon, run_broker_daemon, send_broker, session_file_path, stop_session,
    AgentRequest, AgentResponse, BrokerCmd, ModifiersDto, MouseButtonDto, RectDto, ReplHistory,
    TargetDescriptor, UiSnapshot,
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

pub(crate) fn run_attach_daemon(args: &[String]) -> Result<(), String> {
    let mut name = "default".to_string();
    let mut pid = None::<u32>;
    let mut app_name = None::<String>;
    let mut listen_addr = None::<String>;
    let mut token = None::<String>;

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
            "--app" => {
                i += 1;
                app_name = Some(args.get(i).ok_or("Missing --app")?.clone());
            }
            "--addr" => {
                i += 1;
                listen_addr = Some(args.get(i).ok_or("Missing --addr")?.clone());
            }
            "--token" => {
                i += 1;
                token = Some(args.get(i).ok_or("Missing --token")?.clone());
            }
            other => return Err(format!("Unknown attach daemon flag: {other}")),
        }
        i += 1;
    }

    let target = TargetDescriptor {
        pid: pid.ok_or("Missing --pid")?,
        app_name: app_name.ok_or("Missing --app")?,
        listen_addr: listen_addr.ok_or("Missing --addr")?,
        token: token.ok_or("Missing --token")?,
    };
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
            && send_broker(&desc, BrokerCmd::Status).is_ok()
        {
            println!("{}", serde_json::to_string_pretty(&desc).unwrap());
            return Ok(());
        }
        if let Ok(Some(status)) = child.try_wait() {
            return Err(format!(
                "tul-ctl daemon exited early ({status}) before target connected"
            ));
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            return Err("Timed out waiting for tul-ctl daemon and target app startup".to_string());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

pub(crate) fn cmd_targets() -> Result<(), String> {
    let targets = list_discoverable_targets();
    println!("{}", serde_json::to_string_pretty(&targets).unwrap());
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
        .arg("--app")
        .arg(&target.app_name)
        .arg("--addr")
        .arg(&target.listen_addr)
        .arg("--token")
        .arg(&target.token)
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
    println!("{}", serde_json::to_string_pretty(&active).unwrap());
    Ok(())
}


pub(crate) fn cmd_layout(args: &[String]) -> Result<(), String> {
    let (name, win, rest) = parse_common_flags(args)?;
    let mut tree_mode = false;
    let mut render_tree_mode = false;
    let mut filter = None::<String>;
    let mut out = None::<PathBuf>;

    let mut i = 0;
    while i < rest.len() {
        match rest[i].as_str() {
            "--tree" => tree_mode = true,
            "--render-tree" => render_tree_mode = true,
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

    if render_tree_mode {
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

fn fetch_contrast_issues(name: &str, win: usize, snap: &UiSnapshot) -> Result<Vec<libdevtuls::AuditIssue>, String> {
    let AgentResponse::Screenshot { png_base64, .. } = broker_rpc(
        name,
        AgentRequest::Screenshot {
            window_index: Some(win),
        },
    )?
    else {
        return Err("Unexpected screenshot response during contrast audit".to_string());
    };
    let png_bytes = BASE64
        .decode(png_base64)
        .map_err(|e| format!("Invalid PNG base64: {e}"))?;
    audit_contrast_from_png(&png_bytes, snap)
}

pub(crate) fn cmd_audit(args: &[String]) -> Result<(), String> {
    let (name, win, rest) = parse_common_flags(args)?;
    let mut out = None::<PathBuf>;
    let mut viewports = Vec::<(f32, f32)>::new();
    let mut contrast = false;
    let mut i = 0;
    while i < rest.len() {
        match rest[i].as_str() {
            "--out" => {
                i += 1;
                out = Some(PathBuf::from(rest.get(i).ok_or("Missing value for --out")?));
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
        let snap = fetch_snapshot(&name, win)?;
        let report = audit_snapshot(&snap);
        if contrast {
            let contrast_issues = fetch_contrast_issues(&name, win, &snap)?;
            let payload = serde_json::json!({
                "layout": report,
                "contrast_issues": contrast_issues,
            });
            return write_or_print_json(&payload, out.as_deref());
        }
        return write_or_print_json(&report, out.as_deref());
    }

    let orig = fetch_snapshot(&name, win)?;
    let orig_w = orig.window.width;
    let orig_h = orig.window.height;
    let mut results = Vec::with_capacity(viewports.len());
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
        let contrast_issues = if contrast {
            Some(fetch_contrast_issues(&name, win, &snap)?)
        } else {
            None
        };
        results.push(serde_json::json!({
            "viewport": format!("{}x{}", *vw as u32, *vh as u32),
            "layout": report,
            "contrast_issues": contrast_issues,
        }));
    }
    let _ = broker_rpc(
        &name,
        AgentRequest::ResizeWindow {
            window_index: Some(win),
            width: orig_w,
            height: orig_h,
        },
    );
    write_or_print_json(&results, out.as_deref())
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
    while i < rest.len() {
        match rest[i].as_str() {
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
    let mut history = ReplHistory::load_default();
    history.push(&code);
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

