mod server;
mod store;

use std::fs;
use std::path::Path;
use store::{Notebook, NotebookStore, resolve_notebook_path};

fn print_help() {
    println!(
        "tul-plan — Unified Planning & Problem Notebook for tul-rust

USAGE:
  tul-plan <command> [options]

COMMANDS:
  init [--seed]                     Create .tul-plan/notebook.json (--seed populates roadmap)
  status [--json]                   Show active plans, next up, tasks, problems & recent notes
  next [--json]                     Show highest-priority actionable task & unread human notes
  plan   add | list | show | update Manage unified plans
  task   add | list | show | start | done | update | delete  Manage tasks linked to plans
  problem add | list | show | update | resolve  Track bugs, symptoms, root causes & resolutions
  note   add | list                 Append or read unified notebook entries
  export [--out <path>]             Render notebook as Markdown
  serve  [--port 7337] [--host 127.0.0.1]  Launch local planning web UI

GLOBAL:
  TUL_PLAN_FILE=/path/to/notebook.json   Override notebook storage path
"
    );
}

fn has_help_flag(args: &[String]) -> bool {
    args.iter().any(|a| a == "--help" || a == "-h")
}

fn require_val(args: &[String], i: &mut usize, flag: &str) -> Result<String, String> {
    if *i + 1 >= args.len() {
        return Err(format!("Missing value for {flag}"));
    }
    *i += 1;
    Ok(args[*i].clone())
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args[0] == "--help" || args[0] == "-h" {
        print_help();
        return Ok(());
    }

    let nb_path = resolve_notebook_path();
    let cmd = args[0].as_str();
    let rest = &args[1..];

    match cmd {
        "init" => cmd_init(&nb_path, rest),
        "status" => cmd_status(&nb_path, rest),
        "next" => cmd_next(&nb_path, rest),
        "plan" => cmd_plan(&nb_path, rest),
        "task" => cmd_task(&nb_path, rest),
        "problem" => cmd_problem(&nb_path, rest),
        "note" => cmd_note(&nb_path, rest),
        "export" => cmd_export(&nb_path, rest),
        "serve" => cmd_serve(&nb_path, rest),
        other => Err(format!("Unknown command '{other}'. Run `tul-plan --help`.")),
    }
}

fn cmd_init(path: &Path, args: &[String]) -> Result<(), String> {
    let mut seed = false;
    for a in args {
        match a.as_str() {
            "--seed" => seed = true,
            "--help" | "-h" => {
                println!("USAGE: tul-plan init [--seed]");
                return Ok(());
            }
            other => return Err(format!("Unknown init flag: {other}")),
        }
    }
    let mut nb = NotebookStore::load_or_default(path)?;
    if seed {
        nb.seed_initial_roadmap()?;
    }
    NotebookStore::save_atomic(path, &nb)?;
    println!("Initialized notebook at {}", path.display());
    Ok(())
}

fn cmd_status(path: &Path, args: &[String]) -> Result<(), String> {
    let mut as_json = false;
    for a in args {
        match a.as_str() {
            "--json" => as_json = true,
            "--help" | "-h" => {
                println!("USAGE: tul-plan status [--json]");
                return Ok(());
            }
            other => return Err(format!("Unknown status flag: {other}")),
        }
    }
    let nb = NotebookStore::load_or_default(path)?;
    if as_json {
        let out = serde_json::to_string_pretty(&nb).map_err(|e| e.to_string())?;
        println!("{out}");
        return Ok(());
    }

    println!("=== tul-plan status ({}) ===", path.display());
    let active_plans: Vec<_> = nb.plans.iter().filter(|p| p.status == "active").collect();
    println!("\nActive Plans ({}):", active_plans.len());
    for p in &active_plans {
        let total = nb.tasks.iter().filter(|t| t.plan_id.as_deref() == Some(&p.id)).count();
        let done = nb
            .tasks
            .iter()
            .filter(|t| t.plan_id.as_deref() == Some(&p.id) && t.status == "done")
            .count();
        let ready_hint = if total > 0 && done == total {
            " [ready to complete]"
        } else {
            ""
        };
        println!(
            "  {} [{}] {} ({}/{} done){}",
            p.id, p.crate_scope, p.title, done, total, ready_hint
        );
    }

    let focus_tasks: Vec<_> = nb
        .tasks
        .iter()
        .filter(|t| t.status == "in_progress" || t.status == "blocked")
        .collect();
    println!("\nIn-Progress / Blocked Tasks ({}):", focus_tasks.len());
    for t in &focus_tasks {
        println!(
            "  {} [{} / {} / {}] {}",
            t.id,
            t.priority.to_uppercase(),
            t.status,
            t.owner,
            t.title
        );
    }

    let next_up: Vec<_> = select_next_tasks(&nb)
        .into_iter()
        .filter(|t| t.status == "todo")
        .take(5)
        .collect();
    println!("\nNext Up (todo, top {}):", next_up.len());
    for t in &next_up {
        println!(
            "  {} [{} / {}] ({}) {}",
            t.id,
            t.priority.to_uppercase(),
            t.owner,
            t.plan_id.as_deref().unwrap_or("-"),
            t.title
        );
    }

    let open_probs: Vec<_> = nb.problems.iter().filter(|b| b.status != "resolved").collect();
    println!("\nOpen Problems ({}):", open_probs.len());
    for b in &open_probs {
        println!(
            "  {} [{} / {}] {}",
            b.id,
            b.severity.to_uppercase(),
            b.status,
            b.title
        );
    }

    let completed_plans: Vec<_> = nb.plans.iter().filter(|p| p.status == "completed").collect();
    if !completed_plans.is_empty() {
        let summaries: Vec<String> = completed_plans
            .iter()
            .map(|p| {
                let total = nb.tasks.iter().filter(|t| t.plan_id.as_deref() == Some(&p.id)).count();
                let done = nb
                    .tasks
                    .iter()
                    .filter(|t| t.plan_id.as_deref() == Some(&p.id) && t.status == "done")
                    .count();
                format!("{} ({done}/{total})", p.id)
            })
            .collect();
        println!("\nCompleted Plans ({}): {}", completed_plans.len(), summaries.join(", "));
    }

    println!("\nRecent Notes (last 5):");
    for n in nb.notes.iter().rev().take(5) {
        println!("  {} [{} / {}] {}", n.id, n.kind, n.author, n.body);
    }
    Ok(())
}

fn priority_rank(p: &str) -> u8 {
    match p {
        "p0" => 0,
        "p1" => 1,
        "p2" => 2,
        "p3" => 3,
        _ => 9,
    }
}

fn status_rank(s: &str) -> u8 {
    match s {
        "in_progress" => 0,
        "blocked" => 1,
        "todo" => 2,
        _ => 9,
    }
}

fn id_num(id: &str) -> u32 {
    id.split('-')
        .nth(1)
        .and_then(|n| n.parse::<u32>().ok())
        .unwrap_or(u32::MAX)
}

fn select_next_tasks(nb: &Notebook) -> Vec<&store::Task> {
    let active_plan_ids: std::collections::HashSet<&str> = nb
        .plans
        .iter()
        .filter(|p| p.status == "active")
        .map(|p| p.id.as_str())
        .collect();
    let mut candidates: Vec<&store::Task> = nb
        .tasks
        .iter()
        .filter(|t| matches!(t.status.as_str(), "in_progress" | "blocked" | "todo"))
        .filter(|t| t.plan_id.as_deref().is_none_or(|pid| active_plan_ids.contains(pid)))
        .collect();
    candidates.sort_by_key(|t| (status_rank(&t.status), priority_rank(&t.priority), id_num(&t.id)));
    candidates
}

fn unread_human_notes(nb: &Notebook) -> Vec<&store::Note> {
    let last_agent_idx = nb.notes.iter().rposition(|n| n.author == "agent");
    let start = last_agent_idx.map_or(0, |idx| idx + 1);
    nb.notes[start..]
        .iter()
        .filter(|n| n.author == "human")
        .collect()
}

fn cmd_next(path: &Path, args: &[String]) -> Result<(), String> {
    let mut as_json = false;
    for a in args {
        match a.as_str() {
            "--json" => as_json = true,
            "--help" | "-h" => {
                println!("USAGE: tul-plan next [--json]");
                return Ok(());
            }
            other => return Err(format!("Unknown next flag: {other}")),
        }
    }
    let nb = NotebookStore::load_or_default(path)?;
    let next_task = select_next_tasks(&nb).into_iter().next().cloned();
    let human_notes: Vec<store::Note> = unread_human_notes(&nb).into_iter().cloned().collect();
    if as_json {
        let payload = serde_json::json!({
            "next_task": next_task,
            "unread_human_notes": human_notes,
        });
        println!("{}", serde_json::to_string_pretty(&payload).map_err(|e| e.to_string())?);
        return Ok(());
    }
    match next_task {
        Some(t) => println!(
            "Next Task: {} [{} / {} / {}] {}",
            t.id,
            t.priority.to_uppercase(),
            t.status,
            t.plan_id.as_deref().unwrap_or("-"),
            t.title
        ),
        None => println!("Next Task: none (no actionable tasks in active plans)"),
    }
    if !human_notes.is_empty() {
        println!("Unread Human Notes ({}):", human_notes.len());
        for n in human_notes {
            println!("  {} [{}] {}", n.id, n.kind, n.body);
        }
    }
    Ok(())
}

fn print_plan_usage() {
    println!(
        "USAGE:
  tul-plan plan add --title <T> [--goal <G>] [--status active|draft] [--scope <S>] [--json]
  tul-plan plan list [--json]
  tul-plan plan show <ID> [--json]
  tul-plan plan update <ID> [--title <T>] [--goal <G>] [--status <S>] [--scope <S>] [--json]"
    );
}

fn cmd_plan(path: &Path, args: &[String]) -> Result<(), String> {
    if args.is_empty() || args[0] == "--help" || args[0] == "-h" {
        print_plan_usage();
        return Ok(());
    }
    let sub = args[0].as_str();
    let rest = &args[1..];
    if has_help_flag(rest) {
        print_plan_usage();
        return Ok(());
    }
    match sub {
        "add" => {
            let mut title = String::new();
            let mut goal = String::new();
            let mut status = "active".to_string();
            let mut scope = String::new();
            let mut as_json = false;
            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--title" => title = require_val(rest, &mut i, "--title")?,
                    "--goal" => goal = require_val(rest, &mut i, "--goal")?,
                    "--status" => status = require_val(rest, &mut i, "--status")?,
                    "--scope" => scope = require_val(rest, &mut i, "--scope")?,
                    "--json" => as_json = true,
                    other => return Err(format!("Unknown flag: {other}")),
                }
                i += 1;
            }
            let mut nb = NotebookStore::load_or_default(path)?;
            let plan = nb.add_plan(title, goal, status, scope)?;
            NotebookStore::save_atomic(path, &nb)?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&plan).map_err(|e| e.to_string())?);
            } else {
                println!("Created plan {} [{}] {}", plan.id, plan.status, plan.title);
            }
            Ok(())
        }
        "list" => {
            let as_json = rest.iter().any(|a| a == "--json");
            let nb = NotebookStore::load_or_default(path)?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&nb.plans).map_err(|e| e.to_string())?);
            } else {
                for p in &nb.plans {
                    println!("{} [{}] {} ({})", p.id, p.status, p.title, p.crate_scope);
                }
            }
            Ok(())
        }
        "show" => {
            let id = rest.first().ok_or("Missing plan ID")?.clone();
            let mut as_json = false;
            for a in &rest[1..] {
                match a.as_str() {
                    "--json" => as_json = true,
                    other => return Err(format!("Unknown flag: {other}")),
                }
            }
            let nb = NotebookStore::load_or_default(path)?;
            let plan = nb
                .plans
                .iter()
                .find(|p| p.id == id)
                .ok_or_else(|| format!("Plan '{id}' not found"))?;
            let tasks: Vec<_> = nb
                .tasks
                .iter()
                .filter(|t| t.plan_id.as_deref() == Some(plan.id.as_str()))
                .collect();
            let probs: Vec<_> = nb
                .problems
                .iter()
                .filter(|b| b.plan_id.as_deref() == Some(plan.id.as_str()))
                .collect();
            let notes: Vec<_> = nb
                .notes
                .iter()
                .filter(|n| n.plan_id.as_deref() == Some(plan.id.as_str()))
                .collect();
            if as_json {
                let payload = serde_json::json!({
                    "plan": plan,
                    "tasks": tasks,
                    "problems": probs,
                    "notes": notes,
                });
                println!("{}", serde_json::to_string_pretty(&payload).map_err(|e| e.to_string())?);
            } else {
                let done = tasks.iter().filter(|t| t.status == "done").count();
                println!("{} [{}] {}", plan.id, plan.status, plan.title);
                if !plan.crate_scope.is_empty() {
                    println!("Scope: {}", plan.crate_scope);
                }
                if !plan.goal.is_empty() {
                    println!("Goal: {}", plan.goal);
                }
                println!("Tasks ({done}/{} done):", tasks.len());
                for t in &tasks {
                    println!("  {} [{} / {}] {}", t.id, t.priority.to_uppercase(), t.status, t.title);
                }
                if !probs.is_empty() {
                    println!("Problems ({}):", probs.len());
                    for b in &probs {
                        println!("  {} [{} / {}] {}", b.id, b.severity.to_uppercase(), b.status, b.title);
                    }
                }
                if !notes.is_empty() {
                    println!("Notes ({}):", notes.len());
                    for n in notes.iter().rev().take(10).rev() {
                        println!("  {} [{} / {}] {}", n.id, n.kind, n.author, n.body);
                    }
                }
            }
            Ok(())
        }
        "update" => {
            let id = rest.first().ok_or("Missing plan ID")?.clone();
            let mut title = None;
            let mut goal = None;
            let mut status = None;
            let mut scope = None;
            let mut as_json = false;
            let mut i = 1;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--title" => title = Some(require_val(rest, &mut i, "--title")?),
                    "--goal" => goal = Some(require_val(rest, &mut i, "--goal")?),
                    "--status" => status = Some(require_val(rest, &mut i, "--status")?),
                    "--scope" => scope = Some(require_val(rest, &mut i, "--scope")?),
                    "--json" => as_json = true,
                    other => return Err(format!("Unknown flag: {other}")),
                }
                i += 1;
            }
            let mut nb = NotebookStore::load_or_default(path)?;
            let plan = nb.update_plan(&id, title, goal, status, scope)?;
            NotebookStore::save_atomic(path, &nb)?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&plan).map_err(|e| e.to_string())?);
            } else {
                println!("Updated plan {} [{}] {}", plan.id, plan.status, plan.title);
            }
            Ok(())
        }
        other => Err(format!("Unknown plan subcommand: {other}")),
    }
}

fn print_task_usage() {
    println!(
        "USAGE:
  tul-plan task add --title <T> [--plan P-1] [--desc <D>] [--status todo] [--start] [--priority p1] [--owner agent] [--scope <S>] [--verify <V>] [--json]
  tul-plan task list [--plan P-1] [--status <S>] [--json]
  tul-plan task show <ID> [--json]
  tul-plan task start <ID> [--json]
  tul-plan task done <ID> [--verify <V>] [--note <N>] [--json]
  tul-plan task update <ID> [--status <S>] [--priority <P>] [--owner <O>] [--title <T>] [--desc <D>] [--verify <V>] [--json]
  tul-plan task delete <ID>"
    );
}

fn cmd_task(path: &Path, args: &[String]) -> Result<(), String> {
    if args.is_empty() || args[0] == "--help" || args[0] == "-h" {
        print_task_usage();
        return Ok(());
    }
    let sub = args[0].as_str();
    let rest = &args[1..];
    if has_help_flag(rest) {
        print_task_usage();
        return Ok(());
    }
    match sub {
        "add" => {
            let mut plan_id = None;
            let mut title = String::new();
            let mut desc = String::new();
            let mut status = "todo".to_string();
            let mut priority = "p2".to_string();
            let mut owner = "agent".to_string();
            let mut scope = String::new();
            let mut verify = String::new();
            let mut files = Vec::new();
            let mut as_json = false;
            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--plan" => plan_id = Some(require_val(rest, &mut i, "--plan")?),
                    "--title" => title = require_val(rest, &mut i, "--title")?,
                    "--desc" => desc = require_val(rest, &mut i, "--desc")?,
                    "--status" => status = require_val(rest, &mut i, "--status")?,
                    "--start" => status = "in_progress".to_string(),
                    "--priority" => priority = require_val(rest, &mut i, "--priority")?,
                    "--owner" => owner = require_val(rest, &mut i, "--owner")?,
                    "--scope" => scope = require_val(rest, &mut i, "--scope")?,
                    "--verify" => verify = require_val(rest, &mut i, "--verify")?,
                    "--file" => files.push(require_val(rest, &mut i, "--file")?),
                    "--json" => as_json = true,
                    other => return Err(format!("Unknown flag: {other}")),
                }
                i += 1;
            }
            let mut nb = NotebookStore::load_or_default(path)?;
            let task = nb.add_task(plan_id, title, desc, status, priority, owner, scope, files, verify)?;
            NotebookStore::save_atomic(path, &nb)?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&task).map_err(|e| e.to_string())?);
            } else {
                println!(
                    "Created task {} [{} / {}] {}",
                    task.id,
                    task.priority.to_uppercase(),
                    task.status,
                    task.title
                );
            }
            Ok(())
        }
        "list" => {
            let mut plan_filter = None;
            let mut status_filter = None;
            let mut as_json = false;
            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--plan" => plan_filter = Some(require_val(rest, &mut i, "--plan")?),
                    "--status" => status_filter = Some(require_val(rest, &mut i, "--status")?.to_ascii_lowercase()),
                    "--json" => as_json = true,
                    other => return Err(format!("Unknown flag: {other}")),
                }
                i += 1;
            }
            let nb = NotebookStore::load_or_default(path)?;
            let filtered: Vec<_> = nb
                .tasks
                .iter()
                .filter(|t| plan_filter.as_deref().is_none_or(|p| t.plan_id.as_deref() == Some(p)))
                .filter(|t| status_filter.as_deref().is_none_or(|s| t.status == s))
                .cloned()
                .collect();
            if as_json {
                println!("{}", serde_json::to_string_pretty(&filtered).map_err(|e| e.to_string())?);
            } else {
                for t in &filtered {
                    println!(
                        "{} [{} / {} / {}] ({}) {}",
                        t.id,
                        t.priority.to_uppercase(),
                        t.status,
                        t.owner,
                        t.plan_id.as_deref().unwrap_or("-"),
                        t.title
                    );
                }
            }
            Ok(())
        }
        "show" => {
            let id = rest.first().ok_or("Missing task ID")?.clone();
            let mut as_json = false;
            for a in &rest[1..] {
                match a.as_str() {
                    "--json" => as_json = true,
                    other => return Err(format!("Unknown flag: {other}")),
                }
            }
            let nb = NotebookStore::load_or_default(path)?;
            let task = nb
                .tasks
                .iter()
                .find(|t| t.id == id)
                .ok_or_else(|| format!("Task '{id}' not found"))?;
            let probs: Vec<_> = nb
                .problems
                .iter()
                .filter(|b| b.task_id.as_deref() == Some(task.id.as_str()))
                .collect();
            let notes: Vec<_> = nb
                .notes
                .iter()
                .filter(|n| n.task_id.as_deref() == Some(task.id.as_str()))
                .collect();
            if as_json {
                let payload = serde_json::json!({
                    "task": task,
                    "problems": probs,
                    "notes": notes,
                });
                println!("{}", serde_json::to_string_pretty(&payload).map_err(|e| e.to_string())?);
            } else {
                println!(
                    "{} [{} / {} / {}] ({}) {}",
                    task.id,
                    task.priority.to_uppercase(),
                    task.status,
                    task.owner,
                    task.plan_id.as_deref().unwrap_or("-"),
                    task.title
                );
                if !task.description.is_empty() {
                    println!("Description: {}", task.description);
                }
                if !task.crate_scope.is_empty() {
                    println!("Scope: {}", task.crate_scope);
                }
                if !task.files.is_empty() {
                    println!("Files: {}", task.files.join(", "));
                }
                if !task.verification.is_empty() {
                    println!("Verification: {}", task.verification);
                }
                if !probs.is_empty() {
                    println!("Problems ({}):", probs.len());
                    for b in &probs {
                        println!("  {} [{} / {}] {}", b.id, b.severity.to_uppercase(), b.status, b.title);
                    }
                }
                if !notes.is_empty() {
                    println!("Notes ({}):", notes.len());
                    for n in &notes {
                        println!("  {} [{} / {}] {}", n.id, n.kind, n.author, n.body);
                    }
                }
            }
            Ok(())
        }
        "start" => {
            let id = rest.first().ok_or("Missing task ID")?.clone();
            let mut as_json = false;
            for a in &rest[1..] {
                match a.as_str() {
                    "--json" => as_json = true,
                    other => return Err(format!("Unknown flag: {other}")),
                }
            }
            let mut nb = NotebookStore::load_or_default(path)?;
            let task = nb.update_task(
                &id,
                None,
                None,
                None,
                Some("in_progress".into()),
                None,
                None,
                None,
                None,
                None,
            )?;
            NotebookStore::save_atomic(path, &nb)?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&task).map_err(|e| e.to_string())?);
            } else {
                println!("Started task {} [{}]", task.id, task.title);
            }
            Ok(())
        }
        "done" => {
            let id = rest.first().ok_or("Missing task ID")?.clone();
            let mut verify = None;
            let mut note_body = None;
            let mut as_json = false;
            let mut i = 1;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--verify" => verify = Some(require_val(rest, &mut i, "--verify")?),
                    "--note" => note_body = Some(require_val(rest, &mut i, "--note")?),
                    "--json" => as_json = true,
                    other => return Err(format!("Unknown flag: {other}")),
                }
                i += 1;
            }
            let mut nb = NotebookStore::load_or_default(path)?;
            let task = nb.update_task(
                &id,
                None,
                None,
                None,
                Some("done".into()),
                None,
                None,
                None,
                None,
                verify,
            )?;
            let added_note = if let Some(body) = note_body {
                Some(nb.add_note(
                    task.plan_id.clone(),
                    Some(task.id.clone()),
                    "agent".into(),
                    "progress".into(),
                    body,
                )?)
            } else {
                None
            };
            NotebookStore::save_atomic(path, &nb)?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&task).map_err(|e| e.to_string())?);
            } else {
                if let Some(n) = added_note {
                    println!("Completed task {} [{}] + logged {}", task.id, task.title, n.id);
                } else {
                    println!("Completed task {} [{}]", task.id, task.title);
                }
                if let Some(ref pid) = task.plan_id {
                    let is_active = nb
                        .plans
                        .iter()
                        .any(|p| p.id == *pid && p.status == "active");
                    if is_active {
                        let plan_tasks: Vec<_> = nb
                            .tasks
                            .iter()
                            .filter(|t| t.plan_id.as_deref() == Some(pid.as_str()))
                            .collect();
                        if !plan_tasks.is_empty() && plan_tasks.iter().all(|t| t.status == "done") {
                            println!(
                                "Hint: all {} tasks in {pid} are done — run `tul-plan plan update {pid} --status completed`",
                                plan_tasks.len()
                            );
                        }
                    }
                }
            }
            Ok(())
        }
        "update" => {
            let id = rest.first().ok_or("Missing task ID")?.clone();
            let mut title = None;
            let mut desc = None;
            let mut status = None;
            let mut priority = None;
            let mut owner = None;
            let mut scope = None;
            let mut verify = None;
            let mut as_json = false;
            let mut i = 1;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--title" => title = Some(require_val(rest, &mut i, "--title")?),
                    "--desc" => desc = Some(require_val(rest, &mut i, "--desc")?),
                    "--status" => status = Some(require_val(rest, &mut i, "--status")?),
                    "--priority" => priority = Some(require_val(rest, &mut i, "--priority")?),
                    "--owner" => owner = Some(require_val(rest, &mut i, "--owner")?),
                    "--scope" => scope = Some(require_val(rest, &mut i, "--scope")?),
                    "--verify" => verify = Some(require_val(rest, &mut i, "--verify")?),
                    "--json" => as_json = true,
                    other => return Err(format!("Unknown flag: {other}")),
                }
                i += 1;
            }
            let mut nb = NotebookStore::load_or_default(path)?;
            let task = nb.update_task(&id, None, title, desc, status, priority, owner, scope, None, verify)?;
            NotebookStore::save_atomic(path, &nb)?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&task).map_err(|e| e.to_string())?);
            } else {
                println!("Updated task {} [{}] {}", task.id, task.status, task.title);
            }
            Ok(())
        }
        "delete" => {
            let id = rest.first().ok_or("Missing task ID")?;
            let mut nb = NotebookStore::load_or_default(path)?;
            nb.delete_task(id)?;
            NotebookStore::save_atomic(path, &nb)?;
            println!("Deleted task {id}");
            Ok(())
        }
        other => Err(format!("Unknown task subcommand: {other}")),
    }
}

fn print_problem_usage() {
    println!(
        "USAGE:
  tul-plan problem add --title <T> [--plan P-1] [--task T-1] [--symptom <S>] [--root-cause <R>] [--severity high] [--json]
  tul-plan problem list [--status open|investigating|resolved] [--json]
  tul-plan problem show <ID> [--json]
  tul-plan problem resolve <ID> [--root-cause <R>] [--resolution <Res>] [--json]
  tul-plan problem update <ID> [--status <S>] [--severity <Sev>] [--root-cause <R>] [--workaround <W>] [--resolution <Res>] [--json]"
    );
}

fn cmd_problem(path: &Path, args: &[String]) -> Result<(), String> {
    if args.is_empty() || args[0] == "--help" || args[0] == "-h" {
        print_problem_usage();
        return Ok(());
    }
    let sub = args[0].as_str();
    let rest = &args[1..];
    if has_help_flag(rest) {
        print_problem_usage();
        return Ok(());
    }
    match sub {
        "add" => {
            let mut plan_id = None;
            let mut task_id = None;
            let mut title = String::new();
            let mut symptom = String::new();
            let mut root_cause = String::new();
            let mut workaround = String::new();
            let mut severity = "medium".to_string();
            let mut status = "open".to_string();
            let mut as_json = false;
            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--plan" => plan_id = Some(require_val(rest, &mut i, "--plan")?),
                    "--task" => task_id = Some(require_val(rest, &mut i, "--task")?),
                    "--title" => title = require_val(rest, &mut i, "--title")?,
                    "--symptom" => symptom = require_val(rest, &mut i, "--symptom")?,
                    "--root-cause" => root_cause = require_val(rest, &mut i, "--root-cause")?,
                    "--workaround" => workaround = require_val(rest, &mut i, "--workaround")?,
                    "--severity" => severity = require_val(rest, &mut i, "--severity")?,
                    "--status" => status = require_val(rest, &mut i, "--status")?,
                    "--json" => as_json = true,
                    other => return Err(format!("Unknown flag: {other}")),
                }
                i += 1;
            }
            let mut nb = NotebookStore::load_or_default(path)?;
            let prob = nb.add_problem(plan_id, task_id, title, symptom, root_cause, workaround, severity, status)?;
            NotebookStore::save_atomic(path, &nb)?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&prob).map_err(|e| e.to_string())?);
            } else {
                println!(
                    "Logged problem {} [{} / {}] {}",
                    prob.id,
                    prob.severity.to_uppercase(),
                    prob.status,
                    prob.title
                );
            }
            Ok(())
        }
        "list" => {
            let mut status_filter = None;
            let mut as_json = false;
            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--status" => status_filter = Some(require_val(rest, &mut i, "--status")?.to_ascii_lowercase()),
                    "--json" => as_json = true,
                    other => return Err(format!("Unknown flag: {other}")),
                }
                i += 1;
            }
            let nb = NotebookStore::load_or_default(path)?;
            let filtered: Vec<_> = nb
                .problems
                .iter()
                .filter(|b| status_filter.as_deref().is_none_or(|s| b.status == s))
                .cloned()
                .collect();
            if as_json {
                println!("{}", serde_json::to_string_pretty(&filtered).map_err(|e| e.to_string())?);
            } else {
                for b in &filtered {
                    println!("{} [{} / {}] {}", b.id, b.severity.to_uppercase(), b.status, b.title);
                }
            }
            Ok(())
        }
        "show" => {
            let id = rest.first().ok_or("Missing problem ID")?.clone();
            let mut as_json = false;
            for a in &rest[1..] {
                match a.as_str() {
                    "--json" => as_json = true,
                    other => return Err(format!("Unknown flag: {other}")),
                }
            }
            let nb = NotebookStore::load_or_default(path)?;
            let prob = nb
                .problems
                .iter()
                .find(|b| b.id == id)
                .ok_or_else(|| format!("Problem '{id}' not found"))?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(prob).map_err(|e| e.to_string())?);
            } else {
                println!("{} [{} / {}] {}", prob.id, prob.severity.to_uppercase(), prob.status, prob.title);
                if prob.plan_id.is_some() || prob.task_id.is_some() {
                    println!(
                        "Links: plan={} task={}",
                        prob.plan_id.as_deref().unwrap_or("-"),
                        prob.task_id.as_deref().unwrap_or("-")
                    );
                }
                if !prob.symptom.is_empty() {
                    println!("Symptom: {}", prob.symptom);
                }
                if !prob.root_cause.is_empty() {
                    println!("Root Cause: {}", prob.root_cause);
                }
                if !prob.workaround.is_empty() {
                    println!("Workaround: {}", prob.workaround);
                }
                if !prob.resolution.is_empty() {
                    println!("Resolution: {}", prob.resolution);
                }
            }
            Ok(())
        }
        "resolve" | "update" => {
            let id = rest.first().ok_or("Missing problem ID")?.clone();
            let mut root_cause = None;
            let mut workaround = None;
            let mut resolution = None;
            let mut severity = None;
            let mut status = if sub == "resolve" { Some("resolved".to_string()) } else { None };
            let mut as_json = false;
            let mut i = 1;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--root-cause" => root_cause = Some(require_val(rest, &mut i, "--root-cause")?),
                    "--workaround" => workaround = Some(require_val(rest, &mut i, "--workaround")?),
                    "--resolution" => resolution = Some(require_val(rest, &mut i, "--resolution")?),
                    "--severity" => severity = Some(require_val(rest, &mut i, "--severity")?),
                    "--status" => status = Some(require_val(rest, &mut i, "--status")?),
                    "--json" => as_json = true,
                    other => return Err(format!("Unknown flag: {other}")),
                }
                i += 1;
            }
            let mut nb = NotebookStore::load_or_default(path)?;
            let prob = nb.update_problem(&id, None, None, root_cause, workaround, resolution, severity, status)?;
            NotebookStore::save_atomic(path, &nb)?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&prob).map_err(|e| e.to_string())?);
            } else {
                println!("Updated problem {} [{}] {}", prob.id, prob.status, prob.title);
            }
            Ok(())
        }
        other => Err(format!("Unknown problem subcommand: {other}")),
    }
}

fn print_note_usage() {
    println!(
        "USAGE:
  tul-plan note add --body <TEXT> [--kind decision|progress|discovery|question|handoff] [--author agent|human] [--plan P-1] [--task T-1] [--json]
  tul-plan note list [--limit N] [--kind <K>] [--json]"
    );
}

fn cmd_note(path: &Path, args: &[String]) -> Result<(), String> {
    if args.is_empty() || args[0] == "--help" || args[0] == "-h" {
        print_note_usage();
        return Ok(());
    }
    let sub = args[0].as_str();
    let rest = &args[1..];
    if has_help_flag(rest) {
        print_note_usage();
        return Ok(());
    }
    match sub {
        "add" => {
            let mut plan_id = None;
            let mut task_id = None;
            let mut author = "agent".to_string();
            let mut kind = "progress".to_string();
            let mut body = String::new();
            let mut as_json = false;
            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--plan" => plan_id = Some(require_val(rest, &mut i, "--plan")?),
                    "--task" => task_id = Some(require_val(rest, &mut i, "--task")?),
                    "--author" => author = require_val(rest, &mut i, "--author")?,
                    "--kind" => kind = require_val(rest, &mut i, "--kind")?,
                    "--body" => body = require_val(rest, &mut i, "--body")?,
                    "--json" => as_json = true,
                    other => return Err(format!("Unknown flag: {other}")),
                }
                i += 1;
            }
            let mut nb = NotebookStore::load_or_default(path)?;
            let note = nb.add_note(plan_id, task_id, author, kind, body)?;
            NotebookStore::save_atomic(path, &nb)?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&note).map_err(|e| e.to_string())?);
            } else {
                println!("Added note {} [{} / {}]", note.id, note.kind, note.author);
            }
            Ok(())
        }
        "list" => {
            let mut limit: usize = 20;
            let mut kind_filter = None;
            let mut as_json = false;
            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--limit" => {
                        let v = require_val(rest, &mut i, "--limit")?;
                        limit = v.parse().map_err(|_| format!("Invalid --limit '{v}'"))?;
                    }
                    "--kind" => kind_filter = Some(require_val(rest, &mut i, "--kind")?.to_ascii_lowercase()),
                    "--json" => as_json = true,
                    other => return Err(format!("Unknown flag: {other}")),
                }
                i += 1;
            }
            let nb = NotebookStore::load_or_default(path)?;
            let mut notes: Vec<_> = nb
                .notes
                .iter()
                .rev()
                .filter(|n| kind_filter.as_deref().is_none_or(|k| n.kind == k))
                .take(limit)
                .cloned()
                .collect();
            notes.reverse();
            if as_json {
                println!("{}", serde_json::to_string_pretty(&notes).map_err(|e| e.to_string())?);
            } else {
                for n in &notes {
                    println!("{} [{} / {}] ({}) {}", n.id, n.kind, n.author, n.created_at, n.body);
                }
            }
            Ok(())
        }
        other => Err(format!("Unknown note subcommand: {other}")),
    }
}

fn cmd_export(path: &Path, args: &[String]) -> Result<(), String> {
    let mut out_path = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out" => out_path = Some(require_val(args, &mut i, "--out")?),
            "--help" | "-h" => {
                println!("USAGE: tul-plan export [--out <path>]");
                return Ok(());
            }
            other => return Err(format!("Unknown export flag: {other}")),
        }
        i += 1;
    }
    let nb = NotebookStore::load_or_default(path)?;
    let md = nb.render_markdown();
    if let Some(out) = out_path {
        fs::write(&out, &md).map_err(|e| format!("Failed to write {out}: {e}"))?;
        println!("Exported Markdown to {out}");
    } else {
        print!("{md}");
    }
    Ok(())
}

fn cmd_serve(path: &Path, args: &[String]) -> Result<(), String> {
    let mut host = "127.0.0.1".to_string();
    let mut port: u16 = 7337;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--host" => host = require_val(args, &mut i, "--host")?,
            "--port" => {
                let p = require_val(args, &mut i, "--port")?;
                port = p.parse().map_err(|_| format!("Invalid port '{p}'"))?;
            }
            "--help" | "-h" => {
                println!("USAGE: tul-plan serve [--port 7337] [--host 127.0.0.1]");
                return Ok(());
            }
            other => return Err(format!("Unknown serve flag: {other}")),
        }
        i += 1;
    }
    // Ensure notebook file exists before serving
    if !path.exists() {
        let nb = Notebook::new("tul-rust".into());
        NotebookStore::save_atomic(path, &nb)?;
    }
    server::serve(&host, port, path)
}

fn main() {
    if let Err(e) = run() {
        eprintln!("tul-plan error: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::{handle_request, parse_http_request};
    use std::io::Cursor;
    use std::sync::Mutex;

    fn temp_nb_path(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("tul-plan-test-{}-{}", std::process::id(), name));
        let _ = fs::remove_dir_all(&dir);
        dir.join(".tul-plan").join("notebook.json")
    }

    #[test]
    fn store_crud_and_atomic_reload() {
        let path = temp_nb_path("crud");
        let mut nb = Notebook::new("tul-rust".into());
        let p = nb
            .add_plan("Phase 0".into(), "Fix P0s".into(), "active".into(), "tul-ctl".into())
            .unwrap();
        let t = nb
            .add_task(
                Some(p.id.clone()),
                "Fix argv token".into(),
                "Pass --pid".into(),
                "todo".into(),
                "p0".into(),
                "agent".into(),
                "tul-ctl".into(),
                vec!["commands.rs".into()],
                "ps shows no token".into(),
            )
            .unwrap();
        let b = nb
            .add_problem(
                Some(p.id.clone()),
                Some(t.id.clone()),
                "Token leak".into(),
                "ps shows token".into(),
                "argv".into(),
                "".into(),
                "critical".into(),
                "open".into(),
            )
            .unwrap();
        nb.add_note(Some(p.id), Some(t.id.clone()), "human".into(), "decision".into(), "Prioritize now".into())
            .unwrap();

        NotebookStore::save_atomic(&path, &nb).unwrap();
        let reloaded = NotebookStore::load_or_default(&path).unwrap();
        assert_eq!(reloaded.plans.len(), 1);
        assert_eq!(reloaded.tasks.len(), 1);
        assert_eq!(reloaded.problems.len(), 1);
        assert_eq!(reloaded.notes.len(), 1);
        assert_eq!(b.id, "B-1");
        assert!(reloaded.render_markdown().contains("Fix argv token"));

        let _ = fs::remove_dir_all(path.parent().unwrap().parent().unwrap());
    }

    #[test]
    fn http_parser_rejects_oversized_body() {
        let raw = b"POST /api/tasks HTTP/1.1\r\nContent-Length: 99999999\r\n\r\n";
        let err = parse_http_request(Cursor::new(raw)).unwrap_err();
        assert_eq!(err.status_code, 413);
    }

    #[test]
    fn http_router_crud_roundtrip() {
        let path = temp_nb_path("http");
        let lock = Mutex::new(());

        let resp_ui = handle_request("GET", "/", b"", &path, &lock);
        assert_eq!(resp_ui.status_code, 200);
        assert!(String::from_utf8_lossy(&resp_ui.body).contains("tul-plan"));

        let resp_plan = handle_request(
            "POST",
            "/api/plans",
            br#"{"title":"Unified Plan","goal":"Ship","status":"active","crate_scope":"tul-gpui"}"#,
            &path,
            &lock,
        );
        assert_eq!(resp_plan.status_code, 200);

        let resp_task = handle_request(
            "POST",
            "/api/tasks",
            br#"{"plan_id":"P-1","title":"Scope OverflowMenuState","priority":"p1","owner":"agent"}"#,
            &path,
            &lock,
        );
        assert_eq!(resp_task.status_code, 200);

        let resp_patch = handle_request(
            "PATCH",
            "/api/tasks/T-1",
            br#"{"status":"done"}"#,
            &path,
            &lock,
        );
        assert_eq!(resp_patch.status_code, 200);

        let resp_note = handle_request(
            "POST",
            "/api/notes",
            br#"{"author":"human","kind":"decision","body":"Approved!"}"#,
            &path,
            &lock,
        );
        assert_eq!(resp_note.status_code, 200);

        let resp_nb = handle_request("GET", "/api/notebook", b"", &path, &lock);
        assert_eq!(resp_nb.status_code, 200);
        let nb: Notebook = serde_json::from_slice(&resp_nb.body).unwrap();
        assert_eq!(nb.tasks[0].status, "done");
        assert_eq!(nb.notes[0].author, "human");

        let _ = fs::remove_dir_all(path.parent().unwrap().parent().unwrap());
    }

    #[test]
    fn next_selects_highest_priority_and_unread_human_notes() {
        let mut nb = Notebook::new("tul-rust".into());
        let p_done = nb
            .add_plan("Old".into(), "Done".into(), "completed".into(), "core".into())
            .unwrap();
        let p_active = nb
            .add_plan("Active".into(), "Ship".into(), "active".into(), "tul-ctl".into())
            .unwrap();
        nb.add_task(
            Some(p_done.id),
            "Done plan todo".into(),
            "".into(),
            "todo".into(),
            "p0".into(),
            "agent".into(),
            "".into(),
            vec![],
            "".into(),
        )
        .unwrap();
        nb.add_task(
            Some(p_active.id.clone()),
            "Low priority".into(),
            "".into(),
            "todo".into(),
            "p2".into(),
            "agent".into(),
            "".into(),
            vec![],
            "".into(),
        )
        .unwrap();
        nb.add_task(
            Some(p_active.id.clone()),
            "High priority".into(),
            "".into(),
            "todo".into(),
            "p1".into(),
            "agent".into(),
            "".into(),
            vec![],
            "".into(),
        )
        .unwrap();

        let next = select_next_tasks(&nb);
        assert_eq!(next.len(), 2);
        assert_eq!(next[0].title, "High priority");

        nb.add_note(Some(p_active.id.clone()), None, "human".into(), "question".into(), "Old Q".into())
            .unwrap();
        nb.add_note(Some(p_active.id.clone()), None, "agent".into(), "progress".into(), "Answered".into())
            .unwrap();
        nb.add_note(Some(p_active.id), None, "human".into(), "decision".into(), "New decision".into())
            .unwrap();
        let unread = unread_human_notes(&nb);
        assert_eq!(unread.len(), 1);
        assert_eq!(unread[0].body, "New decision");
    }

    #[test]
    fn task_start_and_done_with_note_updates_notebook() {
        let path = temp_nb_path("start-done");
        let mut nb = Notebook::new("tul-rust".into());
        let p = nb
            .add_plan("Phase 3".into(), "Polish".into(), "active".into(), "tul-ctl".into())
            .unwrap();
        let t = nb
            .add_task(
                Some(p.id),
                "Add SARIF".into(),
                "".into(),
                "todo".into(),
                "p2".into(),
                "agent".into(),
                "".into(),
                vec![],
                "".into(),
            )
            .unwrap();
        NotebookStore::save_atomic(&path, &nb).unwrap();

        cmd_task(&path, &["start".into(), t.id.clone()]).unwrap();
        let after_start = NotebookStore::load_or_default(&path).unwrap();
        assert_eq!(after_start.tasks[0].status, "in_progress");

        cmd_task(
            &path,
            &[
                "done".into(),
                t.id,
                "--verify".into(),
                "cargo test passed".into(),
                "--note".into(),
                "Implemented SARIF 2.1.0".into(),
            ],
        )
        .unwrap();
        let after_done = NotebookStore::load_or_default(&path).unwrap();
        assert_eq!(after_done.tasks[0].status, "done");
        assert_eq!(after_done.tasks[0].verification, "cargo test passed");
        assert_eq!(after_done.notes.len(), 1);
        assert_eq!(after_done.notes[0].kind, "progress");
        assert_eq!(after_done.notes[0].body, "Implemented SARIF 2.1.0");

        let _ = fs::remove_dir_all(path.parent().unwrap().parent().unwrap());
    }

    #[test]
    fn cli_ergonomics_case_insensitive_start_show_and_help() {
        let path = temp_nb_path("ergonomics");
        cmd_plan(
            &path,
            &[
                "add".into(),
                "--title".into(),
                "Ergonomics".into(),
                "--status".into(),
                "ACTIVE".into(),
                "--scope".into(),
                "tul-plan".into(),
            ],
        )
        .unwrap();
        cmd_task(
            &path,
            &[
                "add".into(),
                "--plan".into(),
                "P-1".into(),
                "--title".into(),
                "Case-insensitive flags".into(),
                "--priority".into(),
                "P1".into(),
                "--owner".into(),
                "AGENT".into(),
                "--start".into(),
            ],
        )
        .unwrap();
        cmd_problem(
            &path,
            &[
                "add".into(),
                "--plan".into(),
                "P-1".into(),
                "--task".into(),
                "T-1".into(),
                "--title".into(),
                "Uppercase priority failed".into(),
                "--severity".into(),
                "HIGH".into(),
            ],
        )
        .unwrap();
        cmd_note(
            &path,
            &[
                "add".into(),
                "--plan".into(),
                "P-1".into(),
                "--task".into(),
                "T-1".into(),
                "--author".into(),
                "AGENT".into(),
                "--kind".into(),
                "DECISION".into(),
                "--body".into(),
                "Normalize enums".into(),
            ],
        )
        .unwrap();

        let nb = NotebookStore::load_or_default(&path).unwrap();
        assert_eq!(nb.plans[0].status, "active");
        assert_eq!(nb.tasks[0].priority, "p1");
        assert_eq!(nb.tasks[0].owner, "agent");
        assert_eq!(nb.tasks[0].status, "in_progress");
        assert_eq!(nb.problems[0].severity, "high");
        assert_eq!(nb.notes[0].author, "agent");
        assert_eq!(nb.notes[0].kind, "decision");

        // show subcommands + subcommand --help
        cmd_plan(&path, &["show".into(), "P-1".into()]).unwrap();
        cmd_task(&path, &["show".into(), "T-1".into(), "--json".into()]).unwrap();
        cmd_problem(&path, &["show".into(), "B-1".into()]).unwrap();
        assert!(cmd_plan(&path, &["show".into(), "P-999".into()]).is_err());

        cmd_plan(&path, &["add".into(), "--help".into()]).unwrap();
        cmd_task(&path, &["add".into(), "--help".into()]).unwrap();
        cmd_problem(&path, &["add".into(), "--help".into()]).unwrap();
        cmd_note(&path, &["add".into(), "--help".into()]).unwrap();

        let _ = fs::remove_dir_all(path.parent().unwrap().parent().unwrap());
    }
}
