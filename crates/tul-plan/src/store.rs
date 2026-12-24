use serde::{Deserialize, Serialize};
use std::collections::{HashSet, VecDeque};
use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const PLAN_STATUSES: &[&str] = &["draft", "active", "completed", "archived"];
pub const TASK_STATUSES: &[&str] = &["todo", "in_progress", "blocked", "waiting_review", "done"];
pub const TASK_PRIORITIES: &[&str] = &["p0", "p1", "p2", "p3"];
pub const TASK_OWNERS: &[&str] = &["agent", "human", "both"];
pub const PROBLEM_SEVERITIES: &[&str] = &["critical", "high", "medium", "low"];
pub const PROBLEM_STATUSES: &[&str] = &["open", "investigating", "resolved"];
pub const NOTE_AUTHORS: &[&str] = &["agent", "human"];
pub const NOTE_KINDS: &[&str] = &["decision", "progress", "discovery", "question", "handoff"];

const LOCK_MAX_WAIT: Duration = Duration::from_secs(5);
const LOCK_STALE_AFTER: Duration = Duration::from_secs(30);
const LOCK_BACKOFF_MS: &[u64] = &[5, 10, 25, 50];

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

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
    #[serde(default)]
    pub spec_path: Option<String>,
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
    #[serde(default)]
    pub depends_on: Vec<String>,
    #[serde(default)]
    pub commit: String,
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
    #[serde(default)]
    pub acked: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct BatchDoneResult {
    pub updated_tasks: Vec<Task>,
    pub added_note: Option<Note>,
    pub started_next: Option<Task>,
    pub completed_plan: Option<Plan>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SpecFileStatuses {
    pub spec_md: bool,
    pub plan_md: bool,
    pub tasks_md: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ImportReport {
    pub plan_id: String,
    pub dry_run: bool,
    pub added: Vec<Task>,
    pub skipped: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SyncMarkdownReport {
    pub plan_id: String,
    pub matched: usize,
    pub updated_checkboxes: usize,
    pub annotated_ids: usize,
    pub unmatched: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SpecCheckIssue {
    pub plan_id: String,
    pub kind: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SpecCheckReport {
    pub checked_plans: usize,
    pub issues: Vec<SpecCheckIssue>,
}

#[derive(Deserialize)]
struct RawNoteAckProbe {
    acked: Option<bool>,
}

#[derive(Deserialize)]
struct RawNotebookAckProbe {
    #[serde(default)]
    notes: Vec<RawNoteAckProbe>,
}

/// Position-aware migration for legacy notebooks where `Note.acked` was absent.
/// - Non-human notes default to `acked = true`.
/// - Legacy human notes strictly before the last `agent` note become `acked = true`.
/// - Legacy human notes after the last `agent` note remain `acked = false`.
pub fn migrate_legacy_note_acks(nb: &mut Notebook, raw_json: &str) {
    let Ok(probe) = serde_json::from_str::<RawNotebookAckProbe>(raw_json) else {
        return;
    };
    if !probe.notes.iter().any(|n| n.acked.is_none()) {
        return;
    }
    let last_agent_idx = nb.notes.iter().rposition(|n| n.author == "agent");
    for (idx, note) in nb.notes.iter_mut().enumerate() {
        let missing = probe.notes.get(idx).is_some_and(|p| p.acked.is_none());
        if missing {
            if note.author != "human" {
                note.acked = true;
            } else {
                note.acked = last_agent_idx.is_some_and(|last_a| idx < last_a);
            }
        }
    }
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

fn normalize_opt_non_empty(value: Option<String>) -> Option<String> {
    value.and_then(|s| {
        let trimmed = s.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    })
}

pub fn priority_rank(p: &str) -> u8 {
    match p {
        "p0" => 0,
        "p1" => 1,
        "p2" => 2,
        "p3" => 3,
        _ => 9,
    }
}

pub fn status_rank(s: &str) -> u8 {
    match s {
        "in_progress" => 0,
        "blocked" => 1,
        "todo" => 2,
        _ => 9,
    }
}

pub fn id_num(id: &str) -> u32 {
    id.split('-')
        .nth(1)
        .and_then(|n| n.parse::<u32>().ok())
        .unwrap_or(u32::MAX)
}

pub fn select_next_tasks(nb: &Notebook) -> Vec<&Task> {
    let active_plan_ids: HashSet<&str> = nb
        .plans
        .iter()
        .filter(|p| p.status == "active")
        .map(|p| p.id.as_str())
        .collect();
    let done_task_ids: HashSet<&str> = nb
        .tasks
        .iter()
        .filter(|t| t.status == "done")
        .map(|t| t.id.as_str())
        .collect();
    let mut candidates: Vec<&Task> = nb
        .tasks
        .iter()
        .filter(|t| matches!(t.status.as_str(), "in_progress" | "blocked" | "todo"))
        .filter(|t| {
            t.plan_id
                .as_deref()
                .is_none_or(|pid| active_plan_ids.contains(pid))
        })
        .filter(|t| {
            t.depends_on
                .iter()
                .all(|dep| done_task_ids.contains(dep.as_str()))
        })
        .collect();
    candidates.sort_by_key(|t| (status_rank(&t.status), priority_rank(&t.priority), id_num(&t.id)));
    candidates
}

pub fn unread_human_notes(nb: &Notebook) -> Vec<&Note> {
    nb.notes
        .iter()
        .filter(|n| n.author == "human" && !n.acked)
        .collect()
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

pub fn resolve_repo_root(notebook_path: &Path) -> PathBuf {
    if let Some(parent) = notebook_path.parent() {
        if parent.file_name().and_then(|n| n.to_str()) == Some(".tul-plan")
            && let Some(root) = parent.parent()
        {
            return root.to_path_buf();
        }
        let mut cur = parent;
        loop {
            if cur.join(".git").exists() || cur.join("Cargo.toml").exists() {
                return cur.to_path_buf();
            }
            match cur.parent() {
                Some(next) => cur = next,
                None => break,
            }
        }
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

pub fn resolve_spec_dir(notebook_path: &Path, spec_path: &str) -> PathBuf {
    let sp = Path::new(spec_path);
    if sp.is_absolute() {
        sp.to_path_buf()
    } else {
        resolve_repo_root(notebook_path).join(sp)
    }
}

pub fn spec_file_statuses(notebook_path: &Path, spec_path: &str) -> SpecFileStatuses {
    let dir = resolve_spec_dir(notebook_path, spec_path);
    SpecFileStatuses {
        spec_md: dir.join("spec.md").is_file(),
        plan_md: dir.join("plan.md").is_file(),
        tasks_md: dir.join("tasks.md").is_file(),
    }
}

/// Resolves the short HEAD SHA using `git rev-parse --short HEAD`.
/// Always call BEFORE acquiring `FileLockGuard` so subprocess latency never holds the lock.
pub fn resolve_git_short_head(repo_dir: Option<&Path>) -> Option<String> {
    let mut cmd = Command::new("git");
    cmd.args(["rev-parse", "--short", "HEAD"]);
    if let Some(dir) = repo_dir {
        cmd.current_dir(dir);
    }
    let output = cmd.output().ok()?;
    if !output.status.success() {
        return None;
    }
    let sha = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if sha.is_empty() { None } else { Some(sha) }
}

pub fn lock_path_for(path: &Path) -> PathBuf {
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("notebook.json");
    path.with_file_name(format!("{file_name}.lock"))
}

pub struct FileLockGuard {
    path: PathBuf,
}

impl FileLockGuard {
    pub fn acquire(path: &Path) -> Result<Self, String> {
        Self::acquire_with_timeouts(path, LOCK_MAX_WAIT, LOCK_STALE_AFTER)
    }

    pub fn acquire_with_timeouts(
        path: &Path,
        max_wait: Duration,
        stale_after: Duration,
    ) -> Result<Self, String> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create dir {}: {e}", parent.display()))?;
        }
        let lock_path = lock_path_for(path);
        let start = Instant::now();
        let mut attempt = 0usize;

        loop {
            match OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&lock_path)
            {
                Ok(mut f) => {
                    let unix_secs = SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .map(|d| d.as_secs())
                        .unwrap_or(0);
                    let _ = writeln!(f, "{} {}", std::process::id(), unix_secs);
                    let _ = f.flush();
                    return Ok(Self { path: lock_path });
                }
                Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                    let is_stale = fs::metadata(&lock_path)
                        .and_then(|m| m.modified())
                        .ok()
                        .and_then(|m| m.elapsed().ok())
                        .is_some_and(|age| age > stale_after);
                    if is_stale {
                        let _ = fs::remove_file(&lock_path);
                        continue;
                    }
                    if start.elapsed() >= max_wait {
                        return Err(format!(
                            "Timed out waiting for notebook lock {} (> {}s). Remove stale lockfile if no other tul-plan process is running.",
                            lock_path.display(),
                            max_wait.as_secs()
                        ));
                    }
                    let ms = LOCK_BACKOFF_MS[attempt.min(LOCK_BACKOFF_MS.len() - 1)];
                    attempt = attempt.saturating_add(1);
                    thread::sleep(Duration::from_millis(ms));
                }
                Err(e) => {
                    return Err(format!(
                        "Failed to acquire notebook lock {}: {e}",
                        lock_path.display()
                    ));
                }
            }
        }
    }
}

impl Drop for FileLockGuard {
    fn drop(&mut self) {
        if let Err(e) = fs::remove_file(&self.path)
            && e.kind() != ErrorKind::NotFound
        {
            let _ = e;
        }
    }
}

pub fn write_file_atomic(path: &Path, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create dir {}: {e}", parent.display()))?;
    }
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_name = format!(
        "{}.tmp.{}.{}",
        path.file_name().and_then(|n| n.to_str()).unwrap_or("file"),
        std::process::id(),
        seq
    );
    let tmp_path = path.with_file_name(tmp_name);
    let write_res = (|| -> std::io::Result<()> {
        let mut f = fs::File::create(&tmp_path)?;
        f.write_all(content.as_bytes())?;
        f.sync_all()
    })();
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("Failed to write temp file {}: {e}", tmp_path.display()));
    }
    if let Err(e) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!(
            "Failed to rename {} to {}: {e}",
            tmp_path.display(),
            path.display()
        ));
    }
    Ok(())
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
                .unwrap_or("tul-native")
                .to_string();
            return Ok(Notebook::new(project));
        }
        let raw = fs::read_to_string(path)
            .map_err(|e| format!("Failed to read notebook {}: {e}", path.display()))?;
        let mut nb: Notebook = serde_json::from_str(&raw)
            .map_err(|e| format!("Failed to parse notebook JSON {}: {e}", path.display()))?;
        migrate_legacy_note_acks(&mut nb, &raw);
        Ok(nb)
    }

    pub fn save_atomic(path: &Path, notebook: &Notebook) -> Result<(), String> {
        let mut json = serde_json::to_string_pretty(notebook)
            .map_err(|e| format!("Failed to serialize notebook: {e}"))?;
        json.push('\n');
        write_file_atomic(path, &json)
    }

    pub fn update_locked_with<T, E, F>(path: &Path, f: F) -> Result<T, E>
    where
        F: FnOnce(&mut Notebook) -> Result<T, E>,
        E: From<String>,
    {
        let _guard = FileLockGuard::acquire(path)?;
        let mut nb = Self::load_or_default(path)?;
        let result = f(&mut nb)?;
        Self::save_atomic(path, &nb)?;
        Ok(result)
    }

    pub fn update_locked<T, F>(path: &Path, f: F) -> Result<T, String>
    where
        F: FnOnce(&mut Notebook) -> Result<T, String>,
    {
        Self::update_locked_with(path, f)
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

    pub fn validate_task_deps(
        &self,
        task_id: Option<&str>,
        deps: &[String],
    ) -> Result<Vec<String>, String> {
        let mut normalized = Vec::new();
        let mut seen = HashSet::new();
        for raw in deps {
            let dep = raw.trim();
            if dep.is_empty() || !seen.insert(dep.to_string()) {
                continue;
            }
            if task_id == Some(dep) {
                return Err(format!("Task '{dep}' cannot depend on itself"));
            }
            self.ensure_task_exists(dep)?;
            normalized.push(dep.to_string());
        }

        if let Some(tid) = task_id {
            for dep in &normalized {
                let mut queue = VecDeque::new();
                let mut visited = HashSet::new();
                queue.push_back(dep.as_str());
                while let Some(cur) = queue.pop_front() {
                    if !visited.insert(cur) {
                        continue;
                    }
                    if cur == tid {
                        return Err(format!(
                            "Dependency cycle detected: task '{tid}' cannot depend on '{dep}'"
                        ));
                    }
                    if let Some(t) = self.tasks.iter().find(|t| t.id == cur) {
                        for next in &t.depends_on {
                            queue.push_back(next.as_str());
                        }
                    }
                }
            }
        }

        Ok(normalized)
    }

    pub fn add_plan(
        &mut self,
        title: String,
        goal: String,
        status: String,
        crate_scope: String,
        spec_path: Option<String>,
    ) -> Result<Plan, String> {
        if title.trim().is_empty() {
            return Err("Plan title cannot be empty".into());
        }
        let status = normalize_enum(&status, PLAN_STATUSES, "plan status")?;
        let spec_path = normalize_opt_non_empty(spec_path);
        let now = now_iso8601();
        let id = format!("P-{}", self.next_plan_id);
        self.next_plan_id += 1;
        let plan = Plan {
            id,
            title,
            goal,
            status,
            crate_scope,
            spec_path,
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
        spec_path: Option<Option<String>>,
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
        if let Some(sp) = spec_path {
            plan.spec_path = normalize_opt_non_empty(sp);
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
        depends_on: Vec<String>,
        commit: String,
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
        let depends_on = self.validate_task_deps(None, &depends_on)?;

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
            depends_on,
            commit: commit.trim().to_string(),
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
        depends_on: Option<Vec<String>>,
        commit: Option<String>,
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
        if !self.tasks.iter().any(|t| t.id == id) {
            return Err(format!("Task '{id}' not found"));
        }
        let validated_deps = match depends_on {
            Some(deps) => Some(self.validate_task_deps(Some(id), &deps)?),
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
        if let Some(deps) = validated_deps {
            task.depends_on = deps;
        }
        if let Some(c) = commit {
            task.commit = c.trim().to_string();
        }
        if let Some(v) = verification {
            task.verification = v;
        }
        task.updated_at = now_iso8601();
        Ok(task.clone())
    }

    pub fn delete_task(&mut self, id: &str) -> Result<usize, String> {
        let before = self.tasks.len();
        self.tasks.retain(|t| t.id != id);
        if self.tasks.len() == before {
            return Err(format!("Task '{id}' not found"));
        }
        let mut cleaned_deps = 0usize;
        for t in &mut self.tasks {
            let prev = t.depends_on.len();
            t.depends_on.retain(|d| d != id);
            if t.depends_on.len() != prev {
                cleaned_deps += 1;
            }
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
        Ok(cleaned_deps)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn complete_tasks_batch(
        &mut self,
        ids: &[String],
        verification: Option<String>,
        note_body: Option<String>,
        files: Option<Vec<String>>,
        commit: Option<String>,
        complete_plan: bool,
        start_next: bool,
    ) -> Result<BatchDoneResult, String> {
        let mut unique_ids = Vec::new();
        let mut seen = HashSet::new();
        for raw in ids {
            let id = raw.trim();
            if !id.is_empty() && seen.insert(id.to_string()) {
                unique_ids.push(id.to_string());
            }
        }
        if unique_ids.is_empty() {
            return Err("At least one task ID is required".into());
        }
        if let Some(ref body) = note_body
            && body.trim().is_empty()
        {
            return Err("Note body cannot be empty".into());
        }
        // Atomic validation: verify every task ID exists before mutating anything.
        for id in &unique_ids {
            self.ensure_task_exists(id)?;
        }

        let now = now_iso8601();
        let trimmed_commit = commit.map(|c| c.trim().to_string());
        let mut updated_tasks = Vec::with_capacity(unique_ids.len());
        for id in &unique_ids {
            if let Some(task) = self.tasks.iter_mut().find(|t| t.id == *id) {
                task.status = "done".into();
                if let Some(ref v) = verification {
                    task.verification = v.clone();
                }
                if let Some(ref f) = files {
                    task.files = f.clone();
                }
                if let Some(ref c) = trimmed_commit {
                    task.commit = c.clone();
                }
                task.updated_at = now.clone();
                updated_tasks.push(task.clone());
            }
        }

        let first_plan_id = updated_tasks.first().and_then(|t| t.plan_id.clone());
        let shared_plan_id = if updated_tasks.iter().all(|t| t.plan_id == first_plan_id) {
            first_plan_id.clone()
        } else {
            first_plan_id.clone()
        };

        let added_note = if let Some(body) = note_body {
            let task_id = if updated_tasks.len() == 1 {
                Some(updated_tasks[0].id.clone())
            } else {
                None
            };
            Some(self.add_note(
                shared_plan_id.clone(),
                task_id,
                "agent".into(),
                "progress".into(),
                body,
            )?)
        } else {
            None
        };

        let completed_plan = if complete_plan {
            let mut candidate_plans = Vec::new();
            let mut seen_plans = HashSet::new();
            for t in &updated_tasks {
                if let Some(ref pid) = t.plan_id
                    && seen_plans.insert(pid.clone())
                {
                    candidate_plans.push(pid.clone());
                }
            }
            let mut closed = None;
            for pid in candidate_plans {
                let is_active = self
                    .plans
                    .iter()
                    .any(|p| p.id == pid && p.status == "active");
                if !is_active {
                    continue;
                }
                let plan_tasks: Vec<_> = self
                    .tasks
                    .iter()
                    .filter(|t| t.plan_id.as_deref() == Some(pid.as_str()))
                    .collect();
                if !plan_tasks.is_empty() && plan_tasks.iter().all(|t| t.status == "done") {
                    closed = Some(self.update_plan(&pid, None, None, Some("completed".into()), None, None)?);
                    break;
                }
            }
            closed
        } else {
            None
        };

        let started_next = if start_next {
            let next_id = {
                let candidates: Vec<_> = select_next_tasks(self)
                    .into_iter()
                    .filter(|t| t.status == "todo")
                    .collect();
                let preferred = first_plan_id
                    .as_deref()
                    .and_then(|pid| candidates.iter().find(|t| t.plan_id.as_deref() == Some(pid)));
                preferred
                    .or_else(|| candidates.first())
                    .map(|t| t.id.clone())
            };
            if let Some(nid) = next_id {
                Some(self.update_task(
                    &nid,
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
                )?)
            } else {
                None
            }
        } else {
            None
        };

        Ok(BatchDoneResult {
            updated_tasks,
            added_note,
            started_next,
            completed_plan,
        })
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
        let acked = author != "human";

        let id = format!("N-{}", self.next_note_id);
        self.next_note_id += 1;
        let note = Note {
            id,
            plan_id,
            task_id,
            author,
            kind,
            body,
            acked,
            created_at: now_iso8601(),
        };
        self.notes.push(note.clone());
        Ok(note)
    }

    pub fn ack_notes(&mut self, ids: &[String]) -> Result<Vec<Note>, String> {
        let mut unique_ids = Vec::new();
        let mut seen = HashSet::new();
        for raw in ids {
            let id = raw.trim();
            if !id.is_empty() && seen.insert(id.to_string()) {
                unique_ids.push(id.to_string());
            }
        }
        if unique_ids.is_empty() {
            return Err("At least one note ID is required".into());
        }
        for id in &unique_ids {
            if !self.notes.iter().any(|n| n.id == *id) {
                return Err(format!("Note '{id}' not found"));
            }
        }
        let mut updated = Vec::with_capacity(unique_ids.len());
        for id in &unique_ids {
            if let Some(note) = self.notes.iter_mut().find(|n| n.id == *id) {
                note.acked = true;
                updated.push(note.clone());
            }
        }
        Ok(updated)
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
                if let Some(ref sp) = p.spec_path {
                    out.push_str(&format!("  - Spec: `{sp}`\n"));
                }
            }
            out.push('\n');
        }

        out.push_str("## Tasks\n\n");
        if self.tasks.is_empty() {
            out.push_str("_No tasks yet._\n\n");
        } else {
            out.push_str("| ID | Plan | Priority | Status | Owner | Deps | Scope | Title |\n");
            out.push_str("| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |\n");
            for t in &self.tasks {
                let deps = if t.depends_on.is_empty() {
                    "-".to_string()
                } else {
                    t.depends_on.join(", ")
                };
                let title = if t.commit.is_empty() {
                    t.title.replace('|', "\\|")
                } else {
                    format!("{} (`{}`)", t.title.replace('|', "\\|"), t.commit)
                };
                out.push_str(&format!(
                    "| {} | {} | {} | {} | {} | {} | {} | {} |\n",
                    t.id,
                    t.plan_id.as_deref().unwrap_or("-"),
                    t.priority.to_uppercase(),
                    t.status,
                    t.owner,
                    deps,
                    if t.crate_scope.is_empty() { "-" } else { &t.crate_scope },
                    title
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
                let ack_tag = if n.author == "human" && !n.acked {
                    " [UNACKED]"
                } else {
                    ""
                };
                out.push_str(&format!(
                    "- **{}** `[{}]` _{}_{} ({}) — {}\n",
                    n.id, n.kind, n.author, ack_tag, n.created_at, n.body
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
            None,
        )?;
        let p1 = self.add_plan(
            "Phase 1: Correctness, CLI Ergonomics & UI Responsiveness".into(),
            "Move blocking I/O off UI thread, migrate tul-ctl to clap, fix LSP UTF-16 & focus scoping.".into(),
            "draft".into(),
            "tul-ctl, tul-studio, tul-gpui".into(),
            None,
        )?;
        let p2 = self.add_plan(
            "Phase 2: Architecture Decoupling & Test Hardening".into(),
            "Extract libdevtuls-client & standalone tul-ctl, split StudioState, add DAP/LSP & GPUI tests.".into(),
            "draft".into(),
            "workspace".into(),
            None,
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
            vec![],
            "".into(),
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
            vec![],
            "".into(),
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
            vec![],
            "".into(),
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
            vec![],
            "".into(),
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
            vec![],
            "".into(),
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
            vec![],
            "".into(),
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

// ---------------------------------------------------------------------------
// Spec Kit Checklist & Status Helpers
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
struct ChecklistLine<'a> {
    checked: bool,
    body: &'a str,
    ending: &'a str,
}

fn split_line_ending(line: &str) -> (&str, &str) {
    if let Some(stripped) = line.strip_suffix("\r\n") {
        (stripped, "\r\n")
    } else if let Some(stripped) = line.strip_suffix('\n') {
        (stripped, "\n")
    } else {
        (line, "")
    }
}

/// Strictly parses column-0 top-level checklist lines (`- [ ] `, `- [x] `, `- [X] `).
/// Indented sub-bullets and prose are ignored.
fn parse_top_level_checklist_line(raw_line: &str) -> Option<ChecklistLine<'_>> {
    let (line, ending) = split_line_ending(raw_line);
    if let Some(body) = line.strip_prefix("- [ ] ") {
        Some(ChecklistLine {
            checked: false,
            body,
            ending,
        })
    } else if let Some(body) = line
        .strip_prefix("- [x] ")
        .or_else(|| line.strip_prefix("- [X] "))
    {
        Some(ChecklistLine {
            checked: true,
            body,
            ending,
        })
    } else {
        None
    }
}

fn is_task_id_token(token: &str) -> bool {
    token
        .strip_prefix("T-")
        .is_some_and(|digits| !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()))
}

/// Extracts an embedded task ID (`[T-123]`, `T-123:`, or `**T-123**:`) and returns
/// `(Option<task_id>, cleaned_title)`.
fn extract_embedded_task_id(body: &str) -> (Option<String>, String) {
    let mut rest = body.trim().to_string();

    // Check leading **T-123**: or T-123:
    if let Some(after_bold) = rest.strip_prefix("**T-")
        && let Some(end) = after_bold.find("**")
    {
        let digits = &after_bold[..end];
        if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) {
            let tid = format!("T-{digits}");
            let tail = after_bold[end + 2..]
                .trim_start_matches([':', ' ', '-'])
                .trim()
                .to_string();
            return (Some(tid), tail);
        }
    }
    if let Some(after_prefix) = rest.strip_prefix("T-") {
        let digits_len = after_prefix
            .bytes()
            .take_while(|b| b.is_ascii_digit())
            .count();
        if digits_len > 0 {
            let after_digits = &after_prefix[digits_len..];
            if after_digits.starts_with(':') {
                let tid = format!("T-{}", &after_prefix[..digits_len]);
                let tail = after_digits[1..].trim().to_string();
                return (Some(tid), tail);
            }
        }
    }

    // Check bracketed [T-123] anywhere in the item.
    let mut search_from = 0usize;
    while let Some(rel_open) = rest[search_from..].find('[') {
        let open = search_from + rel_open;
        if let Some(rel_close) = rest[open + 1..].find(']') {
            let close = open + 1 + rel_close;
            let inner = rest[open + 1..close].trim();
            if is_task_id_token(inner) {
                let tid = inner.to_string();
                let before = rest[..open].trim_end();
                let after = rest[close + 1..].trim_start();
                rest = match (before.is_empty(), after.is_empty()) {
                    (true, true) => String::new(),
                    (true, false) => after.to_string(),
                    (false, true) => before.to_string(),
                    (false, false) => format!("{before} {after}"),
                };
                return (Some(tid), rest.trim().to_string());
            }
            search_from = close + 1;
        } else {
            break;
        }
    }

    (None, rest)
}

pub fn normalize_title(s: &str) -> String {
    let (_, without_id) = extract_embedded_task_id(s);
    let cleaned: String = without_id
        .chars()
        .filter(|c| !matches!(c, '`' | '*'))
        .collect();
    cleaned
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

pub fn plan_status_to_spec_header(plan_status: &str) -> &'static str {
    match plan_status.trim().to_ascii_lowercase().as_str() {
        "draft" => "Draft",
        "active" => "Active",
        "completed" => "Completed",
        "archived" => "Archived",
        _ => "Draft",
    }
}

pub fn parse_spec_status_header(spec_md: &str) -> Option<String> {
    for raw_line in spec_md.lines() {
        let trimmed = raw_line.trim();
        if let Some(val) = trimmed.strip_prefix("**Status**:") {
            return Some(val.trim().to_string());
        }
        if let Some(val) = trimmed.strip_prefix("**Status:**") {
            return Some(val.trim().to_string());
        }
        if let Some(val) = trimmed.strip_prefix("Status:") {
            return Some(val.trim().to_string());
        }
    }
    None
}

pub fn sync_spec_status_header(spec_md: &str, plan_status: &str) -> (String, bool) {
    let target = plan_status_to_spec_header(plan_status);
    let mut out = String::with_capacity(spec_md.len() + 16);
    let mut changed = false;
    let mut replaced = false;

    for raw_line in spec_md.split_inclusive('\n') {
        let (line, ending) = split_line_ending(raw_line);
        if !replaced {
            let trimmed = line.trim_start();
            let leading = &line[..line.len() - trimmed.len()];
            let matched = if let Some(val) = trimmed.strip_prefix("**Status**:") {
                Some(("**Status**:", val))
            } else if let Some(val) = trimmed.strip_prefix("**Status:**") {
                Some(("**Status:**", val))
            } else {
                trimmed
                    .strip_prefix("Status:")
                    .map(|val| ("Status:", val))
            };
            if let Some((prefix, current)) = matched {
                replaced = true;
                if current.trim() != target {
                    changed = true;
                }
                out.push_str(leading);
                out.push_str(prefix);
                out.push(' ');
                out.push_str(target);
                out.push_str(ending);
                continue;
            }
        }
        out.push_str(raw_line);
    }

    (out, changed)
}

fn find_matching_task<'a>(
    plan_tasks: &[&'a Task],
    embedded_id: Option<&str>,
    normalized_title: &str,
) -> Option<&'a Task> {
    if let Some(tid) = embedded_id
        && let Some(t) = plan_tasks.iter().copied().find(|t| t.id == tid)
    {
        return Some(t);
    }
    if !normalized_title.is_empty() {
        plan_tasks
            .iter()
            .copied()
            .find(|t| normalize_title(&t.title) == normalized_title)
    } else {
        None
    }
}

pub fn import_tasks_from_markdown(
    nb: &mut Notebook,
    plan_id: &str,
    markdown: &str,
    dry_run: bool,
) -> Result<ImportReport, String> {
    nb.ensure_plan_exists(plan_id)?;

    let mut added = Vec::new();
    let mut skipped = Vec::new();
    let mut synthetic_next_id = nb.next_task_id;
    let mut existing_ids: HashSet<String> = nb
        .tasks
        .iter()
        .filter(|t| t.plan_id.as_deref() == Some(plan_id))
        .map(|t| t.id.clone())
        .collect();
    let mut existing_titles: HashSet<String> = nb
        .tasks
        .iter()
        .filter(|t| t.plan_id.as_deref() == Some(plan_id))
        .map(|t| normalize_title(&t.title))
        .collect();

    for raw_line in markdown.lines() {
        let Some(item) = parse_top_level_checklist_line(raw_line) else {
            continue;
        };
        let (embedded_id, clean_title) = extract_embedded_task_id(item.body);
        let title = clean_title.trim();
        if title.is_empty() {
            continue;
        }
        let norm = normalize_title(title);
        let already_exists = embedded_id
            .as_deref()
            .is_some_and(|tid| existing_ids.contains(tid))
            || existing_titles.contains(&norm);
        if already_exists {
            skipped.push(title.to_string());
            continue;
        }
        let status = if item.checked { "done" } else { "todo" }.to_string();
        if dry_run {
            let now = now_iso8601();
            let id = format!("T-{synthetic_next_id}");
            synthetic_next_id += 1;
            existing_ids.insert(id.clone());
            existing_titles.insert(norm);
            added.push(Task {
                id,
                plan_id: Some(plan_id.to_string()),
                title: title.to_string(),
                description: String::new(),
                status,
                priority: "p2".to_string(),
                owner: "agent".to_string(),
                crate_scope: String::new(),
                files: Vec::new(),
                depends_on: Vec::new(),
                commit: String::new(),
                verification: String::new(),
                created_at: now.clone(),
                updated_at: now,
            });
        } else {
            let task = nb.add_task(
                Some(plan_id.to_string()),
                title.to_string(),
                String::new(),
                status,
                "p2".to_string(),
                "agent".to_string(),
                String::new(),
                Vec::new(),
                Vec::new(),
                String::new(),
                String::new(),
            )?;
            existing_ids.insert(task.id.clone());
            existing_titles.insert(norm);
            added.push(task);
        }
    }

    Ok(ImportReport {
        plan_id: plan_id.to_string(),
        dry_run,
        added,
        skipped,
    })
}

pub fn sync_spec_tasks_markdown(
    nb: &Notebook,
    plan_id: &str,
    markdown: &str,
) -> Result<(String, SyncMarkdownReport), String> {
    nb.ensure_plan_exists(plan_id)?;
    let plan_tasks: Vec<&Task> = nb
        .tasks
        .iter()
        .filter(|t| t.plan_id.as_deref() == Some(plan_id))
        .collect();

    let mut out = String::with_capacity(markdown.len() + 64);
    let mut matched = 0usize;
    let mut updated_checkboxes = 0usize;
    let mut annotated_ids = 0usize;
    let mut unmatched = Vec::new();

    for raw_line in markdown.split_inclusive('\n') {
        let Some(item) = parse_top_level_checklist_line(raw_line) else {
            out.push_str(raw_line);
            continue;
        };
        let (embedded_id, clean_title) = extract_embedded_task_id(item.body);
        let norm = normalize_title(&clean_title);
        let Some(task) = find_matching_task(&plan_tasks, embedded_id.as_deref(), &norm) else {
            unmatched.push(clean_title);
            out.push_str(raw_line);
            continue;
        };

        matched += 1;
        let should_be_checked = task.status == "done";
        if should_be_checked != item.checked {
            updated_checkboxes += 1;
        }
        let mark = if should_be_checked { "x" } else { " " };
        let body_out = if embedded_id.as_deref() == Some(task.id.as_str()) {
            item.body.to_string()
        } else {
            annotated_ids += 1;
            let trimmed_body = item.body.trim_end();
            format!("{trimmed_body} [{}]", task.id)
        };
        out.push_str("- [");
        out.push_str(mark);
        out.push_str("] ");
        out.push_str(&body_out);
        out.push_str(item.ending);
    }

    Ok((
        out,
        SyncMarkdownReport {
            plan_id: plan_id.to_string(),
            matched,
            updated_checkboxes,
            annotated_ids,
            unmatched,
        },
    ))
}

pub fn check_spec_drift(
    nb: &Notebook,
    notebook_path: &Path,
    plan_id: Option<&str>,
) -> Result<SpecCheckReport, String> {
    let plans: Vec<&Plan> = if let Some(pid) = plan_id {
        let plan = nb
            .plans
            .iter()
            .find(|p| p.id == pid)
            .ok_or_else(|| format!("Plan '{pid}' not found"))?;
        vec![plan]
    } else {
        nb.plans
            .iter()
            .filter(|p| p.spec_path.is_some())
            .collect()
    };

    let mut issues = Vec::new();
    for plan in &plans {
        let Some(ref spec_path) = plan.spec_path else {
            issues.push(SpecCheckIssue {
                plan_id: plan.id.clone(),
                kind: "missing_spec_path".into(),
                message: format!("Plan {} has no spec_path configured", plan.id),
            });
            continue;
        };
        let spec_dir = resolve_spec_dir(notebook_path, spec_path);
        let spec_md_path = spec_dir.join("spec.md");
        if !spec_md_path.is_file() {
            issues.push(SpecCheckIssue {
                plan_id: plan.id.clone(),
                kind: "missing_file".into(),
                message: format!("Missing {}", spec_md_path.display()),
            });
        } else {
            let content = fs::read_to_string(&spec_md_path)
                .map_err(|e| format!("Failed to read {}: {e}", spec_md_path.display()))?;
            let expected = plan_status_to_spec_header(&plan.status);
            match parse_spec_status_header(&content) {
                Some(actual) if actual.eq_ignore_ascii_case(expected) => {}
                Some(actual) => issues.push(SpecCheckIssue {
                    plan_id: plan.id.clone(),
                    kind: "status_mismatch".into(),
                    message: format!(
                        "{} has Status '{}' but {} is '{}' (expected '{}')",
                        spec_md_path.display(),
                        actual,
                        plan.id,
                        plan.status,
                        expected
                    ),
                }),
                None => issues.push(SpecCheckIssue {
                    plan_id: plan.id.clone(),
                    kind: "missing_status_header".into(),
                    message: format!("{} is missing a Status header", spec_md_path.display()),
                }),
            }
        }

        let tasks_md_path = spec_dir.join("tasks.md");
        if !tasks_md_path.is_file() {
            issues.push(SpecCheckIssue {
                plan_id: plan.id.clone(),
                kind: "missing_file".into(),
                message: format!("Missing {}", tasks_md_path.display()),
            });
            continue;
        }
        let tasks_md = fs::read_to_string(&tasks_md_path)
            .map_err(|e| format!("Failed to read {}: {e}", tasks_md_path.display()))?;
        let plan_tasks: Vec<&Task> = nb
            .tasks
            .iter()
            .filter(|t| t.plan_id.as_deref() == Some(plan.id.as_str()))
            .collect();

        for raw_line in tasks_md.lines() {
            let Some(item) = parse_top_level_checklist_line(raw_line) else {
                continue;
            };
            let (embedded_id, clean_title) = extract_embedded_task_id(item.body);
            let norm = normalize_title(&clean_title);
            match find_matching_task(&plan_tasks, embedded_id.as_deref(), &norm) {
                Some(task) => {
                    let expected_checked = task.status == "done";
                    if item.checked != expected_checked {
                        issues.push(SpecCheckIssue {
                            plan_id: plan.id.clone(),
                            kind: "checkbox_mismatch".into(),
                            message: format!(
                                "Task {} ({}) is '{}' in notebook but [{}] in tasks.md",
                                task.id,
                                clean_title,
                                task.status,
                                if item.checked { "x" } else { " " }
                            ),
                        });
                    }
                }
                None => {
                    issues.push(SpecCheckIssue {
                        plan_id: plan.id.clone(),
                        kind: "unimported_task".into(),
                        message: format!(
                            "Checklist item '{}' in tasks.md has no matching task in {}",
                            clean_title, plan.id
                        ),
                    });
                }
            }
        }
    }

    Ok(SpecCheckReport {
        checked_plans: plans.len(),
        issues,
    })
}
