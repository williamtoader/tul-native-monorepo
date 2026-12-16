mod commands;
mod suite;
mod tty;

use std::env;
use std::fs;
use std::path::Path;

use libdevtuls::{LocatorQuery, ReplEvalResult};
use serde::Serialize;

pub(crate) fn parse_viewport(spec: &str) -> Result<(f32, f32), String> {
    let parts: Vec<&str> = spec.split(['x', 'X', ',']).collect();
    if parts.len() != 2 {
        return Err(format!("Expected WxH viewport (e.g. 1440x900), got {spec:?}"));
    }
    let w: f32 = parts[0]
        .trim()
        .parse()
        .map_err(|_| format!("Invalid viewport width in {spec:?}"))?;
    let h: f32 = parts[1]
        .trim()
        .parse()
        .map_err(|_| format!("Invalid viewport height in {spec:?}"))?;
    if !w.is_finite() || !h.is_finite() || w < 100.0 || h < 100.0 {
        return Err("Viewport dimensions must be finite and >= 100×100".to_string());
    }
    Ok((w, h))
}

pub(crate) fn parse_point(spec: &str) -> Result<(f32, f32), String> {
    let parts: Vec<&str> = spec.split(',').collect();
    if parts.len() != 2 {
        return Err(format!("Expected x,y point (e.g. 420,300), got {spec:?}"));
    }
    let x: f32 = parts[0]
        .trim()
        .parse()
        .map_err(|_| format!("Invalid x coordinate in {spec:?}"))?;
    let y: f32 = parts[1]
        .trim()
        .parse()
        .map_err(|_| format!("Invalid y coordinate in {spec:?}"))?;
    if !x.is_finite() || !y.is_finite() {
        return Err("Point coordinates must be finite".to_string());
    }
    Ok((x, y))
}


pub(crate) fn parse_common_flags(args: &[String]) -> Result<(String, usize, Vec<String>), String> {
    let mut name = "default".to_string();
    let mut win = 0usize;
    let mut rest = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--name" => {
                i += 1;
                name = args.get(i).ok_or("Missing value for --name")?.clone();
            }
            "--win" => {
                i += 1;
                win = args
                    .get(i)
                    .ok_or("Missing value for --win")?
                    .parse()
                    .map_err(|_| "Invalid --win index")?;
            }
            other => rest.push(other.to_string()),
        }
        i += 1;
    }
    Ok((name, win, rest))
}

pub(crate) fn write_or_print_json(val: &impl Serialize, out: Option<&Path>) -> Result<(), String> {
    let json = serde_json::to_string_pretty(val).map_err(|e| e.to_string())?;
    if let Some(path) = out {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        fs::write(path, json.as_bytes()).map_err(|e| e.to_string())?;
        println!(
            "{}",
            serde_json::json!({ "out": path.display().to_string(), "bytes": json.len() })
        );
    } else {
        println!("{json}");
    }
    Ok(())
}


pub(crate) struct ParsedTarget {
    pub(crate) query: Option<LocatorQuery>,
    pub(crate) point: Option<(f32, f32)>,
    pub(crate) leftover: Vec<String>,
}

pub(crate) fn parse_locator_target(rest: &[String]) -> Result<ParsedTarget, String> {
    let mut id = None::<String>;
    let mut text = None::<String>;
    let mut exact = false;
    let mut point = None::<(f32, f32)>;
    let mut leftover = Vec::new();

    let mut i = 0;
    while i < rest.len() {
        match rest[i].as_str() {
            "--id" => {
                i += 1;
                id = Some(rest.get(i).ok_or("Missing value for --id")?.clone());
            }
            "--text" => {
                i += 1;
                text = Some(rest.get(i).ok_or("Missing value for --text")?.clone());
            }
            "--exact" => exact = true,
            "--point" => {
                i += 1;
                point = Some(parse_point(
                    rest.get(i).ok_or("Missing value for --point")?,
                )?);
            }
            other => leftover.push(other.to_string()),
        }
        i += 1;
    }

    let query = if let Some(id) = id {
        Some(LocatorQuery::by_id(id))
    } else {
        text.map(|t| LocatorQuery::by_text(t, exact).first())
    };
    Ok(ParsedTarget {
        query,
        point,
        leftover,
    })
}


pub(crate) fn print_repl_result(res: &ReplEvalResult) {
    for line in &res.logs {
        println!("{line}");
    }
    if res.ok {
        println!("← {}", res.formatted);
    } else if let Some(ref err) = res.error {
        eprintln!("✗ {err}");
    }
}


fn print_usage() {
    eprintln!(
        "\
tul-ctl — TulStudio CLI for Live Layout JSON, Node Screenshots, Events & JS DevTools REPL

USAGE:
  tul-ctl start      <binary> [--name default] [--viewport 1440x900] [--cwd <dir>] [--arg <v>]...
  tul-ctl targets
  tul-ctl attach     [--pid <pid> | --app <name>] [--name default]
  tul-ctl stop       [--name default]
  tul-ctl list
  tul-ctl doctor     [--binary <path>] [--json]
  tul-ctl replay     --trace <path.ndjson> [--fault none|oversized-frame|eof|corrupt-header] [--out <path>]
  tul-ctl run-suite  <dir> [--name default] [--win 0] [--isolate] [--bundle-on-fail <dir>] [--out <path>]
  tul-ctl matrix     [--name default] [--win 0] [--themes orbit,light] [--viewports 1280x800,1440x900] [--contrast] [--out <path.html>]
  tul-ctl layout     [--name default] [--win 0] [--scope <id>] [--tree | --render-tree | --compact] [--filter <needle>] [--out <path>]
  tul-ctl audit      [--name default] [--win 0] [--scope <id>] [--viewports 1280x800,800x600] [--contrast] [--annotate-out <path.png>] [--fail-on <error|warning>] [--format <json|sarif|junit>] [--out <path>]
  tul-ctl nesting    [--name default] [--win 0] --prefix <id-prefix> [--scope <id>] [--min-indent 8] [--out <path>]
  tul-ctl state      [--name default] [<state_name>]
  tul-ctl cmd        [--name default] [<command_name> [--args '<json>']]
  tul-ctl reload-plugin [--name default] [<plugin_id>] [--reset-state]
  tul-ctl dap-probe  (<binary> | --pid <pid>) [--bp <file:line>]... [--stop-on-entry] [--depth 3] [--arg <v>]... [--cwd <dir>] [--timeout-ms 15000] [--out <path.json>]
  tul-ctl focus      [--name default] [--win 0]
  tul-ctl paint-flash [--name default] <on|off>
  tul-ctl diff       <baseline.png> <current.png> [--out <diff.png>] [--threshold 8]
  tul-ctl layout-diff <baseline.json> <current.json> [--tolerance 1.0]
  tul-ctl shot       [--name default] [--win 0] [--id <id> | --text <t> [--exact]] [--pad <px>] [--annotate] --out <path.png>
  tul-ctl eval       [--name default] [--json] [--reset] \"<js>\"
  tul-ctl repl       [--name default]
  tul-ctl click      [--name default] [--win 0] (--id <id> | --text <t> [--exact] | --point x,y) [--double] [--right]
  tul-ctl hover      [--name default] [--win 0] (--id <id> | --text <t> [--exact] | --point x,y)
  tul-ctl fill       [--name default] [--win 0] (--id <id> | --text <t> [--exact]) <value>
  tul-ctl press      [--name default] [--win 0] <key>
  tul-ctl scroll     [--name default] [--win 0] (--id <id> | --text <t> | --point x,y) [--dx <n>] [--dy <n>]
  tul-ctl resize     [--name default] [--win 0] <width> <height>
  tul-ctl highlight  [--name default] [--win 0] [--id <id> | --text <t>] [--label <str>] [--ms 1200]
"
    );
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() || args[0] == "-h" || args[0] == "--help" {
        print_usage();
        return;
    }

    let res = match args[0].as_str() {
        "_daemon" => commands::run_daemon(&args[1..]),
        "_attach_daemon" => commands::run_attach_daemon(&args[1..]),
        "start" => commands::cmd_start(&args[1..]),
        "targets" => commands::cmd_targets(),
        "attach" => commands::cmd_attach(&args[1..]),
        "stop" => commands::cmd_stop(&args[1..]),
        "list" => commands::cmd_list(),
        "doctor" => commands::cmd_doctor(&args[1..]),
        "replay" => commands::cmd_replay(&args[1..]),
        "run-suite" => suite::cmd_run_suite(&args[1..]),
        "matrix" => suite::cmd_matrix(&args[1..]),
        "layout" => commands::cmd_layout(&args[1..]),
        "audit" => commands::cmd_audit(&args[1..]),
        "nesting" => commands::cmd_nesting(&args[1..]),
        "state" => commands::cmd_state(&args[1..]),
        "cmd" => commands::cmd_invoke_command(&args[1..]),
        "reload-plugin" => commands::cmd_reload_plugin(&args[1..]),
        "dap-probe" => commands::cmd_dap_probe(&args[1..]),
        "focus" => commands::cmd_focus(&args[1..]),
        "paint-flash" => commands::cmd_paint_flash(&args[1..]),
        "diff" => commands::cmd_diff(&args[1..]),
        "layout-diff" => commands::cmd_layout_diff(&args[1..]),
        "shot" => commands::cmd_shot(&args[1..]),
        "eval" => commands::cmd_eval(&args[1..]),
        "repl" => tty::cmd_repl(&args[1..]),
        "click" => commands::cmd_click(&args[1..]),
        "hover" => commands::cmd_hover(&args[1..]),
        "fill" => commands::cmd_fill(&args[1..]),
        "press" => commands::cmd_press(&args[1..]),
        "scroll" => commands::cmd_scroll(&args[1..]),
        "resize" => commands::cmd_resize(&args[1..]),
        "highlight" => commands::cmd_highlight(&args[1..]),
        other => Err(format!("Unknown subcommand {other:?}. Run `tul-ctl --help`.")),
    };

    if let Err(err) = res {
        eprintln!("tul-ctl error: {err}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_viewport_accepts_valid_and_rejects_non_finite_or_tiny() {
        assert_eq!(parse_viewport("1440x900").unwrap(), (1440.0, 900.0));
        assert!(parse_viewport("80x900").is_err());
        assert!(parse_viewport("NaNx900").is_err());
        assert!(parse_viewport("infx900").is_err());
    }

    #[test]
    fn parse_point_accepts_valid_and_rejects_non_finite() {
        assert_eq!(parse_point("12.5,34.0").unwrap(), (12.5, 34.0));
        assert!(parse_point("NaN,10").is_err());
        assert!(parse_point("10,inf").is_err());
    }

    #[test]
    fn parse_common_flags_extracts_name_win_and_rest() {
        let args: Vec<String> = vec![
            "--name".into(),
            "ci".into(),
            "--win".into(),
            "2".into(),
            "--contrast".into(),
        ];
        let (name, win, rest) = parse_common_flags(&args).unwrap();
        assert_eq!(name, "ci");
        assert_eq!(win, 2);
        assert_eq!(rest, vec!["--contrast"]);
    }
}
