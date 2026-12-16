use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const PLAN_STATUSES: &[&str] = &["draft", "active", "completed", "archived"];
pub const TASK_STATUSES: &[&str] = &["todo", "in_progress", "blocked", "done"];
pub const TASK_PRIORITIES: &[&str] = &["p0", "p1", "p2", "p3"];
pub const TASK_OWNERS: &[&str] = &["agent", "human", "both"];
pub const PROBLEM_SEVERITIES: &[&str] = &["critical", "high", "medium", "low"];
pub const PROBLEM_STATUSES: &[&str] = &["open", "investigating", "resolved"];
pub const NOTE_AUTHORS: &[&str] = &["agent", "human"];
pub const NOTE_KINDS: &[&str] = &["decision", "progress", "discovery", "question", "handoff"];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Notebook {
    pub version: u32,
    pub project: String,
    pub next_plan_id: u32,
    pub next_task_id: u32,
    pub next_problem_id: u32,
    pub next_note_id: u32,
    pub plans: Vec<Plan>,
    pub tasks: Vec<Task>,
    pub problems: Vec<Problem>,
    pub notes: Vec<Note>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Plan {
    pub id: String,
    pub title: String,
    pub goal: String,
    pub status: String,
    pub crate_scope: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Task {
    pub id: String,
    pub plan_id: Option<String>,
    pub title: String,
    pub description: String,
    pub status: String,
    pub priority: String,
    pub owner: String,
    pub crate_scope: String,
    pub files: Vec<String>,
    pub verification: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Problem {
    pub id: String,
    pub plan_id: Option<String>,
    pub task_id: Option<String>,
    pub title: String,
    pub symptom: String,
    pub root_cause: String,
    pub workaround: String,
    pub resolution: String,
    pub severity: String,
    pub status: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Note {
    pub id: String,
    pub plan_id: Option<String>,
    pub task_id: Option<String>,
    pub author: String,
    pub kind: String,
    pub body: String,
    pub created_at: String,
}

pub fn now_iso8601() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hour = rem / 3_600;
    let min = (rem % 3_600) / 60;
    let sec = rem % 60;
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{min:02}:{sec:02}Z")
}

/// Howard Hinnant's civil-from-days algorithm (days since 1970-01-01).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    (year, m as u32, d as u32)
}

pub fn normalize_enum(value: &str, allowed: &[&str], label: &str) -> Result<String, String> {
    let normalized = value.trim().to_ascii_lowercase();
    if allowed.contains(&normalized.as_str()) {
        Ok(normalized)
    } else {
        Err(format!(
            "Invalid {label} '{value}'. Expected one of: {}",
            allowed.join(", ")
        ))
    }
}

#[allow(dead_code)]
pub fn validate_enum(value: &str, allowed: &[&str], label: &str) -> Result<(), String> {
    normalize_enum(value, allowed, label).map(|_| ())
}

pub fn resolve_notebook_path() -> PathBuf {
    if let Ok(custom) = std::env::var("TUL_PLAN_FILE") {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }

    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let mut cur = cwd.as_path();
    let mut repo_root: Option<PathBuf> = None;

    loop {
        let candidate = cur.join(".tul-plan").join("notebook.json");
        if candidate.exists() {
            return candidate;
        }
        if repo_root.is_none() && (cur.join(".git").exists() || cur.join("Cargo.toml").exists()) {
            repo_root = Some(cur.to_path_buf());
        }
        match cur.parent() {
            Some(parent) => cur = parent,
            None => break,
        }
    }

    repo_root
        .unwrap_or(cwd)
        .join(".tul-plan")
        .join("notebook.json")
}

pub struct NotebookStore;

impl NotebookStore {
    pub fn load_or_default(path: &Path) -> Result<Notebook, String> {
        if !path.exists() {
            let project = path
                .parent()
                .and_then(|p| p.parent())
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
                .unwrap_or("tul-rust")
                .to_string();
            return Ok(Notebook::new(project));
        }
        let raw = fs::read_to_string(path)
            .map_err(|e| format!("Failed to read notebook {}: {e}", path.display()))?;
        serde_json::from_str(&raw)
            .map_err(|e| format!("Failed to parse notebook JSON {}: {e}", path.display()))
    }

    pub fn save_atomic(path: &Path, notebook: &Notebook) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create dir {}: {e}", parent.display()))?;
        }
        let json = serde_json::to_string_pretty(notebook)
            .map_err(|e| format!("Failed to serialize notebook: {e}"))?;
        let tmp_name = format!(
            "{}.tmp.{}",
            path.file_name().and_then(|n| n.to_str()).unwrap_or("notebook.json"),
            std::process::id()
        );
        let tmp_path = path.with_file_name(tmp_name);
        {
            let mut f = fs::File::create(&tmp_path)
                .map_err(|e| format!("Failed to create temp file {}: {e}", tmp_path.display()))?;
            f.write_all(json.as_bytes())
                .and_then(|_| f.write_all(b"\n"))
                .and_then(|_| f.sync_all())
                .map_err(|e| format!("Failed to write temp file {}: {e}", tmp_path.display()))?;
        }
        fs::rename(&tmp_path, path)
            .map_err(|e| format!("Failed to rename {} to {}: {e}", tmp_path.display(), path.display()))?;
        Ok(())
    }
}

impl Notebook {
    pub fn new(project: String) -> Self {
        Self {
            version: 1,
            project,
            next_plan_id: 1,
            next_task_id: 1,
            next_problem_id: 1,
            next_note_id: 1,
            plans: Vec::new(),
            tasks: Vec::new(),
            problems: Vec::new(),
            notes: Vec::new(),
        }
    }

    pub fn ensure_plan_exists(&self, plan_id: &str) -> Result<(), String> {
        if self.plans.iter().any(|p| p.id == plan_id) {
            Ok(())
        } else {
            Err(format!("Plan '{plan_id}' not found"))
        }
    }

    pub fn ensure_task_exists(&self, task_id: &str) -> Result<(), String> {
        if self.tasks.iter().any(|t| t.id == task_id) {
            Ok(())
        } else {
            Err(format!("Task '{task_id}' not found"))
        }
    }

    pub fn add_plan(
        &mut self,
        title: String,
        goal: String,
        status: String,
        crate_scope: String,
    ) -> Result<Plan, String> {
        if title.trim().is_empty() {
            return Err("Plan title cannot be empty".into());
        }
        let status = normalize_enum(&status, PLAN_STATUSES, "plan status")?;
        let now = now_iso8601();
        let id = format!("P-{}", self.next_plan_id);
        self.next_plan_id += 1;
        let plan = Plan {
            id,
            title,
            goal,
            status,
            crate_scope,
            created_at: now.clone(),
            updated_at: now,
        };
        self.plans.push(plan.clone());
        Ok(plan)
    }

    pub fn update_plan(
        &mut self,
        id: &str,
        title: Option<String>,
        goal: Option<String>,
        status: Option<String>,
        crate_scope: Option<String>,
    ) -> Result<Plan, String> {
        let status = match status {
            Some(s) => Some(normalize_enum(&s, PLAN_STATUSES, "plan status")?),
            None => None,
        };
        let plan = self
            .plans
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or_else(|| format!("Plan '{id}' not found"))?;
        if let Some(t) = title {
            if t.trim().is_empty() {
                return Err("Plan title cannot be empty".into());
            }
            plan.title = t;
        }
        if let Some(g) = goal {
            plan.goal = g;
        }
        if let Some(s) = status {
            plan.status = s;
        }
        if let Some(c) = crate_scope {
            plan.crate_scope = c;
        }
        plan.updated_at = now_iso8601();
        Ok(plan.clone())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn add_task(
        &mut self,
        plan_id: Option<String>,
        title: String,
        description: String,
        status: String,
        priority: String,
        owner: String,
        crate_scope: String,
        files: Vec<String>,
        verification: String,
    ) -> Result<Task, String> {
        if title.trim().is_empty() {
            return Err("Task title cannot be empty".into());
        }
        if let Some(ref pid) = plan_id {
            self.ensure_plan_exists(pid)?;
        }
        let status = normalize_enum(&status, TASK_STATUSES, "task status")?;
        let priority = normalize_enum(&priority, TASK_PRIORITIES, "task priority")?;
        let owner = normalize_enum(&owner, TASK_OWNERS, "task owner")?;

        let now = now_iso8601();
        let id = format!("T-{}", self.next_task_id);
        self.next_task_id += 1;
        let task = Task {
            id,
            plan_id,
            title,
            description,
            status,
            priority,
            owner,
            crate_scope,
            files,
            verification,
            created_at: now.clone(),
            updated_at: now,
        };
        self.tasks.push(task.clone());
        Ok(task)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update_task(
        &mut self,
        id: &str,
        plan_id: Option<Option<String>>,
        title: Option<String>,
        description: Option<String>,
        status: Option<String>,
        priority: Option<String>,
        owner: Option<String>,
        crate_scope: Option<String>,
        files: Option<Vec<String>>,
        verification: Option<String>,
    ) -> Result<Task, String> {
        if let Some(Some(ref pid)) = plan_id {
            self.ensure_plan_exists(pid)?;
        }
        let status = match status {
            Some(s) => Some(normalize_enum(&s, TASK_STATUSES, "task status")?),
            None => None,
        };
        let priority = match priority {
            Some(p) => Some(normalize_enum(&p, TASK_PRIORITIES, "task priority")?),
            None => None,
        };
        let owner = match owner {
            Some(o) => Some(normalize_enum(&o, TASK_OWNERS, "task owner")?),
            None => None,
        };

        let task = self
            .tasks
            .iter_mut()
            .find(|t| t.id == id)
            .ok_or_else(|| format!("Task '{id}' not found"))?;
        if let Some(pid) = plan_id {
            task.plan_id = pid;
        }
        if let Some(t) = title {
            if t.trim().is_empty() {
                return Err("Task title cannot be empty".into());
            }
            task.title = t;
        }
        if let Some(d) = description {
            task.description = d;
        }
        if let Some(s) = status {
            task.status = s;
        }
        if let Some(p) = priority {
            task.priority = p;
        }
        if let Some(o) = owner {
            task.owner = o;
        }
        if let Some(c) = crate_scope {
            task.crate_scope = c;
        }
        if let Some(f) = files {
            task.files = f;
        }
        if let Some(v) = verification {
            task.verification = v;
        }
        task.updated_at = now_iso8601();
        Ok(task.clone())
    }

    pub fn delete_task(&mut self, id: &str) -> Result<(), String> {
        let before = self.tasks.len();
        self.tasks.retain(|t| t.id != id);
        if self.tasks.len() == before {
            return Err(format!("Task '{id}' not found"));
        }
        for prob in &mut self.problems {
            if prob.task_id.as_deref() == Some(id) {
                prob.task_id = None;
            }
        }
        for note in &mut self.notes {
            if note.task_id.as_deref() == Some(id) {
                note.task_id = None;
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn add_problem(
        &mut self,
        plan_id: Option<String>,
        task_id: Option<String>,
        title: String,
        symptom: String,
        root_cause: String,
        workaround: String,
        severity: String,
        status: String,
    ) -> Result<Problem, String> {
        if title.trim().is_empty() {
            return Err("Problem title cannot be empty".into());
        }
        if let Some(ref pid) = plan_id {
            self.ensure_plan_exists(pid)?;
        }
        if let Some(ref tid) = task_id {
            self.ensure_task_exists(tid)?;
        }
        let severity = normalize_enum(&severity, PROBLEM_SEVERITIES, "problem severity")?;
        let status = normalize_enum(&status, PROBLEM_STATUSES, "problem status")?;

        let now = now_iso8601();
        let id = format!("B-{}", self.next_problem_id);
        self.next_problem_id += 1;
        let prob = Problem {
            id,
            plan_id,
            task_id,
            title,
            symptom,
            root_cause,
            workaround,
            resolution: String::new(),
            severity,
            status,
            created_at: now.clone(),
            updated_at: now,
        };
        self.problems.push(prob.clone());
        Ok(prob)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update_problem(
        &mut self,
        id: &str,
        title: Option<String>,
        symptom: Option<String>,
        root_cause: Option<String>,
        workaround: Option<String>,
        resolution: Option<String>,
        severity: Option<String>,
        status: Option<String>,
    ) -> Result<Problem, String> {
        let severity = match severity {
            Some(sev) => Some(normalize_enum(&sev, PROBLEM_SEVERITIES, "problem severity")?),
            None => None,
        };
        let status = match status {
            Some(st) => Some(normalize_enum(&st, PROBLEM_STATUSES, "problem status")?),
            None => None,
        };
        let prob = self
            .problems
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or_else(|| format!("Problem '{id}' not found"))?;
        if let Some(t) = title {
            if t.trim().is_empty() {
                return Err("Problem title cannot be empty".into());
            }
            prob.title = t;
        }
        if let Some(s) = symptom {
            prob.symptom = s;
        }
        if let Some(rc) = root_cause {
            prob.root_cause = rc;
        }
        if let Some(w) = workaround {
            prob.workaround = w;
        }
        if let Some(r) = resolution {
            prob.resolution = r;
        }
        if let Some(sev) = severity {
            prob.severity = sev;
        }
        if let Some(st) = status {
            prob.status = st;
        }
        prob.updated_at = now_iso8601();
        Ok(prob.clone())
    }

    pub fn add_note(
        &mut self,
        plan_id: Option<String>,
        task_id: Option<String>,
        author: String,
        kind: String,
        body: String,
    ) -> Result<Note, String> {
        if body.trim().is_empty() {
            return Err("Note body cannot be empty".into());
        }
        if let Some(ref pid) = plan_id {
            self.ensure_plan_exists(pid)?;
        }
        if let Some(ref tid) = task_id {
            self.ensure_task_exists(tid)?;
        }
        let author = normalize_enum(&author, NOTE_AUTHORS, "note author")?;
        let kind = normalize_enum(&kind, NOTE_KINDS, "note kind")?;

        let id = format!("N-{}", self.next_note_id);
        self.next_note_id += 1;
        let note = Note {
            id,
            plan_id,
            task_id,
            author,
            kind,
            body,
            created_at: now_iso8601(),
        };
        self.notes.push(note.clone());
        Ok(note)
    }

    pub fn render_markdown(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!("# {} — Unified Planning Notebook\n\n", self.project));

        out.push_str("## Plans\n\n");
        if self.plans.is_empty() {
            out.push_str("_No plans yet._\n\n");
        } else {
            for p in &self.plans {
                let total = self.tasks.iter().filter(|t| t.plan_id.as_deref() == Some(&p.id)).count();
                let done = self
                    .tasks
                    .iter()
                    .filter(|t| t.plan_id.as_deref() == Some(&p.id) && t.status == "done")
                    .count();
                out.push_str(&format!(
                    "- **{}** `{}` ({}, {}/{} done) — {}\n  - Goal: {}\n",
                    p.id, p.title, p.status, done, total, p.crate_scope, p.goal
                ));
            }
            out.push('\n');
        }

        out.push_str("## Tasks\n\n");
        if self.tasks.is_empty() {
            out.push_str("_No tasks yet._\n\n");
        } else {
            out.push_str("| ID | Plan | Priority | Status | Owner | Scope | Title |\n");
            out.push_str("| :--- | :--- | :--- | :--- | :--- | :--- | :--- |\n");
            for t in &self.tasks {
                out.push_str(&format!(
                    "| {} | {} | {} | {} | {} | {} | {} |\n",
                    t.id,
                    t.plan_id.as_deref().unwrap_or("-"),
                    t.priority.to_uppercase(),
                    t.status,
                    t.owner,
                    if t.crate_scope.is_empty() { "-" } else { &t.crate_scope },
                    t.title.replace('|', "\\|")
                ));
            }
            out.push('\n');
        }

        out.push_str("## Problems & Blockers\n\n");
        if self.problems.is_empty() {
            out.push_str("_No problems logged._\n\n");
        } else {
            for b in &self.problems {
                out.push_str(&format!(
                    "### {} [{} / {}] {}\n",
                    b.id,
                    b.severity.to_uppercase(),
                    b.status,
                    b.title
                ));
                if !b.symptom.is_empty() {
                    out.push_str(&format!("- **Symptom:** {}\n", b.symptom));
                }
                if !b.root_cause.is_empty() {
                    out.push_str(&format!("- **Root Cause:** {}\n", b.root_cause));
                }
                if !b.workaround.is_empty() {
                    out.push_str(&format!("- **Workaround:** {}\n", b.workaround));
                }
                if !b.resolution.is_empty() {
                    out.push_str(&format!("- **Resolution:** {}\n", b.resolution));
                }
                out.push('\n');
            }
        }

        out.push_str("## Notebook Feed\n\n");
        if self.notes.is_empty() {
            out.push_str("_No notes yet._\n");
        } else {
            for n in self.notes.iter().rev() {
                out.push_str(&format!(
                    "- **{}** `[{}]` _{}_ ({}) — {}\n",
                    n.id, n.kind, n.author, n.created_at, n.body
                ));
            }
        }
        out
    }

    pub fn seed_initial_roadmap(&mut self) -> Result<(), String> {
        if !self.plans.is_empty() {
            return Ok(());
        }
        let p0 = self.add_plan(
            "Phase 0: Security, Stability & Crash Prevention".into(),
            "Eliminate P0 token leaks, TTY corruption, untrusted RCE, and unbounded framing OOMs.".into(),
            "active".into(),
            "tul-ctl, tul-studio, tul-gpui".into(),
        )?;
        let p1 = self.add_plan(
            "Phase 1: Correctness, CLI Ergonomics & UI Responsiveness".into(),
            "Move blocking I/O off UI thread, migrate tul-ctl to clap, fix LSP UTF-16 & focus scoping.".into(),
            "draft".into(),
            "tul-ctl, tul-studio, tul-gpui".into(),
        )?;
        let p2 = self.add_plan(
            "Phase 2: Architecture Decoupling & Test Hardening".into(),
            "Extract libdevtuls-client & standalone tul-ctl, split StudioState, add DAP/LSP & GPUI tests.".into(),
            "draft".into(),
            "workspace".into(),
        )?;

        let t1 = self.add_task(
            Some(p0.id.clone()),
            "Remove --token from _attach_daemon argv and redact stdout".into(),
            "Pass --pid and read 0o600 target file directly or pipe via stdin; redact tokens in CLI output.".into(),
            "todo".into(),
            "p0".into(),
            "agent".into(),
            "tul-ctl".into(),
            vec!["crates/tul-studio/src/bin/tul_ctl/commands.rs".into()],
            "ps aux shows no --token during tul-ctl attach".into(),
        )?;
        let t2 = self.add_task(
            Some(p0.id.clone()),
            "Replace stty shelling in tty.rs with rustyline/crossterm".into(),
            "Eliminate 3 stty forks/line, fix Ctrl-C/Ctrl-Z TTY corruption, and support Windows.".into(),
            "todo".into(),
            "p0".into(),
            "agent".into(),
            "tul-ctl".into(),
            vec!["crates/tul-studio/src/bin/tul_ctl/tty.rs".into()],
            "Ctrl-C in tul-ctl repl restores echo and canonical mode".into(),
        )?;
        let t3 = self.add_task(
            Some(p0.id.clone()),
            "Add Workspace Trust Gate & 16 MiB DAP/LSP framing caps".into(),
            "Block untrusted node_modules/.bin/* execution and cap Content-Length/header lines.".into(),
            "todo".into(),
            "p0".into(),
            "both".into(),
            "tul-studio".into(),
            vec![
                "crates/tul-studio/src/studio/lsp/manager.rs".into(),
                "crates/tul-studio/src/studio/debugger/dap.rs".into(),
                "crates/tul-studio/src/studio/lsp/client.rs".into(),
            ],
            "Unit tests reject >16 MiB frames without OOM; untrusted repos prompt before running local binaries".into(),
        )?;
        let _t4 = self.add_task(
            Some(p0.id.clone()),
            "Scope OverflowMenuState to window_id & defer remove_window()".into(),
            "Prevent overflow menu rendering in both windows and move remove_window() out of render().".into(),
            "todo".into(),
            "p1".into(),
            "agent".into(),
            "tul-gpui".into(),
            vec![
                "crates/tul-gpui/src/model.rs".into(),
                "crates/tul-gpui/src/views/workspace.rs".into(),
            ],
            "Opening overflow menu in popout renders only in popout and clamps to viewport".into(),
        )?;
        let _t5 = self.add_task(
            Some(p1.id.clone()),
            "Move FS walks, PNG decode, and LSP/DAP shutdown off UI thread".into(),
            "Eliminate >1s UI stalls and perpetual 60ms idle log-cloning poll.".into(),
            "todo".into(),
            "p1".into(),
            "agent".into(),
            "tul-studio".into(),
            vec![
                "crates/tul-studio/src/studio/state/mod.rs".into(),
                "crates/tul-studio/src/studio/lsp/manager.rs".into(),
            ],
            "0 Hz idle wakeups; project switch <16ms".into(),
        )?;
        let _t6 = self.add_task(
            Some(p2.id.clone()),
            "Extract libdevtuls-client & standalone crates/tul-ctl".into(),
            "Decouple CLI from gpui-kit, deno_core (V8), and 10 tree-sitter grammars.".into(),
            "todo".into(),
            "p2".into(),
            "both".into(),
            "tul-ctl, libdevtuls".into(),
            vec!["Cargo.toml".into(), "crates/libdevtuls/Cargo.toml".into()],
            "cargo tree -p tul-ctl shows 0 gpui/deno_core/tree-sitter deps".into(),
        )?;

        self.add_problem(
            Some(p0.id.clone()),
            Some(t1.id.clone()),
            "Bearer token exposed via _attach_daemon --token argv".into(),
            "tul-ctl attach spawns _attach_daemon with --token <secret>, visible in ps / /proc.".into(),
            "Token passed as CLI argument instead of reading 0o600 target file by --pid or stdin pipe.".into(),
            "".into(),
            "critical".into(),
            "open".into(),
        )?;
        self.add_problem(
            Some(p0.id.clone()),
            Some(t2.id.clone()),
            "RawModeGuard stty corrupts terminal on Ctrl-C/Ctrl-Z".into(),
            "Interrupting tul-ctl repl leaves echo off and canonical mode disabled; fails on Windows.".into(),
            "stty -icanon -echo runs without -isig and without signal handlers.".into(),
            "".into(),
            "critical".into(),
            "open".into(),
        )?;
        self.add_problem(
            Some(p0.id.clone()),
            Some(t3.id),
            "Unbounded Content-Length allocation in DAP & LSP readers".into(),
            "Malformed or hostile Content-Length header triggers immediate vec![0u8; len] OOM abort.".into(),
            "No upper bound on Content-Length or header line length in dap.rs and lsp/client.rs.".into(),
            "".into(),
            "critical".into(),
            "open".into(),
        )?;

        self.add_note(
            Some(p0.id),
            None,
            "agent".into(),
            "decision".into(),
            "Initialized unified planning notebook from multi-persona review (review-analysis.html & roadmap.html). Phase 0 P0 security and crash fixes are prioritized first.".into(),
        )?;
        Ok(())
    }
}
