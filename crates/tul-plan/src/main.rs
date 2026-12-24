mod server;
mod store;

use std::fs;
use std::path::{Path, PathBuf};
use store::{
    NotebookStore, check_spec_drift, import_tasks_from_markdown, resolve_git_short_head,
    resolve_notebook_path, resolve_spec_dir, select_next_tasks, spec_file_statuses,
    sync_spec_status_header, sync_spec_tasks_markdown, unread_human_notes, write_file_atomic,
};

enum RunOutcome {
    Ok,
    ExitCode(i32),
}

fn print_help() {
    println!(
        "tul-plan — Unified Planning & Problem Notebook for tul-native

USAGE:
  tul-plan <command> [options]

COMMANDS:
  init [--seed]                     Create .tul-plan/notebook.json (--seed populates roadmap)
  orient [--json]                   Compact startup view (active plans, unacked human notes, focus, next 5)
  status [--compact] [--json]       Show active plans, waiting review, next up, problems & recent notes
  next [--json]                     Show highest-priority actionable task & unacked human notes
  search <query> [--json]           Case-insensitive search across plans, tasks, problems & notes
  plan   add | list | show | update Manage unified plans
  task   add | list | show | start | done | update | delete | import  Manage tasks linked to plans
  problem add | list | show | update | resolve  Track bugs, symptoms, root causes & resolutions
  note   add | list | ack           Append, read, or acknowledge unified notebook entries
  spec   sync | check               Sync or drift-check Spec Kit files linked via plan spec_path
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

fn parse_csv_items(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

fn resolve_commit_flag(raw: Option<String>) -> Option<String> {
    match raw {
        None => None,
        Some(val) => {
            let trimmed = val.trim();
            if trimmed.eq_ignore_ascii_case("auto") {
                match resolve_git_short_head(None) {
                    Some(sha) => Some(sha),
                    None => {
                        eprintln!("tul-plan warning: could not resolve git HEAD for --commit auto");
                        Some(String::new())
                    }
                }
            } else {
                Some(trimmed.to_string())
            }
        }
    }
}

fn run() -> Result<RunOutcome, String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args[0] == "--help" || args[0] == "-h" {
        print_help();
        return Ok(RunOutcome::Ok);
    }

    let nb_path = resolve_notebook_path();
    let cmd = args[0].as_str();
    let rest = &args[1..];

    match cmd {
        "init" => cmd_init(&nb_path, rest).map(|()| RunOutcome::Ok),
        "orient" => cmd_orient(&nb_path, rest).map(|()| RunOutcome::Ok),
        "status" => cmd_status(&nb_path, rest).map(|()| RunOutcome::Ok),
        "next" => cmd_next(&nb_path, rest).map(|()| RunOutcome::Ok),
        "search" => cmd_search(&nb_path, rest).map(|()| RunOutcome::Ok),
        "plan" => cmd_plan(&nb_path, rest).map(|()| RunOutcome::Ok),
        "task" => cmd_task(&nb_path, rest).map(|()| RunOutcome::Ok),
        "problem" => cmd_problem(&nb_path, rest).map(|()| RunOutcome::Ok),
        "note" => cmd_note(&nb_path, rest).map(|()| RunOutcome::Ok),
        "spec" => cmd_spec(&nb_path, rest),
        "export" => cmd_export(&nb_path, rest).map(|()| RunOutcome::Ok),
        "serve" => cmd_serve(&nb_path, rest).map(|()| RunOutcome::Ok),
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
    NotebookStore::update_locked(path, |nb| {
        if seed {
            nb.seed_initial_roadmap()?;
        }
        Ok(())
    })?;
    println!("Initialized notebook at {}", path.display());
    Ok(())
}

fn cmd_orient(path: &Path, args: &[String]) -> Result<(), String> {
    let mut as_json = false;
    for a in args {
        match a.as_str() {
            "--json" => as_json = true,
            "--help" | "-h" => {
                println!("USAGE: tul-plan orient [--json]");
                return Ok(());
            }
            other => return Err(format!("Unknown orient flag: {other}")),
        }
    }
    let nb = NotebookStore::load_or_default(path)?;
    let active_plans: Vec<_> = nb.plans.iter().filter(|p| p.status == "active").collect();
    let unacked_human = unread_human_notes(&nb);
    let open_probs: Vec<_> = nb.problems.iter().filter(|b| b.status != "resolved").collect();
    let focus_tasks: Vec<_> = nb
        .tasks
        .iter()
        .filter(|t| t.status == "in_progress" || t.status == "blocked")
        .collect();
    let waiting_review: Vec<_> = nb
        .tasks
        .iter()
        .filter(|t| t.status == "waiting_review")
        .collect();
    let next_up: Vec<_> = select_next_tasks(&nb)
        .into_iter()
        .filter(|t| t.status == "todo")
        .take(5)
        .collect();

    if as_json {
        let payload = serde_json::json!({
            "active_plans": active_plans,
            "unacked_human_notes": unacked_human,
            "open_problems": open_probs,
            "focus_tasks": focus_tasks,
            "waiting_review": waiting_review,
            "next_up": next_up,
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&payload).map_err(|e| e.to_string())?
        );
        return Ok(());
    }

    println!("=== tul-plan orient ({}) ===", path.display());
    println!("\nActive Plans ({}):", active_plans.len());
    for p in &active_plans {
        let total = nb
            .tasks
            .iter()
            .filter(|t| t.plan_id.as_deref() == Some(&p.id))
            .count();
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
        let spec_hint = p
            .spec_path
            .as_deref()
            .map(|sp| format!(" [spec: {sp}]"))
            .unwrap_or_default();
        println!(
            "  {} [{}] {} ({}/{} done){}{}",
            p.id, p.crate_scope, p.title, done, total, spec_hint, ready_hint
        );
    }

    if !unacked_human.is_empty() {
        println!("\nUnacked Human Notes ({}):", unacked_human.len());
        for n in &unacked_human {
            println!("  {} [{}] {}", n.id, n.kind, n.body);
        }
    }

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

    println!("\nIn-Progress / Blocked ({}):", focus_tasks.len());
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

    if !waiting_review.is_empty() {
        println!("\nWaiting Review ({}):", waiting_review.len());
        for t in &waiting_review {
            println!(
                "  {} [{} / {}] ({}) {}",
                t.id,
                t.priority.to_uppercase(),
                t.owner,
                t.plan_id.as_deref().unwrap_or("-"),
                t.title
            );
        }
    }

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

    Ok(())
}

fn cmd_status(path: &Path, args: &[String]) -> Result<(), String> {
    let mut as_json = false;
    let mut compact = false;
    for a in args {
        match a.as_str() {
            "--json" => as_json = true,
            "--compact" => compact = true,
            "--help" | "-h" => {
                println!("USAGE: tul-plan status [--compact] [--json]");
                return Ok(());
            }
            other => return Err(format!("Unknown status flag: {other}")),
        }
    }
    let nb = NotebookStore::load_or_default(path)?;
    if as_json {
        // Keep exact Notebook JSON shape for plugins/tul-plan-rs compatibility.
        let out = serde_json::to_string_pretty(&nb).map_err(|e| e.to_string())?;
        println!("{out}");
        return Ok(());
    }

    println!("=== tul-plan status ({}) ===", path.display());
    let active_plans: Vec<_> = nb.plans.iter().filter(|p| p.status == "active").collect();
    println!("\nActive Plans ({}):", active_plans.len());
    for p in &active_plans {
        let total = nb
            .tasks
            .iter()
            .filter(|t| t.plan_id.as_deref() == Some(&p.id))
            .count();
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

    let unacked_human = unread_human_notes(&nb);
    if !unacked_human.is_empty() {
        println!("\nUnacked Human Notes ({}):", unacked_human.len());
        for n in &unacked_human {
            println!("  {} [{}] {}", n.id, n.kind, n.body);
        }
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

    let waiting_review: Vec<_> = nb
        .tasks
        .iter()
        .filter(|t| t.status == "waiting_review")
        .collect();
    if !waiting_review.is_empty() {
        println!("\nWaiting Review Tasks ({}):", waiting_review.len());
        for t in &waiting_review {
            println!(
                "  {} [{} / {}] ({}) {}",
                t.id,
                t.priority.to_uppercase(),
                t.owner,
                t.plan_id.as_deref().unwrap_or("-"),
                t.title
            );
        }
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

    if !compact {
        let completed_plans: Vec<_> = nb.plans.iter().filter(|p| p.status == "completed").collect();
        if !completed_plans.is_empty() {
            let summaries: Vec<String> = completed_plans
                .iter()
                .map(|p| {
                    let total = nb
                        .tasks
                        .iter()
                        .filter(|t| t.plan_id.as_deref() == Some(&p.id))
                        .count();
                    let done = nb
                        .tasks
                        .iter()
                        .filter(|t| t.plan_id.as_deref() == Some(&p.id) && t.status == "done")
                        .count();
                    format!("{} ({done}/{total})", p.id)
                })
                .collect();
            println!(
                "\nCompleted Plans ({}): {}",
                completed_plans.len(),
                summaries.join(", ")
            );
        }
    }

    let note_limit = if compact { 3 } else { 5 };
    println!("\nRecent Notes (last {note_limit}):");
    for n in nb.notes.iter().rev().take(note_limit) {
        let ack_tag = if n.author == "human" && !n.acked {
            " [UNACKED]"
        } else {
            ""
        };
        println!("  {} [{} / {}]{} {}", n.id, n.kind, n.author, ack_tag, n.body);
    }
    Ok(())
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
        println!(
            "{}",
            serde_json::to_string_pretty(&payload).map_err(|e| e.to_string())?
        );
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

fn contains_ci(haystack: &str, needle_lower: &str) -> bool {
    haystack.to_ascii_lowercase().contains(needle_lower)
}

fn cmd_search(path: &Path, args: &[String]) -> Result<(), String> {
    if args.is_empty() || has_help_flag(args) {
        println!("USAGE: tul-plan search <query> [--json]");
        return Ok(());
    }
    let mut query: Option<String> = None;
    let mut as_json = false;
    for a in args {
        match a.as_str() {
            "--json" => as_json = true,
            other if other.starts_with('-') => return Err(format!("Unknown search flag: {other}")),
            other => {
                if query.is_none() {
                    query = Some(other.to_string());
                } else {
                    query.as_mut().unwrap().push(' ');
                    query.as_mut().unwrap().push_str(other);
                }
            }
        }
    }
    let query = query.ok_or("Missing search query")?;
    let needle = query.to_ascii_lowercase();
    let nb = NotebookStore::load_or_default(path)?;

    let plans: Vec<_> = nb
        .plans
        .iter()
        .filter(|p| {
            contains_ci(&p.id, &needle)
                || contains_ci(&p.title, &needle)
                || contains_ci(&p.goal, &needle)
                || contains_ci(&p.crate_scope, &needle)
                || p.spec_path.as_deref().is_some_and(|s| contains_ci(s, &needle))
        })
        .collect();
    let tasks: Vec<_> = nb
        .tasks
        .iter()
        .filter(|t| {
            contains_ci(&t.id, &needle)
                || contains_ci(&t.title, &needle)
                || contains_ci(&t.description, &needle)
                || contains_ci(&t.crate_scope, &needle)
                || contains_ci(&t.verification, &needle)
                || contains_ci(&t.commit, &needle)
                || t.files.iter().any(|f| contains_ci(f, &needle))
        })
        .collect();
    let problems: Vec<_> = nb
        .problems
        .iter()
        .filter(|b| {
            contains_ci(&b.id, &needle)
                || contains_ci(&b.title, &needle)
                || contains_ci(&b.symptom, &needle)
                || contains_ci(&b.root_cause, &needle)
                || contains_ci(&b.workaround, &needle)
                || contains_ci(&b.resolution, &needle)
        })
        .collect();
    let notes: Vec<_> = nb
        .notes
        .iter()
        .filter(|n| {
            contains_ci(&n.id, &needle)
                || contains_ci(&n.kind, &needle)
                || contains_ci(&n.author, &needle)
                || contains_ci(&n.body, &needle)
        })
        .collect();

    if as_json {
        let payload = serde_json::json!({
            "query": query,
            "plans": plans,
            "tasks": tasks,
            "problems": problems,
            "notes": notes,
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&payload).map_err(|e| e.to_string())?
        );
        return Ok(());
    }

    let total = plans.len() + tasks.len() + problems.len() + notes.len();
    println!("Search results for '{}' ({total} match(es)):", query);
    if !plans.is_empty() {
        println!("\nPlans ({}):", plans.len());
        for p in &plans {
            println!("  {} [{}] {}", p.id, p.status, p.title);
        }
    }
    if !tasks.is_empty() {
        println!("\nTasks ({}):", tasks.len());
        for t in &tasks {
            println!(
                "  {} [{} / {}] ({}) {}",
                t.id,
                t.priority.to_uppercase(),
                t.status,
                t.plan_id.as_deref().unwrap_or("-"),
                t.title
            );
        }
    }
    if !problems.is_empty() {
        println!("\nProblems ({}):", problems.len());
        for b in &problems {
            println!(
                "  {} [{} / {}] {}",
                b.id,
                b.severity.to_uppercase(),
                b.status,
                b.title
            );
        }
    }
    if !notes.is_empty() {
        println!("\nNotes ({}):", notes.len());
        for n in &notes {
            let ack_tag = if n.author == "human" && !n.acked {
                " [UNACKED]"
            } else {
                ""
            };
            println!("  {} [{} / {}]{} {}", n.id, n.kind, n.author, ack_tag, n.body);
        }
    }
    Ok(())
}

fn print_plan_usage() {
    println!(
        "USAGE:
  tul-plan plan add --title <T> [--goal <G>] [--status active|draft] [--scope <S>] [--spec <DIR>] [--id-only|-q] [--json]
  tul-plan plan list [--status <S>] [--json]
  tul-plan plan show <ID> [--json]
  tul-plan plan update <ID> [--title <T>] [--goal <G>] [--status <S>] [--scope <S>] [--spec <DIR>] [--json]"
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
            let mut spec_path = None;
            let mut as_json = false;
            let mut id_only = false;
            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--title" => title = require_val(rest, &mut i, "--title")?,
                    "--goal" => goal = require_val(rest, &mut i, "--goal")?,
                    "--status" => status = require_val(rest, &mut i, "--status")?,
                    "--scope" => scope = require_val(rest, &mut i, "--scope")?,
                    "--spec" => spec_path = Some(require_val(rest, &mut i, "--spec")?),
                    "--json" => as_json = true,
                    "--id-only" | "-q" => id_only = true,
                    other => return Err(format!("Unknown flag: {other}")),
                }
                i += 1;
            }
            let plan = NotebookStore::update_locked(path, |nb| {
                nb.add_plan(title, goal, status, scope, spec_path)
            })?;
            if id_only {
                println!("{}", plan.id);
            } else if as_json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&plan).map_err(|e| e.to_string())?
                );
            } else {
                println!("Created plan {} [{}] {}", plan.id, plan.status, plan.title);
            }
            Ok(())
        }
        "list" => {
            let mut status_filter = None;
            let mut as_json = false;
            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--status" => {
                        status_filter =
                            Some(require_val(rest, &mut i, "--status")?.to_ascii_lowercase());
                    }
                    "--json" => as_json = true,
                    other => return Err(format!("Unknown flag: {other}")),
                }
                i += 1;
            }
            let nb = NotebookStore::load_or_default(path)?;
            let filtered: Vec<_> = nb
                .plans
                .iter()
                .filter(|p| status_filter.as_deref().is_none_or(|s| p.status == s))
                .cloned()
                .collect();
            if as_json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&filtered).map_err(|e| e.to_string())?
                );
            } else {
                for p in &filtered {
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
            let spec_files = plan
                .spec_path
                .as_deref()
                .map(|sp| spec_file_statuses(path, sp));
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
                    "spec_files": spec_files,
                    "tasks": tasks,
                    "problems": probs,
                    "notes": notes,
                });
                println!(
                    "{}",
                    serde_json::to_string_pretty(&payload).map_err(|e| e.to_string())?
                );
            } else {
                let done = tasks.iter().filter(|t| t.status == "done").count();
                println!("{} [{}] {}", plan.id, plan.status, plan.title);
                if !plan.crate_scope.is_empty() {
                    println!("Scope: {}", plan.crate_scope);
                }
                if let Some(ref sp) = plan.spec_path
                    && let Some(ref sf) = spec_files
                {
                    println!(
                        "Spec: {} (spec.md: {}, plan.md: {}, tasks.md: {})",
                        sp,
                        if sf.spec_md { "ok" } else { "missing" },
                        if sf.plan_md { "ok" } else { "missing" },
                        if sf.tasks_md { "ok" } else { "missing" }
                    );
                }
                if !plan.goal.is_empty() {
                    println!("Goal: {}", plan.goal);
                }
                println!("Tasks ({done}/{} done):", tasks.len());
                for t in &tasks {
                    println!(
                        "  {} [{} / {}] {}",
                        t.id,
                        t.priority.to_uppercase(),
                        t.status,
                        t.title
                    );
                }
                if !probs.is_empty() {
                    println!("Problems ({}):", probs.len());
                    for b in &probs {
                        println!(
                            "  {} [{} / {}] {}",
                            b.id,
                            b.severity.to_uppercase(),
                            b.status,
                            b.title
                        );
                    }
                }
                if !notes.is_empty() {
                    println!("Notes ({}):", notes.len());
                    for n in notes.iter().rev().take(10).rev() {
                        let ack_tag = if n.author == "human" && !n.acked {
                            " [UNACKED]"
                        } else {
                            ""
                        };
                        println!("  {} [{} / {}]{} {}", n.id, n.kind, n.author, ack_tag, n.body);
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
            let mut spec_path: Option<Option<String>> = None;
            let mut as_json = false;
            let mut i = 1;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--title" => title = Some(require_val(rest, &mut i, "--title")?),
                    "--goal" => goal = Some(require_val(rest, &mut i, "--goal")?),
                    "--status" => status = Some(require_val(rest, &mut i, "--status")?),
                    "--scope" => scope = Some(require_val(rest, &mut i, "--scope")?),
                    "--spec" => spec_path = Some(Some(require_val(rest, &mut i, "--spec")?)),
                    "--json" => as_json = true,
                    other => return Err(format!("Unknown flag: {other}")),
                }
                i += 1;
            }
            let plan = NotebookStore::update_locked(path, |nb| {
                nb.update_plan(&id, title, goal, status, scope, spec_path)
            })?;
            if as_json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&plan).map_err(|e| e.to_string())?
                );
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
  tul-plan task add --title <T> [--plan P-1] [--desc <D>] [--status todo] [--start] [--priority p1] [--owner agent] [--scope <S>] [--file <F>] [--files <csv>] [--depends-on <csv>] [--commit <sha|auto>] [--verify <V>] [--id-only|-q] [--json]
  tul-plan task list [--plan P-1] [--status <S|open>] [--priority <P>] [--owner <O>] [--query <Q>] [--json]
  tul-plan task show <ID> [--json]
  tul-plan task start <ID...> [--json]
  tul-plan task done <ID...> [--verify <V>] [--note <N>] [--file <F>] [--files <csv>] [--commit <sha|auto>] [--start-next] [--complete-plan] [--json]
  tul-plan task update <ID> [--status <S>] [--priority <P>] [--owner <O>] [--title <T>] [--desc <D>] [--scope <S>] [--files <csv>] [--depends-on <csv>] [--commit <sha|auto>] [--verify <V>] [--json]
  tul-plan task delete <ID>
  tul-plan task import --plan <P-ID> [--from <path>] [--dry-run] [--json]"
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
            let mut depends_on = Vec::new();
            let mut commit_raw = None;
            let mut as_json = false;
            let mut id_only = false;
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
                    "--files" => files.extend(parse_csv_items(&require_val(rest, &mut i, "--files")?)),
                    "--depends-on" => {
                        depends_on.extend(parse_csv_items(&require_val(rest, &mut i, "--depends-on")?));
                    }
                    "--commit" => commit_raw = Some(require_val(rest, &mut i, "--commit")?),
                    "--json" => as_json = true,
                    "--id-only" | "-q" => id_only = true,
                    other => return Err(format!("Unknown flag: {other}")),
                }
                i += 1;
            }
            // Resolve git commit BEFORE acquiring the notebook lock.
            let commit = resolve_commit_flag(commit_raw).unwrap_or_default();
            let task = NotebookStore::update_locked(path, |nb| {
                nb.add_task(
                    plan_id, title, desc, status, priority, owner, scope, files, depends_on,
                    commit, verify,
                )
            })?;
            if id_only {
                println!("{}", task.id);
            } else if as_json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&task).map_err(|e| e.to_string())?
                );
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
            let mut priority_filter = None;
            let mut owner_filter = None;
            let mut query_filter = None;
            let mut as_json = false;
            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--plan" => plan_filter = Some(require_val(rest, &mut i, "--plan")?),
                    "--status" => {
                        status_filter =
                            Some(require_val(rest, &mut i, "--status")?.to_ascii_lowercase());
                    }
                    "--priority" => {
                        priority_filter =
                            Some(require_val(rest, &mut i, "--priority")?.to_ascii_lowercase());
                    }
                    "--owner" => {
                        owner_filter =
                            Some(require_val(rest, &mut i, "--owner")?.to_ascii_lowercase());
                    }
                    "--query" => {
                        query_filter =
                            Some(require_val(rest, &mut i, "--query")?.to_ascii_lowercase());
                    }
                    "--json" => as_json = true,
                    other => return Err(format!("Unknown flag: {other}")),
                }
                i += 1;
            }
            let nb = NotebookStore::load_or_default(path)?;
            let filtered: Vec<_> = nb
                .tasks
                .iter()
                .filter(|t| {
                    plan_filter
                        .as_deref()
                        .is_none_or(|p| t.plan_id.as_deref() == Some(p))
                })
                .filter(|t| match status_filter.as_deref() {
                    None => true,
                    Some("open") => t.status != "done",
                    Some(s) => t.status == s,
                })
                .filter(|t| priority_filter.as_deref().is_none_or(|p| t.priority == p))
                .filter(|t| owner_filter.as_deref().is_none_or(|o| t.owner == o))
                .filter(|t| {
                    query_filter.as_deref().is_none_or(|q| {
                        contains_ci(&t.id, q)
                            || contains_ci(&t.title, q)
                            || contains_ci(&t.description, q)
                            || contains_ci(&t.crate_scope, q)
                            || contains_ci(&t.verification, q)
                    })
                })
                .cloned()
                .collect();
            if as_json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&filtered).map_err(|e| e.to_string())?
                );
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
                println!(
                    "{}",
                    serde_json::to_string_pretty(&payload).map_err(|e| e.to_string())?
                );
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
                if !task.depends_on.is_empty() {
                    println!("Depends On: {}", task.depends_on.join(", "));
                }
                if !task.files.is_empty() {
                    println!("Files: {}", task.files.join(", "));
                }
                if !task.commit.is_empty() {
                    println!("Commit: {}", task.commit);
                }
                if !task.verification.is_empty() {
                    println!("Verification: {}", task.verification);
                }
                if !probs.is_empty() {
                    println!("Problems ({}):", probs.len());
                    for b in &probs {
                        println!(
                            "  {} [{} / {}] {}",
                            b.id,
                            b.severity.to_uppercase(),
                            b.status,
                            b.title
                        );
                    }
                }
                if !notes.is_empty() {
                    println!("Notes ({}):", notes.len());
                    for n in &notes {
                        let ack_tag = if n.author == "human" && !n.acked {
                            " [UNACKED]"
                        } else {
                            ""
                        };
                        println!("  {} [{} / {}]{} {}", n.id, n.kind, n.author, ack_tag, n.body);
                    }
                }
            }
            Ok(())
        }
        "start" => {
            let mut ids = Vec::new();
            let mut as_json = false;
            for a in rest {
                match a.as_str() {
                    "--json" => as_json = true,
                    other if other.starts_with('-') => return Err(format!("Unknown flag: {other}")),
                    other => ids.push(other.to_string()),
                }
            }
            if ids.is_empty() {
                return Err("Missing task ID".into());
            }
            let updated = NotebookStore::update_locked(path, |nb| {
                // Atomic validation before mutating any task.
                for id in &ids {
                    nb.ensure_task_exists(id)?;
                }
                let mut out = Vec::with_capacity(ids.len());
                for id in &ids {
                    out.push(nb.update_task(
                        id,
                        None,
                        None,
                        None,
                        Some("in_progress".into()),
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                    )?);
                }
                Ok(out)
            })?;
            if as_json {
                if updated.len() == 1 {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&updated[0]).map_err(|e| e.to_string())?
                    );
                } else {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&updated).map_err(|e| e.to_string())?
                    );
                }
            } else {
                for task in &updated {
                    println!("Started task {} [{}]", task.id, task.title);
                }
            }
            Ok(())
        }
        "done" => {
            let mut ids = Vec::new();
            let mut verify = None;
            let mut note_body = None;
            let mut files: Option<Vec<String>> = None;
            let mut commit_raw = None;
            let mut start_next = false;
            let mut complete_plan = false;
            let mut as_json = false;
            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--verify" => verify = Some(require_val(rest, &mut i, "--verify")?),
                    "--note" => note_body = Some(require_val(rest, &mut i, "--note")?),
                    "--file" => {
                        let val = require_val(rest, &mut i, "--file")?;
                        files.get_or_insert_with(Vec::new).push(val);
                    }
                    "--files" => {
                        let items = parse_csv_items(&require_val(rest, &mut i, "--files")?);
                        files.get_or_insert_with(Vec::new).extend(items);
                    }
                    "--commit" => commit_raw = Some(require_val(rest, &mut i, "--commit")?),
                    "--start-next" => start_next = true,
                    "--complete-plan" => complete_plan = true,
                    "--json" => as_json = true,
                    other if other.starts_with('-') => return Err(format!("Unknown flag: {other}")),
                    other => ids.push(other.to_string()),
                }
                i += 1;
            }
            if ids.is_empty() {
                return Err("Missing task ID".into());
            }
            // Resolve git commit BEFORE acquiring the notebook lock.
            let commit = resolve_commit_flag(commit_raw);
            let res = NotebookStore::update_locked(path, |nb| {
                nb.complete_tasks_batch(
                    &ids,
                    verify,
                    note_body,
                    files,
                    commit,
                    complete_plan,
                    start_next,
                )
            })?;
            if as_json {
                if ids.len() == 1 && !start_next && !complete_plan {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&res.updated_tasks[0])
                            .map_err(|e| e.to_string())?
                    );
                } else {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&res).map_err(|e| e.to_string())?
                    );
                }
            } else {
                for (idx, task) in res.updated_tasks.iter().enumerate() {
                    if idx == 0
                        && let Some(ref n) = res.added_note
                    {
                        println!(
                            "Completed task {} [{}] + logged {}",
                            task.id, task.title, n.id
                        );
                    } else {
                        println!("Completed task {} [{}]", task.id, task.title);
                    }
                }
                if let Some(ref p) = res.completed_plan {
                    println!("Completed plan {} [{}]", p.id, p.title);
                } else if !complete_plan {
                    // Preserve friendly hint when the last task in an active plan is done.
                    if let Ok(nb) = NotebookStore::load_or_default(path)
                        && let Some(ref pid) = res.updated_tasks.first().and_then(|t| t.plan_id.clone())
                    {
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
                            if !plan_tasks.is_empty() && plan_tasks.iter().all(|t| t.status == "done")
                            {
                                println!(
                                    "Hint: all {} tasks in {pid} are done — run `tul-plan plan update {pid} --status completed`",
                                    plan_tasks.len()
                                );
                            }
                        }
                    }
                }
                if let Some(ref next) = res.started_next {
                    println!("Started next task {} [{}]", next.id, next.title);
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
            let mut files: Option<Vec<String>> = None;
            let mut depends_on: Option<Vec<String>> = None;
            let mut commit_raw = None;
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
                    "--file" => {
                        let val = require_val(rest, &mut i, "--file")?;
                        files.get_or_insert_with(Vec::new).push(val);
                    }
                    "--files" => {
                        let items = parse_csv_items(&require_val(rest, &mut i, "--files")?);
                        files.get_or_insert_with(Vec::new).extend(items);
                    }
                    "--depends-on" => {
                        let val = require_val(rest, &mut i, "--depends-on")?;
                        depends_on.get_or_insert_with(Vec::new).extend(parse_csv_items(&val));
                    }
                    "--commit" => commit_raw = Some(require_val(rest, &mut i, "--commit")?),
                    "--json" => as_json = true,
                    other => return Err(format!("Unknown flag: {other}")),
                }
                i += 1;
            }
            let commit = resolve_commit_flag(commit_raw);
            let task = NotebookStore::update_locked(path, |nb| {
                nb.update_task(
                    &id, None, title, desc, status, priority, owner, scope, files, depends_on,
                    commit, verify,
                )
            })?;
            if as_json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&task).map_err(|e| e.to_string())?
                );
            } else {
                println!("Updated task {} [{}] {}", task.id, task.status, task.title);
            }
            Ok(())
        }
        "delete" => {
            let id = rest.first().ok_or("Missing task ID")?.clone();
            let cleaned_deps = NotebookStore::update_locked(path, |nb| nb.delete_task(&id))?;
            if cleaned_deps > 0 {
                println!("Deleted task {id} (cleaned depends_on ref from {cleaned_deps} task(s))");
            } else {
                println!("Deleted task {id}");
            }
            Ok(())
        }
        "import" => {
            let mut plan_id = None;
            let mut from_path = None;
            let mut dry_run = false;
            let mut as_json = false;
            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--plan" => plan_id = Some(require_val(rest, &mut i, "--plan")?),
                    "--from" => from_path = Some(require_val(rest, &mut i, "--from")?),
                    "--dry-run" => dry_run = true,
                    "--json" => as_json = true,
                    other => return Err(format!("Unknown flag: {other}")),
                }
                i += 1;
            }
            let plan_id = plan_id.ok_or("Missing required --plan <P-ID>")?;
            // Resolve and read tasks.md BEFORE acquiring the notebook lock.
            let md_path: PathBuf = if let Some(custom) = from_path {
                PathBuf::from(custom)
            } else {
                let nb_ro = NotebookStore::load_or_default(path)?;
                let plan = nb_ro
                    .plans
                    .iter()
                    .find(|p| p.id == plan_id)
                    .ok_or_else(|| format!("Plan '{plan_id}' not found"))?;
                let sp = plan.spec_path.as_deref().ok_or_else(|| {
                    format!(
                        "Plan '{plan_id}' has no spec_path. Pass --from <path> or run `tul-plan plan update {plan_id} --spec <dir>`."
                    )
                })?;
                resolve_spec_dir(path, sp).join("tasks.md")
            };
            if !md_path.is_file() {
                return Err(format!("Tasks markdown not found: {}", md_path.display()));
            }
            let markdown = fs::read_to_string(&md_path)
                .map_err(|e| format!("Failed to read {}: {e}", md_path.display()))?;

            let report = if dry_run {
                let mut nb = NotebookStore::load_or_default(path)?;
                import_tasks_from_markdown(&mut nb, &plan_id, &markdown, true)?
            } else {
                NotebookStore::update_locked(path, |nb| {
                    import_tasks_from_markdown(nb, &plan_id, &markdown, false)
                })?
            };

            if as_json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?
                );
            } else {
                let prefix = if dry_run { "[dry-run] Would import" } else { "Imported" };
                println!(
                    "{prefix} {} task(s) into {} ({} skipped) from {}",
                    report.added.len(),
                    plan_id,
                    report.skipped.len(),
                    md_path.display()
                );
                for t in &report.added {
                    println!("  + {} [{}] {}", t.id, t.status, t.title);
                }
            }
            Ok(())
        }
        other => Err(format!("Unknown task subcommand: {other}")),
    }
}

fn print_problem_usage() {
    println!(
        "USAGE:
  tul-plan problem add --title <T> [--plan P-1] [--task T-1] [--symptom <S>] [--root-cause <R>] [--severity high] [--id-only|-q] [--json]
  tul-plan problem list [--plan P-1] [--task T-1] [--status open|investigating|resolved] [--severity <Sev>] [--query <Q>] [--json]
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
            let mut id_only = false;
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
                    "--id-only" | "-q" => id_only = true,
                    other => return Err(format!("Unknown flag: {other}")),
                }
                i += 1;
            }
            let prob = NotebookStore::update_locked(path, |nb| {
                nb.add_problem(
                    plan_id, task_id, title, symptom, root_cause, workaround, severity, status,
                )
            })?;
            if id_only {
                println!("{}", prob.id);
            } else if as_json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&prob).map_err(|e| e.to_string())?
                );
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
            let mut plan_filter = None;
            let mut task_filter = None;
            let mut status_filter = None;
            let mut severity_filter = None;
            let mut query_filter = None;
            let mut as_json = false;
            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--plan" => plan_filter = Some(require_val(rest, &mut i, "--plan")?),
                    "--task" => task_filter = Some(require_val(rest, &mut i, "--task")?),
                    "--status" => {
                        status_filter =
                            Some(require_val(rest, &mut i, "--status")?.to_ascii_lowercase());
                    }
                    "--severity" => {
                        severity_filter =
                            Some(require_val(rest, &mut i, "--severity")?.to_ascii_lowercase());
                    }
                    "--query" => {
                        query_filter =
                            Some(require_val(rest, &mut i, "--query")?.to_ascii_lowercase());
                    }
                    "--json" => as_json = true,
                    other => return Err(format!("Unknown flag: {other}")),
                }
                i += 1;
            }
            let nb = NotebookStore::load_or_default(path)?;
            let filtered: Vec<_> = nb
                .problems
                .iter()
                .filter(|b| {
                    plan_filter
                        .as_deref()
                        .is_none_or(|p| b.plan_id.as_deref() == Some(p))
                })
                .filter(|b| {
                    task_filter
                        .as_deref()
                        .is_none_or(|t| b.task_id.as_deref() == Some(t))
                })
                .filter(|b| status_filter.as_deref().is_none_or(|s| b.status == s))
                .filter(|b| severity_filter.as_deref().is_none_or(|s| b.severity == s))
                .filter(|b| {
                    query_filter.as_deref().is_none_or(|q| {
                        contains_ci(&b.id, q)
                            || contains_ci(&b.title, q)
                            || contains_ci(&b.symptom, q)
                            || contains_ci(&b.root_cause, q)
                            || contains_ci(&b.workaround, q)
                            || contains_ci(&b.resolution, q)
                    })
                })
                .cloned()
                .collect();
            if as_json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&filtered).map_err(|e| e.to_string())?
                );
            } else {
                for b in &filtered {
                    println!(
                        "{} [{} / {}] {}",
                        b.id,
                        b.severity.to_uppercase(),
                        b.status,
                        b.title
                    );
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
                println!(
                    "{}",
                    serde_json::to_string_pretty(prob).map_err(|e| e.to_string())?
                );
            } else {
                println!(
                    "{} [{} / {}] {}",
                    prob.id,
                    prob.severity.to_uppercase(),
                    prob.status,
                    prob.title
                );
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
            let mut status = if sub == "resolve" {
                Some("resolved".to_string())
            } else {
                None
            };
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
            let prob = NotebookStore::update_locked(path, |nb| {
                nb.update_problem(
                    &id, None, None, root_cause, workaround, resolution, severity, status,
                )
            })?;
            if as_json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&prob).map_err(|e| e.to_string())?
                );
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
  tul-plan note add --body <TEXT> [--kind decision|progress|discovery|question|handoff] [--author agent|human] [--plan P-1] [--task T-1] [--id-only|-q] [--json]
  tul-plan note list [--plan P-1] [--task T-1] [--author <A>] [--kind <K>] [--unacked] [--query <Q>] [--limit N] [--json]
  tul-plan note ack <N-ID...> [--all] [--json]"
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
            let mut id_only = false;
            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--plan" => plan_id = Some(require_val(rest, &mut i, "--plan")?),
                    "--task" => task_id = Some(require_val(rest, &mut i, "--task")?),
                    "--author" => author = require_val(rest, &mut i, "--author")?,
                    "--kind" => kind = require_val(rest, &mut i, "--kind")?,
                    "--body" => body = require_val(rest, &mut i, "--body")?,
                    "--json" => as_json = true,
                    "--id-only" | "-q" => id_only = true,
                    other => return Err(format!("Unknown flag: {other}")),
                }
                i += 1;
            }
            let note = NotebookStore::update_locked(path, |nb| {
                nb.add_note(plan_id, task_id, author, kind, body)
            })?;
            if id_only {
                println!("{}", note.id);
            } else if as_json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&note).map_err(|e| e.to_string())?
                );
            } else {
                println!("Added note {} [{} / {}]", note.id, note.kind, note.author);
            }
            Ok(())
        }
        "list" => {
            let mut limit: usize = 20;
            let mut plan_filter = None;
            let mut task_filter = None;
            let mut author_filter = None;
            let mut kind_filter = None;
            let mut unacked_only = false;
            let mut query_filter = None;
            let mut as_json = false;
            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--limit" => {
                        let v = require_val(rest, &mut i, "--limit")?;
                        limit = v.parse().map_err(|_| format!("Invalid --limit '{v}'"))?;
                    }
                    "--plan" => plan_filter = Some(require_val(rest, &mut i, "--plan")?),
                    "--task" => task_filter = Some(require_val(rest, &mut i, "--task")?),
                    "--author" => {
                        author_filter =
                            Some(require_val(rest, &mut i, "--author")?.to_ascii_lowercase());
                    }
                    "--kind" => {
                        kind_filter =
                            Some(require_val(rest, &mut i, "--kind")?.to_ascii_lowercase());
                    }
                    "--unacked" => unacked_only = true,
                    "--query" => {
                        query_filter =
                            Some(require_val(rest, &mut i, "--query")?.to_ascii_lowercase());
                    }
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
                .filter(|n| {
                    plan_filter
                        .as_deref()
                        .is_none_or(|p| n.plan_id.as_deref() == Some(p))
                })
                .filter(|n| {
                    task_filter
                        .as_deref()
                        .is_none_or(|t| n.task_id.as_deref() == Some(t))
                })
                .filter(|n| author_filter.as_deref().is_none_or(|a| n.author == a))
                .filter(|n| kind_filter.as_deref().is_none_or(|k| n.kind == k))
                .filter(|n| !unacked_only || !n.acked)
                .filter(|n| {
                    query_filter.as_deref().is_none_or(|q| {
                        contains_ci(&n.id, q)
                            || contains_ci(&n.body, q)
                            || contains_ci(&n.kind, q)
                            || contains_ci(&n.author, q)
                    })
                })
                .take(limit)
                .cloned()
                .collect();
            notes.reverse();
            if as_json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&notes).map_err(|e| e.to_string())?
                );
            } else {
                for n in &notes {
                    let ack_tag = if n.author == "human" && !n.acked {
                        " [UNACKED]"
                    } else {
                        ""
                    };
                    println!(
                        "{} [{} / {}]{} ({}) {}",
                        n.id, n.kind, n.author, ack_tag, n.created_at, n.body
                    );
                }
            }
            Ok(())
        }
        "ack" => {
            let mut ids = Vec::new();
            let mut all = false;
            let mut as_json = false;
            for a in rest {
                match a.as_str() {
                    "--all" => all = true,
                    "--json" => as_json = true,
                    other if other.starts_with('-') => return Err(format!("Unknown flag: {other}")),
                    other => ids.push(other.to_string()),
                }
            }
            if !all && ids.is_empty() {
                return Err("Missing note ID (or pass --all)".into());
            }
            let acked = NotebookStore::update_locked(path, |nb| {
                let target_ids = if all {
                    nb.notes
                        .iter()
                        .filter(|n| n.author == "human" && !n.acked)
                        .map(|n| n.id.clone())
                        .collect()
                } else {
                    ids
                };
                if all && target_ids.is_empty() {
                    return Ok(Vec::new());
                }
                nb.ack_notes(&target_ids)
            })?;
            if as_json {
                if !all && acked.len() == 1 {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&acked[0]).map_err(|e| e.to_string())?
                    );
                } else {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&acked).map_err(|e| e.to_string())?
                    );
                }
            } else if acked.is_empty() {
                println!("No unacked human notes to acknowledge.");
            } else {
                let names: Vec<_> = acked.iter().map(|n| n.id.as_str()).collect();
                println!("Acknowledged {} note(s): {}", acked.len(), names.join(", "));
            }
            Ok(())
        }
        other => Err(format!("Unknown note subcommand: {other}")),
    }
}

fn print_spec_usage() {
    println!(
        "USAGE:
  tul-plan spec sync <P-ID> [--dry-run] [--json]
  tul-plan spec check [P-ID] [--json]"
    );
}

fn cmd_spec(path: &Path, args: &[String]) -> Result<RunOutcome, String> {
    if args.is_empty() || args[0] == "--help" || args[0] == "-h" {
        print_spec_usage();
        return Ok(RunOutcome::Ok);
    }
    let sub = args[0].as_str();
    let rest = &args[1..];
    if has_help_flag(rest) {
        print_spec_usage();
        return Ok(RunOutcome::Ok);
    }
    match sub {
        "sync" => {
            let mut plan_id = None;
            let mut dry_run = false;
            let mut as_json = false;
            for a in rest {
                match a.as_str() {
                    "--dry-run" => dry_run = true,
                    "--json" => as_json = true,
                    other if other.starts_with('-') => return Err(format!("Unknown flag: {other}")),
                    other => {
                        if plan_id.is_none() {
                            plan_id = Some(other.to_string());
                        } else {
                            return Err(format!("Unexpected argument: {other}"));
                        }
                    }
                }
            }
            let plan_id = plan_id.ok_or("Missing plan ID")?;
            let nb = NotebookStore::load_or_default(path)?;
            let plan = nb
                .plans
                .iter()
                .find(|p| p.id == plan_id)
                .ok_or_else(|| format!("Plan '{plan_id}' not found"))?;
            let spec_path = plan.spec_path.as_deref().ok_or_else(|| {
                format!(
                    "Plan '{plan_id}' has no spec_path configured. Run `tul-plan plan update {plan_id} --spec <dir>`."
                )
            })?;
            let spec_dir = resolve_spec_dir(path, spec_path);
            let tasks_md_path = spec_dir.join("tasks.md");
            if !tasks_md_path.is_file() {
                return Err(format!("Tasks markdown not found: {}", tasks_md_path.display()));
            }
            let raw_tasks = fs::read_to_string(&tasks_md_path)
                .map_err(|e| format!("Failed to read {}: {e}", tasks_md_path.display()))?;
            let (updated_tasks, tasks_report) =
                sync_spec_tasks_markdown(&nb, &plan_id, &raw_tasks)?;
            let tasks_changed = updated_tasks != raw_tasks;

            let spec_md_path = spec_dir.join("spec.md");
            let mut spec_changed = false;
            let mut updated_spec = None;
            if spec_md_path.is_file() {
                let raw_spec = fs::read_to_string(&spec_md_path)
                    .map_err(|e| format!("Failed to read {}: {e}", spec_md_path.display()))?;
                let (new_spec, changed) = sync_spec_status_header(&raw_spec, &plan.status);
                spec_changed = changed;
                updated_spec = Some(new_spec);
            }

            if !dry_run {
                if tasks_changed {
                    write_file_atomic(&tasks_md_path, &updated_tasks)?;
                }
                if spec_changed
                    && let Some(ref content) = updated_spec
                {
                    write_file_atomic(&spec_md_path, content)?;
                }
            }

            if as_json {
                let payload = serde_json::json!({
                    "plan_id": plan_id,
                    "dry_run": dry_run,
                    "spec_path": spec_path,
                    "tasks_changed": tasks_changed,
                    "spec_status_changed": spec_changed,
                    "tasks": tasks_report,
                });
                println!(
                    "{}",
                    serde_json::to_string_pretty(&payload).map_err(|e| e.to_string())?
                );
            } else {
                let prefix = if dry_run { "[dry-run] Would sync" } else { "Synced" };
                println!(
                    "{prefix} {} ({}): matched={} checkboxes_updated={} ids_annotated={} spec_status_updated={} unmatched={}",
                    plan_id,
                    spec_path,
                    tasks_report.matched,
                    tasks_report.updated_checkboxes,
                    tasks_report.annotated_ids,
                    spec_changed,
                    tasks_report.unmatched.len()
                );
            }
            Ok(RunOutcome::Ok)
        }
        "check" => {
            let mut plan_id = None;
            let mut as_json = false;
            for a in rest {
                match a.as_str() {
                    "--json" => as_json = true,
                    other if other.starts_with('-') => return Err(format!("Unknown flag: {other}")),
                    other => {
                        if plan_id.is_none() {
                            plan_id = Some(other.to_string());
                        } else {
                            return Err(format!("Unexpected argument: {other}"));
                        }
                    }
                }
            }
            let nb = NotebookStore::load_or_default(path)?;
            let report = check_spec_drift(&nb, path, plan_id.as_deref())?;
            if as_json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?
                );
            } else if report.issues.is_empty() {
                println!(
                    "Spec check clean: {} plan(s) checked, 0 drift issue(s).",
                    report.checked_plans
                );
            } else {
                println!(
                    "Spec check found {} drift issue(s) across {} plan(s):",
                    report.issues.len(),
                    report.checked_plans
                );
                for issue in &report.issues {
                    println!("  [{} / {}] {}", issue.plan_id, issue.kind, issue.message);
                }
            }
            if report.issues.is_empty() {
                Ok(RunOutcome::Ok)
            } else {
                Ok(RunOutcome::ExitCode(1))
            }
        }
        other => Err(format!("Unknown spec subcommand: {other}")),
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
        NotebookStore::update_locked(path, |_| Ok(()))?;
    }
    server::serve(&host, port, path)
}

fn main() {
    match run() {
        Ok(RunOutcome::Ok) => {}
        Ok(RunOutcome::ExitCode(code)) => std::process::exit(code),
        Err(e) => {
            eprintln!("tul-plan error: {e}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::{handle_request, parse_http_request};
    use crate::store::Notebook;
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
        let mut nb = Notebook::new("tul-native".into());
        let p = nb
            .add_plan(
                "Phase 0".into(),
                "Fix P0s".into(),
                "active".into(),
                "tul-ctl".into(),
                Some("specs/demo".into()),
            )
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
                vec![],
                "abc1234".into(),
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
        nb.add_note(
            Some(p.id),
            Some(t.id.clone()),
            "human".into(),
            "decision".into(),
            "Prioritize now".into(),
        )
        .unwrap();

        NotebookStore::save_atomic(&path, &nb).unwrap();
        let reloaded = NotebookStore::load_or_default(&path).unwrap();
        assert_eq!(reloaded.plans.len(), 1);
        assert_eq!(reloaded.plans[0].spec_path.as_deref(), Some("specs/demo"));
        assert_eq!(reloaded.tasks.len(), 1);
        assert_eq!(reloaded.tasks[0].commit, "abc1234");
        assert_eq!(reloaded.problems.len(), 1);
        assert_eq!(reloaded.notes.len(), 1);
        assert!(!reloaded.notes[0].acked);
        assert_eq!(b.id, "B-1");
        assert!(reloaded.render_markdown().contains("Fix argv token"));
        assert!(reloaded.render_markdown().contains("specs/demo"));
        assert!(reloaded.render_markdown().contains("[UNACKED]"));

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
        let mut nb = Notebook::new("tul-native".into());
        let p_done = nb
            .add_plan("Old".into(), "Done".into(), "completed".into(), "core".into(), None)
            .unwrap();
        let p_active = nb
            .add_plan("Active".into(), "Ship".into(), "active".into(), "tul-ctl".into(), None)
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
            vec![],
            "".into(),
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
            vec![],
            "".into(),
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
            vec![],
            "".into(),
            "".into(),
        )
        .unwrap();

        let next = select_next_tasks(&nb);
        assert_eq!(next.len(), 2);
        assert_eq!(next[0].title, "High priority");

        let n1 = nb
            .add_note(
                Some(p_active.id.clone()),
                None,
                "human".into(),
                "question".into(),
                "Old Q".into(),
            )
            .unwrap();
        nb.add_note(
            Some(p_active.id.clone()),
            None,
            "agent".into(),
            "progress".into(),
            "Answered".into(),
        )
        .unwrap();
        let n3 = nb
            .add_note(
                Some(p_active.id),
                None,
                "human".into(),
                "decision".into(),
                "New decision".into(),
            )
            .unwrap();
        // Explicit ack semantics: both human notes remain unacked until explicitly acked.
        let unread = unread_human_notes(&nb);
        assert_eq!(unread.len(), 2);
        assert_eq!(unread[0].id, n1.id);
        assert_eq!(unread[1].id, n3.id);

        nb.ack_notes(&[n1.id]).unwrap();
        let unread_after = unread_human_notes(&nb);
        assert_eq!(unread_after.len(), 1);
        assert_eq!(unread_after[0].body, "New decision");
    }

    #[test]
    fn task_start_and_done_with_note_updates_notebook() {
        let path = temp_nb_path("start-done");
        let mut nb = Notebook::new("tul-native".into());
        let p = nb
            .add_plan("Phase 3".into(), "Polish".into(), "active".into(), "tul-ctl".into(), None)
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
                vec![],
                "".into(),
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

    #[test]
    fn legacy_note_ack_migration_is_position_aware() {
        let path = temp_nb_path("legacy-ack");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let legacy_json = r#"{
  "version": 1,
  "project": "tul-native",
  "next_plan_id": 2,
  "next_task_id": 1,
  "next_problem_id": 1,
  "next_note_id": 4,
  "plans": [],
  "tasks": [],
  "problems": [],
  "notes": [
    {"id": "N-1", "plan_id": null, "task_id": null, "author": "human", "kind": "question", "body": "Old Q", "created_at": "2026-01-01T00:00:00Z"},
    {"id": "N-2", "plan_id": null, "task_id": null, "author": "agent", "kind": "progress", "body": "Answered", "created_at": "2026-01-01T01:00:00Z"},
    {"id": "N-3", "plan_id": null, "task_id": null, "author": "human", "kind": "decision", "body": "Unread instruction", "created_at": "2026-01-01T02:00:00Z"}
  ]
}"#;
        fs::write(&path, legacy_json).unwrap();
        let nb = NotebookStore::load_or_default(&path).unwrap();
        assert!(nb.notes[0].acked, "legacy human note before last agent note should be acked");
        assert!(nb.notes[1].acked, "agent note should be acked");
        assert!(!nb.notes[2].acked, "legacy human note after last agent note must remain unacked");
        let unread = unread_human_notes(&nb);
        assert_eq!(unread.len(), 1);
        assert_eq!(unread[0].id, "N-3");
        let _ = fs::remove_dir_all(path.parent().unwrap().parent().unwrap());
    }

    #[test]
    fn waiting_review_and_depends_on_validation_and_cleanup() {
        let mut nb = Notebook::new("tul-native".into());
        let p = nb
            .add_plan("Deps".into(), "Test deps".into(), "active".into(), "tul-plan".into(), None)
            .unwrap();
        let t1 = nb
            .add_task(
                Some(p.id.clone()),
                "Spec awaiting review".into(),
                "".into(),
                "waiting_review".into(),
                "p0".into(),
                "human".into(),
                "".into(),
                vec![],
                vec![],
                "".into(),
                "".into(),
            )
            .unwrap();
        let t2 = nb
            .add_task(
                Some(p.id.clone()),
                "Implement after review".into(),
                "".into(),
                "todo".into(),
                "p1".into(),
                "agent".into(),
                "".into(),
                vec![],
                vec![t1.id.clone()],
                "".into(),
                "".into(),
            )
            .unwrap();
        let t3 = nb
            .add_task(
                Some(p.id),
                "Unblocked task".into(),
                "".into(),
                "todo".into(),
                "p2".into(),
                "agent".into(),
                "".into(),
                vec![],
                vec![],
                "".into(),
                "".into(),
            )
            .unwrap();

        // t1 is waiting_review (excluded), t2 depends on t1 (excluded), only t3 is selectable.
        let next = select_next_tasks(&nb);
        assert_eq!(next.len(), 1);
        assert_eq!(next[0].id, t3.id);

        // Self-dependency rejected.
        assert!(
            nb.update_task(&t1.id, None, None, None, None, None, None, None, None, Some(vec![t1.id.clone()]), None, None)
                .is_err()
        );
        // Cycle T-1 -> T-2 -> T-1 rejected.
        assert!(
            nb.update_task(&t1.id, None, None, None, None, None, None, None, None, Some(vec![t2.id.clone()]), None, None)
                .is_err()
        );
        // Nonexistent dependency rejected.
        assert!(
            nb.update_task(&t3.id, None, None, None, None, None, None, None, None, Some(vec!["T-999".into()]), None, None)
                .is_err()
        );

        // Once t1 is done, t2 becomes selectable and outranks t3 (p1 vs p2).
        nb.update_task(&t1.id, None, None, None, Some("done".into()), None, None, None, None, None, None, None)
            .unwrap();
        let next_after = select_next_tasks(&nb);
        assert_eq!(next_after.len(), 2);
        assert_eq!(next_after[0].id, t2.id);

        // Deleting t1 cleans dangling reference from t2.
        let cleaned = nb.delete_task(&t1.id).unwrap();
        assert_eq!(cleaned, 1);
        assert!(nb.tasks.iter().find(|t| t.id == t2.id).unwrap().depends_on.is_empty());
    }

    #[test]
    fn batch_done_atomicity_start_next_and_complete_plan() {
        let path = temp_nb_path("batch");
        let mut nb = Notebook::new("tul-native".into());
        let p = nb
            .add_plan("Wave".into(), "Ship wave".into(), "active".into(), "tul-plan".into(), None)
            .unwrap();
        let t1 = nb
            .add_task(Some(p.id.clone()), "One".into(), "".into(), "todo".into(), "p1".into(), "agent".into(), "".into(), vec![], vec![], "".into(), "".into())
            .unwrap();
        let t2 = nb
            .add_task(Some(p.id.clone()), "Two".into(), "".into(), "todo".into(), "p1".into(), "agent".into(), "".into(), vec![], vec![], "".into(), "".into())
            .unwrap();
        let t3 = nb
            .add_task(Some(p.id.clone()), "Three".into(), "".into(), "todo".into(), "p2".into(), "agent".into(), "".into(), vec![], vec![], "".into(), "".into())
            .unwrap();
        NotebookStore::save_atomic(&path, &nb).unwrap();

        // Atomic failure: nonexistent ID must not mutate T-1.
        assert!(cmd_task(&path, &["done".into(), t1.id.clone(), "T-999".into()]).is_err());
        assert_eq!(NotebookStore::load_or_default(&path).unwrap().tasks[0].status, "todo");

        // Batch start T-1 and T-2.
        cmd_task(&path, &["start".into(), t1.id.clone(), t2.id.clone()]).unwrap();
        let after_start = NotebookStore::load_or_default(&path).unwrap();
        assert_eq!(after_start.tasks[0].status, "in_progress");
        assert_eq!(after_start.tasks[1].status, "in_progress");

        // Batch done T-1 T-2 with --start-next, --files, --commit, --complete-plan (should NOT close plan while T-3 is open).
        cmd_task(
            &path,
            &[
                "done".into(),
                t1.id.clone(),
                t2.id.clone(),
                "--verify".into(),
                "cargo test ok".into(),
                "--files".into(),
                "src/a.rs,src/b.rs".into(),
                "--commit".into(),
                "deadbee".into(),
                "--start-next".into(),
                "--complete-plan".into(),
            ],
        )
        .unwrap();
        let mid = NotebookStore::load_or_default(&path).unwrap();
        assert_eq!(mid.plans[0].status, "active");
        assert_eq!(mid.tasks[0].status, "done");
        assert_eq!(mid.tasks[0].files, vec!["src/a.rs", "src/b.rs"]);
        assert_eq!(mid.tasks[0].commit, "deadbee");
        assert_eq!(mid.tasks[1].status, "done");
        assert_eq!(mid.tasks[2].status, "in_progress");

        // Close final task with --complete-plan -> transitions plan to completed.
        cmd_task(
            &path,
            &["done".into(), t3.id, "--verify".into(), "ok".into(), "--complete-plan".into()],
        )
        .unwrap();
        let done = NotebookStore::load_or_default(&path).unwrap();
        assert_eq!(done.plans[0].status, "completed");

        let _ = fs::remove_dir_all(path.parent().unwrap().parent().unwrap());
    }

    #[test]
    fn filters_search_orient_status_compact_and_id_only() {
        let path = temp_nb_path("filters");
        cmd_plan(
            &path,
            &["add".into(), "--title".into(), "Alpha".into(), "--status".into(), "completed".into(), "--id-only".into()],
        )
        .unwrap();
        cmd_plan(
            &path,
            &["add".into(), "--title".into(), "Beta Solarized".into(), "--status".into(), "active".into(), "-q".into()],
        )
        .unwrap();
        cmd_task(
            &path,
            &["add".into(), "--plan".into(), "P-2".into(), "--title".into(), "Fix solarized contrast".into(), "--priority".into(), "p1".into(), "--owner".into(), "agent".into(), "--id-only".into()],
        )
        .unwrap();
        cmd_task(
            &path,
            &["add".into(), "--plan".into(), "P-2".into(), "--title".into(), "Done item".into(), "--priority".into(), "p1".into(), "--status".into(), "done".into(), "--id-only".into()],
        )
        .unwrap();
        cmd_problem(
            &path,
            &["add".into(), "--plan".into(), "P-2".into(), "--task".into(), "T-1".into(), "--title".into(), "Solarized badge clip".into(), "--severity".into(), "high".into(), "--id-only".into()],
        )
        .unwrap();
        cmd_note(
            &path,
            &["add".into(), "--plan".into(), "P-2".into(), "--author".into(), "human".into(), "--kind".into(), "question".into(), "--body".into(), "Check solarized token?".into(), "--id-only".into()],
        )
        .unwrap();

        cmd_task(
            &path,
            &["list".into(), "--plan".into(), "P-2".into(), "--priority".into(), "p1".into(), "--status".into(), "open".into(), "--owner".into(), "agent".into(), "--query".into(), "contrast".into()],
        )
        .unwrap();
        cmd_problem(
            &path,
            &["list".into(), "--plan".into(), "P-2".into(), "--task".into(), "T-1".into(), "--severity".into(), "high".into(), "--query".into(), "badge".into()],
        )
        .unwrap();
        cmd_note(
            &path,
            &["list".into(), "--plan".into(), "P-2".into(), "--author".into(), "human".into(), "--kind".into(), "question".into(), "--unacked".into(), "--query".into(), "token".into()],
        )
        .unwrap();
        cmd_search(&path, &["solarized".into(), "--json".into()]).unwrap();
        cmd_orient(&path, &["--json".into()]).unwrap();
        cmd_status(&path, &["--compact".into()]).unwrap();
        // Ack via CLI
        cmd_note(&path, &["ack".into(), "N-1".into()]).unwrap();
        assert!(unread_human_notes(&NotebookStore::load_or_default(&path).unwrap()).is_empty());

        let _ = fs::remove_dir_all(path.parent().unwrap().parent().unwrap());
    }

    #[test]
    fn spec_kit_import_sync_dry_run_and_drift_check() {
        let path = temp_nb_path("speckit");
        let root = path.parent().unwrap().parent().unwrap();
        let spec_dir = root.join("specs").join("demo");
        fs::create_dir_all(&spec_dir).unwrap();
        let spec_md_path = spec_dir.join("spec.md");
        let tasks_md_path = spec_dir.join("tasks.md");

        fs::write(
            &spec_md_path,
            "# Demo Spec\n\n**Status**: Draft\n\nProse stays untouched.\n",
        )
        .unwrap();
        let initial_tasks_md = "# Tasks\n\n## Wave A\n- [ ] Build `parser`\n  - [ ] Nested sub-bullet must be ignored\n- [x] Ship CLI\n";
        fs::write(&tasks_md_path, initial_tasks_md).unwrap();

        cmd_plan(
            &path,
            &[
                "add".into(),
                "--title".into(),
                "Demo Spec".into(),
                "--status".into(),
                "active".into(),
                "--spec".into(),
                "specs/demo".into(),
            ],
        )
        .unwrap();

        // Dry-run import must not mutate notebook.
        cmd_task(&path, &["import".into(), "--plan".into(), "P-1".into(), "--dry-run".into()]).unwrap();
        assert_eq!(NotebookStore::load_or_default(&path).unwrap().tasks.len(), 0);

        // Real import adds only the 2 top-level checklist items.
        cmd_task(&path, &["import".into(), "--plan".into(), "P-1".into()]).unwrap();
        let nb1 = NotebookStore::load_or_default(&path).unwrap();
        assert_eq!(nb1.tasks.len(), 2);
        assert_eq!(nb1.tasks[0].status, "todo");
        assert_eq!(nb1.tasks[1].status, "done");

        // Re-import is idempotent (0 duplicates).
        cmd_task(&path, &["import".into(), "--plan".into(), "P-1".into()]).unwrap();
        assert_eq!(NotebookStore::load_or_default(&path).unwrap().tasks.len(), 2);

        // Drift check detects spec.md Status mismatch (Draft vs Active).
        let drift_before = check_spec_drift(&nb1, &path, Some("P-1")).unwrap();
        assert_eq!(drift_before.issues.len(), 1);
        assert_eq!(drift_before.issues[0].kind, "status_mismatch");

        // Complete first task, then sync dry-run (no disk changes).
        cmd_task(&path, &["done".into(), "T-1".into(), "--complete-plan".into()]).unwrap();
        assert!(matches!(cmd_spec(&path, &["sync".into(), "P-1".into(), "--dry-run".into()]).unwrap(), RunOutcome::Ok));
        assert_eq!(fs::read_to_string(&tasks_md_path).unwrap(), initial_tasks_md);

        // Real sync updates [ ] -> [x], appends [T-*], updates Status -> Completed, keeps nested bullet intact.
        cmd_spec(&path, &["sync".into(), "P-1".into()]).unwrap();
        let synced_tasks = fs::read_to_string(&tasks_md_path).unwrap();
        assert!(synced_tasks.contains("- [x] Build `parser` [T-1]"));
        assert!(synced_tasks.contains("  - [ ] Nested sub-bullet must be ignored"));
        assert!(synced_tasks.contains("- [x] Ship CLI [T-2]"));
        let synced_spec = fs::read_to_string(&spec_md_path).unwrap();
        assert!(synced_spec.contains("**Status**: Completed"));
        assert!(synced_spec.contains("Prose stays untouched."));

        // Drift check is now completely clean (exit code 0).
        let nb2 = NotebookStore::load_or_default(&path).unwrap();
        let drift_after = check_spec_drift(&nb2, &path, Some("P-1")).unwrap();
        assert!(drift_after.issues.is_empty(), "expected no drift, got {:?}", drift_after.issues);
        assert!(matches!(cmd_spec(&path, &["check".into(), "P-1".into()]).unwrap(), RunOutcome::Ok));

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn http_note_ack_batch_done_and_extended_dtos() {
        let path = temp_nb_path("http-spec013");
        let lock = Mutex::new(());

        let r_plan = handle_request(
            "POST",
            "/api/plans",
            br#"{"title":"Spec 013","status":"active","spec_path":"specs/013"}"#,
            &path,
            &lock,
        );
        assert_eq!(r_plan.status_code, 200);
        let plan: store::Plan = serde_json::from_slice(&r_plan.body).unwrap();
        assert_eq!(plan.spec_path.as_deref(), Some("specs/013"));

        let r_t1 = handle_request(
            "POST",
            "/api/tasks",
            br#"{"plan_id":"P-1","title":"T1","priority":"p1"}"#,
            &path,
            &lock,
        );
        assert_eq!(r_t1.status_code, 200);

        let r_t2 = handle_request(
            "POST",
            "/api/tasks",
            br#"{"plan_id":"P-1","title":"T2","depends_on":["T-1"],"commit":"abc123"}"#,
            &path,
            &lock,
        );
        assert_eq!(r_t2.status_code, 200);
        let t2: store::Task = serde_json::from_slice(&r_t2.body).unwrap();
        assert_eq!(t2.depends_on, vec!["T-1"]);
        assert_eq!(t2.commit, "abc123");

        let r_batch = handle_request(
            "POST",
            "/api/tasks/batch-done",
            br#"{"ids":["T-1","T-2"],"verification":"ok","complete_plan":true}"#,
            &path,
            &lock,
        );
        assert_eq!(r_batch.status_code, 200);
        let v: serde_json::Value = serde_json::from_slice(&r_batch.body).unwrap();
        assert_eq!(v["updated_tasks"].as_array().unwrap().len(), 2);
        assert_eq!(v["completed_plan"]["status"], "completed");

        let r_note = handle_request(
            "POST",
            "/api/notes",
            br#"{"author":"human","kind":"question","body":"Ship?"}"#,
            &path,
            &lock,
        );
        assert_eq!(r_note.status_code, 200);
        let note: store::Note = serde_json::from_slice(&r_note.body).unwrap();
        assert!(!note.acked);

        let r_ack = handle_request("POST", "/api/notes/N-1/ack", b"", &path, &lock);
        assert_eq!(r_ack.status_code, 200);
        let acked: store::Note = serde_json::from_slice(&r_ack.body).unwrap();
        assert!(acked.acked);

        let r_missing = handle_request("POST", "/api/notes/N-999/ack", b"", &path, &lock);
        assert_eq!(r_missing.status_code, 404);

        let _ = fs::remove_dir_all(path.parent().unwrap().parent().unwrap());
    }

    #[test]
    fn concurrent_update_locked_loses_zero_writes_and_recovers_stale_lock() {
        let path = temp_nb_path("concurrency");
        fs::create_dir_all(path.parent().unwrap()).unwrap();

        // Create a stale lockfile and verify immediate recovery with a tiny stale threshold.
        let lock_path = store::lock_path_for(&path);
        fs::write(&lock_path, "999999 0\n").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(30));
        {
            let _g = store::FileLockGuard::acquire_with_timeouts(
                &path,
                std::time::Duration::from_secs(1),
                std::time::Duration::from_millis(10),
            )
            .unwrap();
        }
        assert!(!lock_path.exists());

        // Stress test: 24 parallel threads each appending one note via update_locked.
        let threads = 24usize;
        let handles: Vec<_> = (0..threads)
            .map(|i| {
                let p = path.clone();
                std::thread::spawn(move || {
                    NotebookStore::update_locked(&p, |nb| {
                        nb.add_note(
                            None,
                            None,
                            "agent".into(),
                            "progress".into(),
                            format!("concurrent write {i}"),
                        )?;
                        Ok(())
                    })
                    .unwrap();
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }

        let nb = NotebookStore::load_or_default(&path).unwrap();
        assert_eq!(nb.notes.len(), threads);
        assert!(!lock_path.exists());
        let _ = fs::remove_dir_all(path.parent().unwrap().parent().unwrap());
    }
}
