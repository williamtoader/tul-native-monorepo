use std::collections::{BTreeMap, BTreeSet, VecDeque};
use tul_plugin_sdk::host::tools::{PollChunk, ToolHandle};
use tul_plugin_sdk::prelude::*;

#[derive(Clone, Debug, Default)]
struct FileChange {
    index_status: char,
    work_status: char,
    path: String,
}

impl FileChange {
    fn is_conflict(&self) -> bool {
        matches!(
            (self.index_status, self.work_status),
            ('U', _) | (_, 'U') | ('A', 'A') | ('D', 'D')
        )
    }
    fn is_staged(&self) -> bool {
        self.index_status != ' ' && self.index_status != '?'
    }
    fn is_unstaged(&self) -> bool {
        self.work_status != ' ' || (self.index_status == '?' && self.work_status == '?')
    }
    fn badge(&self) -> String {
        format!("{}{}", self.index_status, self.work_status)
            .trim()
            .to_string()
    }
}

#[derive(Clone, Debug, Default)]
struct CommitInfo {
    hash: String,
    author: String,
    when: String,
    subject: String,
}

#[derive(Clone, Debug, Default)]
struct BranchInfo {
    name: String,
    current: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum Tab {
    #[default]
    Changes,
    History,
    Branches,
}

const DEFAULT_DIR_PAGE: usize = 25;
const DEFAULT_FILE_PAGE: usize = 25;
const DEFAULT_CONFLICT_PAGE: usize = 20;
const DEFAULT_COMMIT_FILE_PAGE: usize = 60;
const DEFAULT_BRANCH_PAGE: usize = 40;
const DEFAULT_STASH_PAGE: usize = 20;

#[derive(Clone, Debug)]
enum GitOp {
    Status,
    Log,
    LogMore,
    Branches,
    Stashes,
    CommitFiles(String),
    ActiveDiff(String),
    ActiveBlame(String),
    OpenDiffInEditor(String),
    OpenCommitInEditor(String),
    MutateStatusOnly,
    MutateAndRefresh,
}

struct RunningGit {
    handle: ToolHandle,
    op: GitOp,
    buf: String,
    cmd_label: String,
    ticks: u32,
    max_ticks: u32,
}

#[derive(Default)]
pub struct GitStudioPlugin {
    tab: Tab,
    branch: String,
    ahead_behind: String,
    changes: Vec<FileChange>,
    truncated_changes: usize,
    commits: Vec<CommitInfo>,
    branches: Vec<BranchInfo>,
    stashes: Vec<(String, String)>,
    confirm_stage_all: bool,
    pending_confirm: Option<(String, String)>,
    blame_enabled: bool,
    blame_file: Option<String>,
    expanded_commits: BTreeSet<String>,
    commit_files: BTreeMap<String, Vec<(String, String)>>,
    toggled_dirs: BTreeSet<String>,
    dir_limits: BTreeMap<String, usize>,
    dir_file_limits: BTreeMap<String, usize>,
    conflict_limit: usize,
    commit_file_limits: BTreeMap<String, usize>,
    branch_limit: usize,
    stash_limit: usize,
    has_more_commits: bool,
    filter_text: String,
    commit_msg: String,
    new_branch_name: String,
    last_error: Option<String>,
    queue: VecDeque<(Vec<String>, GitOp)>,
    running: Option<RunningGit>,
}

fn row_between(children: Vec<UiNode>) -> UiNode {
    UiNode::Row {
        gap: Some(6.0),
        pad: None,
        justify: Some("between".into()),
        children,
    }
}

fn split_dir_file(path: &str) -> (&str, &str) {
    let clean = path.trim_end_matches('/');
    match clean.rsplit_once('/') {
        Some((dir, file)) => (dir, file),
        None => (".", clean),
    }
}

fn parse_hunk_header(line: &str) -> Option<(u32, u32, u32, u32)> {
    let rest = line.strip_prefix("@@ -")?;
    let (old_part, after_old) = rest.split_once(" +")?;
    let (new_part, _) = after_old.split_once(" @@")?;
    let parse_pair = |s: &str| -> Option<(u32, u32)> {
        if let Some((a, b)) = s.split_once(',') {
            Some((a.parse().ok()?, b.parse().ok()?))
        } else {
            Some((s.parse().ok()?, 1))
        }
    };
    let (os, oc) = parse_pair(old_part)?;
    let (ns, nc) = parse_pair(new_part)?;
    Some((os, oc, ns, nc))
}

fn parse_diff_decorations(diff: &str) -> Vec<EditorDecoration> {
    let mut out = Vec::new();
    for line in diff.lines() {
        if line.starts_with("@@ ")
            && let Some((_os, oc, ns, nc)) = parse_hunk_header(line)
        {
            if nc == 0 {
                let target = ns.max(1);
                out.push(EditorDecoration::GutterBar {
                    line: target,
                    tone: "deleted".into(),
                    tooltip: Some("Deleted lines".into()),
                });
                out.push(EditorDecoration::LineHighlight {
                    line: target,
                    tone: "deleted".into(),
                });
            } else {
                let tone = if oc == 0 { "added" } else { "modified" };
                for l in ns..ns.saturating_add(nc).min(ns + 200) {
                    out.push(EditorDecoration::GutterBar {
                        line: l,
                        tone: tone.into(),
                        tooltip: None,
                    });
                    out.push(EditorDecoration::LineHighlight {
                        line: l,
                        tone: tone.into(),
                    });
                }
            }
        }
    }
    out
}

fn parse_blame_decorations(blame: &str) -> Vec<EditorDecoration> {
    let mut out = Vec::new();
    let mut cur_line: u32 = 0;
    let mut author = String::new();
    let mut summary = String::new();
    for line in blame.lines() {
        if line.starts_with('\t') {
            if cur_line > 0 && !author.is_empty() {
                let text = if summary.is_empty() {
                    author.clone()
                } else {
                    format!("{author} · {summary}")
                };
                out.push(EditorDecoration::InlineText {
                    line: cur_line,
                    text,
                    tone: "muted".into(),
                });
            }
            cur_line = 0;
            continue;
        }
        if let Some(rest) = line.strip_prefix("author ") {
            author = rest.to_string();
        } else if let Some(rest) = line.strip_prefix("summary ") {
            summary = rest.to_string();
        } else {
            let mut parts = line.split_whitespace();
            if let (Some(hash), Some(_orig), Some(final_l)) =
                (parts.next(), parts.next(), parts.next())
                && hash.len() >= 8
                && hash.chars().all(|c| c.is_ascii_hexdigit())
                && let Ok(l) = final_l.parse::<u32>()
            {
                cur_line = l;
            }
        }
    }
    out
}

impl GitStudioPlugin {
    fn enqueue(&mut self, args: Vec<String>, op: GitOp) {
        self.queue.push_back((args, op));
        self.pump_queue();
    }

    fn pump_queue(&mut self) {
        if self.running.is_some() {
            return;
        }
        let cwd = host::context::active()
            .ok()
            .map(|c| c.workspace_root)
            .filter(|s| !s.is_empty());
        while let Some((args, op)) = self.queue.pop_front() {
            let cmd_label = args
                .iter()
                .find(|a| !a.starts_with('-'))
                .cloned()
                .unwrap_or_else(|| "git".into());
            let max_ticks = if matches!(cmd_label.as_str(), "fetch" | "pull" | "push") {
                400
            } else {
                120
            };
            match host::tools::spawn("git", args, cwd.clone()) {
                Ok(handle) => {
                    self.running = Some(RunningGit {
                        handle,
                        op,
                        buf: String::new(),
                        cmd_label,
                        ticks: 0,
                        max_ticks,
                    });
                    return;
                }
                Err(err) => {
                    self.last_error = Some(format!("git spawn failed: {err:?}"));
                }
            }
        }
    }

    fn refresh_status_only(&mut self) {
        self.enqueue(
            vec![
                "--no-optional-locks".into(),
                "status".into(),
                "--porcelain=v1".into(),
                "-b".into(),
            ],
            GitOp::Status,
        );
    }

    fn refresh_all(&mut self) {
        self.queue.clear();
        self.enqueue(
            vec![
                "--no-optional-locks".into(),
                "status".into(),
                "--porcelain=v1".into(),
                "-b".into(),
            ],
            GitOp::Status,
        );
        self.enqueue(
            vec![
                "--no-optional-locks".into(),
                "log".into(),
                "-n".into(),
                "25".into(),
                "--pretty=format:%h\t%an\t%ar\t%s".into(),
            ],
            GitOp::Log,
        );
        self.enqueue(
            vec!["--no-optional-locks".into(), "branch".into()],
            GitOp::Branches,
        );
        self.enqueue(
            vec![
                "--no-optional-locks".into(),
                "stash".into(),
                "list".into(),
                "--pretty=format:%gd\t%gs".into(),
            ],
            GitOp::Stashes,
        );
        if let Ok(ctx) = host::context::active()
            && let Some(file) = ctx.active_file
            && !ctx.workspace_root.is_empty()
            && file.starts_with(&ctx.workspace_root)
        {
            self.enqueue(
                vec![
                    "--no-optional-locks".into(),
                    "diff".into(),
                    "-U0".into(),
                    "--".into(),
                    file.clone(),
                ],
                GitOp::ActiveDiff(file.clone()),
            );
            if self.blame_enabled {
                self.blame_file = Some(file.clone());
                self.enqueue(
                    vec![
                        "--no-optional-locks".into(),
                        "blame".into(),
                        "--porcelain".into(),
                        "-L".into(),
                        "1,500".into(),
                        "--".into(),
                        file.clone(),
                    ],
                    GitOp::ActiveBlame(file),
                );
            }
        }
    }

    fn parse_status(&mut self, out: &str) {
        const MAX_PARSED_CHANGES: usize = 50_000;
        self.changes.clear();
        self.truncated_changes = 0;
        self.ahead_behind.clear();
        for line in out.lines() {
            if let Some(rest) = line.strip_prefix("## ") {
                if let Some((b, ab)) = rest.split_once(" [") {
                    self.branch = b.split("...").next().unwrap_or(b).to_string();
                    self.ahead_behind = ab.trim_end_matches(']').to_string();
                } else {
                    self.branch = rest.split("...").next().unwrap_or(rest).to_string();
                }
                continue;
            }
            if line.len() >= 4 {
                if self.changes.len() >= MAX_PARSED_CHANGES {
                    self.truncated_changes += 1;
                    continue;
                }
                let mut chars = line.chars();
                let x = chars.next().unwrap_or(' ');
                let y = chars.next().unwrap_or(' ');
                let path = line[3..].trim().to_string();
                self.changes.push(FileChange {
                    index_status: x,
                    work_status: y,
                    path,
                });
            }
        }
    }

    fn parse_log(&mut self, out: &str, append: bool) {
        if !append {
            self.commits.clear();
        }
        let mut batch = 0usize;
        for line in out.lines() {
            let mut cols = line.splitn(4, '\t');
            if let (Some(h), Some(a), Some(w), Some(s)) =
                (cols.next(), cols.next(), cols.next(), cols.next())
            {
                self.commits.push(CommitInfo {
                    hash: h.to_string(),
                    author: a.to_string(),
                    when: w.to_string(),
                    subject: s.to_string(),
                });
                batch += 1;
            }
        }
        self.has_more_commits = batch >= 25;
    }

    fn parse_branches(&mut self, out: &str) {
        self.branches.clear();
        for line in out.lines() {
            let current = line.starts_with("* ");
            let name = line.trim_start_matches("* ").trim().to_string();
            if !name.is_empty() {
                self.branches.push(BranchInfo { name, current });
            }
        }
    }

    fn parse_stashes(&mut self, out: &str) {
        self.stashes.clear();
        for line in out.lines() {
            if let Some((r, msg)) = line.split_once('\t') {
                self.stashes.push((r.trim().to_string(), msg.trim().to_string()));
            }
        }
    }

    fn parse_commit_files(&mut self, hash: String, out: &str) {
        let mut entries = Vec::new();
        for line in out.lines().take(10_000) {
            let mut cols = line.split('\t');
            if let Some(status) = cols.next()
                && let Some(path) = cols.last()
            {
                let st = status.trim().to_string();
                let p = path.trim().to_string();
                if !st.is_empty() && !p.is_empty() {
                    entries.push((st, p));
                }
            }
        }
        self.commit_files.insert(hash, entries);
    }

    fn render_tree_section(&self, section_id: &str, staged: bool) -> Vec<UiNode> {
        let needle = self.filter_text.trim().to_lowercase();
        let mut by_dir: BTreeMap<&str, Vec<&FileChange>> = BTreeMap::new();
        for c in &self.changes {
            let matches_kind = if staged { c.is_staged() } else { c.is_unstaged() };
            if !matches_kind {
                continue;
            }
            if !needle.is_empty() && !c.path.to_lowercase().contains(&needle) {
                continue;
            }
            let (dir, _) = split_dir_file(&c.path);
            by_dir.entry(dir).or_default().push(c);
        }
        if by_dir.is_empty() {
            return vec![txt(
                if staged {
                    "No staged changes."
                } else {
                    "Working tree clean."
                },
                true,
                false,
                false,
            )];
        }
        let dir_limit = *self.dir_limits.get(section_id).unwrap_or(&DEFAULT_DIR_PAGE);
        let total_dirs = by_dir.len();
        let total_files: usize = by_dir.values().map(|v| v.len()).sum();
        let default_open = total_files <= 30 || !needle.is_empty();
        let mut nodes = Vec::new();
        for (dir, files) in by_dir.into_iter().take(dir_limit) {
            let dir_key = format!("{section_id}:{dir}");
            let is_open = if self.toggled_dirs.contains(&dir_key) {
                !default_open
            } else {
                default_open
            };
            let file_count = files.len();
            let file_limit = *self.dir_file_limits.get(&dir_key).unwrap_or(&DEFAULT_FILE_PAGE);
            let mut rows = Vec::new();
            if is_open {
                for c in files.into_iter().take(file_limit) {
                    let (_, fname) = split_dir_file(&c.path);
                    let mut actions = vec![
                        UiNode::button(format!("diff:{}", c.path), "Diff")
                            .with_tooltip("Open file diff"),
                    ];
                    if staged {
                        actions.push(
                            UiNode::button(format!("unstage:{}", c.path), "−")
                                .with_tooltip("Unstage file"),
                        );
                    } else {
                        actions.push(
                            UiNode::button(format!("stage:{}", c.path), "+")
                                .with_tooltip("Stage file"),
                        );
                        actions.push(
                            UiNode::button(format!("discard:{}", c.path), "↺")
                                .with_tooltip("Discard unstaged changes"),
                        );
                    }
                    rows.push(row_between(vec![
                        UiNode::row(
                            4.0,
                            vec![
                                UiNode::badge(c.badge()),
                                UiNode::button(format!("open:{}", c.path), fname),
                            ],
                        ),
                        UiNode::row(2.0, actions),
                    ]));
                }
                if file_count > file_limit {
                    rows.push(
                        UiNode::button(
                            format!("load-more-files:{dir_key}"),
                            format!("Load more files ({}/{file_count})", file_limit.min(file_count)),
                        )
                        .with_tooltip("Load more changed files in this directory"),
                    );
                }
            }
            nodes.push(UiNode::Collapsible {
                id: format!("dir:{dir_key}"),
                title: dir.to_string(),
                badge: Some(file_count.to_string()),
                open: is_open,
                children: rows,
            });
        }
        if total_dirs > dir_limit {
            nodes.push(
                UiNode::button(
                    format!("load-more-dirs:{section_id}"),
                    format!("Load more directories ({dir_limit}/{total_dirs})"),
                )
                .with_tooltip("Show more directories"),
            );
        }
        nodes
    }
}

impl Plugin for GitStudioPlugin {
    fn init(&mut self) {
        self.refresh_all();
        host::log("info", "git-studio-rs initialized");
    }

    fn poll_tick(&mut self) -> bool {
        let Some(mut cur) = self.running.take() else {
            self.pump_queue();
            return false;
        };
        loop {
            match cur.handle.poll_read() {
                Ok(PollChunk::Data(bytes)) => {
                    cur.buf.push_str(&String::from_utf8_lossy(&bytes));
                }
                Ok(PollChunk::Pending) => {
                    cur.ticks += 1;
                    if cur.ticks >= cur.max_ticks {
                        let _ = cur.handle.kill();
                        self.last_error = Some(format!("git {} timed out", cur.cmd_label));
                        self.pump_queue();
                        return true;
                    }
                    self.running = Some(cur);
                    return false;
                }
                Ok(PollChunk::Eof) => {
                    let buf = cur.buf;
                    match cur.op {
                        GitOp::Status => self.parse_status(&buf),
                        GitOp::Log => self.parse_log(&buf, false),
                        GitOp::LogMore => self.parse_log(&buf, true),
                        GitOp::Branches => self.parse_branches(&buf),
                        GitOp::Stashes => self.parse_stashes(&buf),
                        GitOp::CommitFiles(hash) => self.parse_commit_files(hash, &buf),
                        GitOp::ActiveDiff(file) => {
                            let decs = parse_diff_decorations(&buf);
                            let _ = host::editor::set_layer(file, "git-diff", decs);
                        }
                        GitOp::ActiveBlame(file) => {
                            let decs = parse_blame_decorations(&buf);
                            let _ = host::editor::set_layer(file, "git-blame", decs);
                        }
                        GitOp::OpenDiffInEditor(path) => {
                            let (_, fname) = split_dir_file(&path);
                            let content = if buf.trim().is_empty() {
                                format!("No diff for {path}\n")
                            } else {
                                buf
                            };
                            let _ = host::editor::open_virtual_doc(format!("{fname}.diff"), content);
                        }
                        GitOp::OpenCommitInEditor(hash) => {
                            let _ =
                                host::editor::open_virtual_doc(format!("commit-{hash}.diff"), buf);
                        }
                        GitOp::MutateStatusOnly => {
                            let err_lines: Vec<&str> = buf
                                .lines()
                                .filter(|l| l.starts_with("fatal:") || l.starts_with("error:"))
                                .collect();
                            self.last_error = if err_lines.is_empty() {
                                None
                            } else {
                                Some(err_lines.join("\n"))
                            };
                            self.refresh_status_only();
                        }
                        GitOp::MutateAndRefresh => {
                            let err_lines: Vec<&str> = buf
                                .lines()
                                .filter(|l| l.starts_with("fatal:") || l.starts_with("error:"))
                                .collect();
                            self.last_error = if err_lines.is_empty() {
                                None
                            } else {
                                Some(err_lines.join("\n"))
                            };
                            self.refresh_all();
                        }
                    }
                    self.pump_queue();
                    return true;
                }
                Err(err) => {
                    self.last_error = Some(format!("git read error: {err:?}"));
                    self.pump_queue();
                    return true;
                }
            }
        }
    }

    fn on_command(&mut self, command: &str) -> bool {
        match command {
            "git_studio.toggle_blame" => {
                self.blame_enabled = !self.blame_enabled;
                let active_file = host::context::active().ok().and_then(|c| c.active_file);
                if self.blame_enabled {
                    if let Some(file) = active_file {
                        self.blame_file = Some(file.clone());
                        self.enqueue(
                            vec![
                                "--no-optional-locks".into(),
                                "blame".into(),
                                "--porcelain".into(),
                                "-L".into(),
                                "1,500".into(),
                                "--".into(),
                                file.clone(),
                            ],
                            GitOp::ActiveBlame(file),
                        );
                    }
                    host::log("info", "Git Blame enabled");
                } else {
                    if let Some(file) = active_file {
                        let _ = host::editor::set_layer(file, "git-blame", Vec::new());
                    }
                    if let Some(prev) = self.blame_file.take() {
                        let _ = host::editor::set_layer(prev, "git-blame", Vec::new());
                    }
                    host::log("info", "Git Blame disabled");
                }
                true
            }
            _ => false,
        }
    }

    fn on_event(&mut self, event: UiEvent) -> bool {
        match event {
            UiEvent::Click { id } => {
                match id.as_str() {
                    "tab-changes" => self.tab = Tab::Changes,
                    "tab-history" => self.tab = Tab::History,
                    "tab-branches" => self.tab = Tab::Branches,
                    "git-refresh" => {
                        if let Some(cur) = self.running.take() {
                            let _ = cur.handle.kill();
                        }
                        self.last_error = None;
                        self.refresh_all();
                    }
                    "git-fetch" => self.enqueue(vec!["fetch".into()], GitOp::MutateAndRefresh),
                    "git-pull" => self.enqueue(vec!["pull".into()], GitOp::MutateAndRefresh),
                    "git-push" => self.enqueue(vec!["push".into()], GitOp::MutateAndRefresh),
                    "git-stage-all" => {
                        let unstaged_total =
                            self.changes.iter().filter(|c| c.is_unstaged()).count()
                                + self.truncated_changes;
                        if unstaged_total > 500 && !self.confirm_stage_all {
                            self.confirm_stage_all = true;
                        } else {
                            self.confirm_stage_all = false;
                            self.enqueue(vec!["add".into(), "-A".into()], GitOp::MutateStatusOnly);
                        }
                    }
                    "git-confirm-stage-all" => {
                        self.confirm_stage_all = false;
                        self.enqueue(vec!["add".into(), "-A".into()], GitOp::MutateStatusOnly);
                    }
                    "git-cancel-stage-all" => {
                        self.confirm_stage_all = false;
                    }
                    "git-confirm-destructive" => {
                        if let Some((action, _)) = self.pending_confirm.take() {
                            if let Some(p) = action.strip_prefix("discard:") {
                                self.enqueue(
                                    vec!["checkout".into(), "--".into(), p.into()],
                                    GitOp::MutateStatusOnly,
                                );
                            } else if let Some(b) = action.strip_prefix("delete-branch:") {
                                self.enqueue(
                                    vec!["branch".into(), "-d".into(), b.into()],
                                    GitOp::MutateAndRefresh,
                                );
                            } else if let Some(r) = action.strip_prefix("stash-drop:") {
                                self.enqueue(
                                    vec!["stash".into(), "drop".into(), r.into()],
                                    GitOp::MutateAndRefresh,
                                );
                            }
                        }
                    }
                    "git-cancel-destructive" => {
                        self.pending_confirm = None;
                    }
                    "git-dismiss-error" => {
                        self.last_error = None;
                    }
                    "git-stash-push" => {
                        self.enqueue(
                            vec!["stash".into(), "push".into(), "-u".into()],
                            GitOp::MutateAndRefresh,
                        );
                    }
                    "git-unstage-all" => self.enqueue(
                        vec!["reset".into(), "HEAD".into()],
                        GitOp::MutateStatusOnly,
                    ),
                    "load-more-conflicts" => {
                        self.conflict_limit =
                            self.conflict_limit.max(DEFAULT_CONFLICT_PAGE) + DEFAULT_CONFLICT_PAGE;
                    }
                    "load-more-commits" => {
                        let skip = self.commits.len().to_string();
                        self.enqueue(
                            vec![
                                "--no-optional-locks".into(),
                                "log".into(),
                                "--skip".into(),
                                skip,
                                "-n".into(),
                                "25".into(),
                                "--pretty=format:%h\t%an\t%ar\t%s".into(),
                            ],
                            GitOp::LogMore,
                        );
                    }
                    "load-more-branches" => {
                        self.branch_limit =
                            self.branch_limit.max(DEFAULT_BRANCH_PAGE) + DEFAULT_BRANCH_PAGE;
                    }
                    "load-more-stashes" => {
                        self.stash_limit =
                            self.stash_limit.max(DEFAULT_STASH_PAGE) + DEFAULT_STASH_PAGE;
                    }
                    other => {
                        if let Some(section_id) = other.strip_prefix("load-more-dirs:") {
                            let entry = self
                                .dir_limits
                                .entry(section_id.to_string())
                                .or_insert(DEFAULT_DIR_PAGE);
                            *entry += DEFAULT_DIR_PAGE;
                        } else if let Some(dir_key) = other.strip_prefix("load-more-files:") {
                            let entry = self
                                .dir_file_limits
                                .entry(dir_key.to_string())
                                .or_insert(DEFAULT_FILE_PAGE);
                            *entry += 50;
                        } else if let Some(hash) = other.strip_prefix("load-more-commit-files:") {
                            let entry = self
                                .commit_file_limits
                                .entry(hash.to_string())
                                .or_insert(DEFAULT_COMMIT_FILE_PAGE);
                            *entry += DEFAULT_COMMIT_FILE_PAGE;
                        } else if let Some(dir_key) = other.strip_prefix("dir:") {
                            if !self.toggled_dirs.remove(dir_key) {
                                self.toggled_dirs.insert(dir_key.to_string());
                            }
                        } else if let Some(p) = other.strip_prefix("open:") {
                            let _ = host::editor::open_file(p, None);
                        } else if let Some(p) = other.strip_prefix("diff:") {
                            self.enqueue(
                                vec!["--no-optional-locks".into(), "diff".into(), "-U99999".into(), "--".into(), p.into()],
                                GitOp::OpenDiffInEditor(p.into()),
                            );
                        } else if let Some(p) = other.strip_prefix("ours:") {
                            self.enqueue(
                                vec!["checkout".into(), "--ours".into(), "--".into(), p.into()],
                                GitOp::MutateStatusOnly,
                            );
                        } else if let Some(p) = other.strip_prefix("theirs:") {
                            self.enqueue(
                                vec!["checkout".into(), "--theirs".into(), "--".into(), p.into()],
                                GitOp::MutateStatusOnly,
                            );
                        } else if let Some(p) = other.strip_prefix("stage:") {
                            self.enqueue(
                                vec!["add".into(), "--".into(), p.into()],
                                GitOp::MutateStatusOnly,
                            );
                        } else if let Some(p) = other.strip_prefix("unstage:") {
                            self.enqueue(
                                vec!["reset".into(), "HEAD".into(), "--".into(), p.into()],
                                GitOp::MutateStatusOnly,
                            );
                        } else if let Some(p) = other.strip_prefix("discard:") {
                            self.pending_confirm = Some((
                                format!("discard:{p}"),
                                format!("Discard unstaged changes to `{p}`?"),
                            ));
                        } else if let Some(h) = other.strip_prefix("commit:") {
                            if !self.expanded_commits.remove(h) {
                                self.expanded_commits.insert(h.to_string());
                                if !self.commit_files.contains_key(h) {
                                    self.enqueue(
                                        vec![
                                            "--no-optional-locks".into(),
                                            "diff-tree".into(),
                                            "--no-commit-id".into(),
                                            "--name-status".into(),
                                            "-r".into(),
                                            "--root".into(),
                                            h.into(),
                                        ],
                                        GitOp::CommitFiles(h.into()),
                                    );
                                }
                            }
                        } else if let Some(rest) = other.strip_prefix("commit-file-diff:") {
                            if let Some((hash, path)) = rest.split_once(':') {
                                self.enqueue(
                                    vec![
                                        "--no-optional-locks".into(),
                                        "show".into(),
                                        "-U99999".into(),
                                        hash.into(),
                                        "--".into(),
                                        path.into(),
                                    ],
                                    GitOp::OpenDiffInEditor(path.into()),
                                );
                            }
                        } else if let Some(h) = other.strip_prefix("show-commit:") {
                            self.enqueue(
                                vec![
                                    "--no-optional-locks".into(),
                                    "show".into(),
                                    "--stat".into(),
                                    "-p".into(),
                                    h.into(),
                                ],
                                GitOp::OpenCommitInEditor(h.into()),
                            );
                        } else if let Some(b) = other.strip_prefix("checkout:") {
                            self.enqueue(
                                vec!["checkout".into(), b.into()],
                                GitOp::MutateAndRefresh,
                            );
                        } else if let Some(b) = other.strip_prefix("merge:") {
                            self.enqueue(
                                vec!["merge".into(), b.into()],
                                GitOp::MutateAndRefresh,
                            );
                        } else if let Some(b) = other.strip_prefix("delete-branch:") {
                            self.pending_confirm = Some((
                                format!("delete-branch:{b}"),
                                format!("Delete branch `{b}`?"),
                            ));
                        } else if let Some(r) = other.strip_prefix("stash-pop:") {
                            self.enqueue(
                                vec!["stash".into(), "pop".into(), r.into()],
                                GitOp::MutateAndRefresh,
                            );
                        } else if let Some(r) = other.strip_prefix("stash-drop:") {
                            self.pending_confirm = Some((
                                format!("stash-drop:{r}"),
                                format!("Drop stash `{r}`?"),
                            ));
                        } else {
                            return false;
                        }
                    }
                }
                true
            }
            UiEvent::InputChange { id, value } => match id.as_str() {
                "git-commit-input" => {
                    self.commit_msg = value;
                    false
                }
                "git-new-branch" => {
                    self.new_branch_name = value;
                    false
                }
                "git-filter-input" => {
                    self.filter_text = value;
                    true
                }
                _ => false,
            },
            UiEvent::InputSubmit { id, value } => {
                let v = value.trim().to_string();
                if v.is_empty() {
                    return false;
                }
                match id.as_str() {
                    "git-commit-input" => {
                        self.commit_msg.clear();
                        self.enqueue(
                            vec!["commit".into(), "-m".into(), v],
                            GitOp::MutateAndRefresh,
                        );
                        true
                    }
                    "git-new-branch" => {
                        self.new_branch_name.clear();
                        self.enqueue(
                            vec!["checkout".into(), "-b".into(), v],
                            GitOp::MutateAndRefresh,
                        );
                        true
                    }
                    _ => false,
                }
            }
            UiEvent::SelectRow { .. } => false,
        }
    }

    fn render(&self, _panel_id: &str) -> UiNode {
        let active_tab_id = match self.tab {
            Tab::Changes => "tab-changes",
            Tab::History => "tab-history",
            Tab::Branches => "tab-branches",
        };
        let toolbar = UiNode::toolbar(vec![
            segmented(
                "git-studio-tabs",
                &[
                    ("tab-changes", "Changes"),
                    ("tab-history", "History"),
                    ("tab-branches", "Branches"),
                ],
                active_tab_id,
            ),
            UiNode::row(
                4.0,
                vec![
                    UiNode::button("git-fetch", "Fetch").with_tooltip("Fetch from remote"),
                    UiNode::button("git-pull", "Pull").with_tooltip("Pull from remote"),
                    UiNode::button("git-push", "Push").with_tooltip("Push to remote"),
                    UiNode::button("git-refresh", "Refresh").with_tooltip("Refresh git status"),
                ],
            ),
        ]);

        let mut body = Vec::new();
        if let Some(ref err) = self.last_error {
            body.push(UiNode::Card {
                tone: Some("error".to_string()),
                pad: Some(8.0),
                gap: Some(4.0),
                children: vec![
                    row_between(vec![
                        txt("Error", false, true, false),
                        UiNode::button("git-dismiss-error", "Dismiss"),
                    ]),
                    txt(err, true, false, false),
                ],
            });
        }
        if let Some((_, ref desc)) = self.pending_confirm {
            body.push(UiNode::Card {
                tone: Some("warning".to_string()),
                pad: Some(8.0),
                gap: Some(6.0),
                children: vec![
                    txt(desc, false, true, false),
                    UiNode::row(
                        6.0,
                        vec![
                            UiNode::button_tone("git-confirm-destructive", "Confirm", Tone::Danger),
                            UiNode::button("git-cancel-destructive", "Cancel"),
                        ],
                    ),
                ],
            });
        }

        match self.tab {
            Tab::Changes => {
                body.push(UiNode::TextInput {
                    id: "git-commit-input".to_string(),
                    value: self.commit_msg.clone(),
                    placeholder: "Commit message (Enter)...".to_string(),
                    submit_label: Some("Commit".to_string()),
                    style: Some("inline".to_string()),
                    clear_on_submit: Some(true),
                });
                let branch_pill = if self.branch.is_empty() {
                    "⎇ git".to_string()
                } else {
                    format!("⎇ {}", self.branch)
                };
                body.push(row_between(vec![
                    UiNode::badge(branch_pill),
                    UiNode::row(
                        4.0,
                        vec![
                            UiNode::button("git-stash-push", "Stash")
                                .with_tooltip("Stash current working tree changes"),
                            UiNode::button("git-stage-all", "Stage All")
                                .with_tooltip("Stage all modified and untracked files"),
                            UiNode::button("git-unstage-all", "Unstage All")
                                .with_tooltip("Unstage all staged changes"),
                        ],
                    ),
                ]));
                if self.confirm_stage_all {
                    let unstaged_total =
                        self.changes.iter().filter(|c| c.is_unstaged()).count()
                            + self.truncated_changes;
                    body.push(UiNode::card(
                        6.0,
                        4.0,
                        vec![
                            txt(
                                format!("Stage {unstaged_total} files? Check .gitignore if this includes build artifacts."),
                                false,
                                true,
                                false,
                            ),
                            UiNode::row(
                                4.0,
                                vec![
                                    UiNode::primary_button(
                                        "git-confirm-stage-all",
                                        format!("Confirm Stage All ({unstaged_total})"),
                                    ),
                                    UiNode::button("git-cancel-stage-all", "Cancel"),
                                ],
                            ),
                        ],
                    ));
                }
                body.push(UiNode::inline_input(
                    "git-filter-input",
                    self.filter_text.clone(),
                    "Filter changed files...",
                ));

                let all_conflicts: Vec<&FileChange> =
                    self.changes.iter().filter(|c| c.is_conflict()).collect();
                let total_conflicts = all_conflicts.len();
                let conflict_limit = if self.conflict_limit == 0 {
                    DEFAULT_CONFLICT_PAGE
                } else {
                    self.conflict_limit
                };
                let mut conflicts: Vec<UiNode> = all_conflicts
                    .into_iter()
                    .take(conflict_limit)
                    .map(|c| {
                        row_between(vec![
                            UiNode::row(
                                4.0,
                                vec![
                                    UiNode::badge(c.badge()),
                                    UiNode::button(format!("open:{}", c.path), &c.path),
                                ],
                            ),
                            UiNode::row(
                                2.0,
                                vec![
                                    UiNode::button(format!("ours:{}", c.path), "Ours")
                                        .with_tooltip("Resolve conflict using ours"),
                                    UiNode::button(format!("theirs:{}", c.path), "Theirs")
                                        .with_tooltip("Resolve conflict using theirs"),
                                    UiNode::primary_button(format!("stage:{}", c.path), "Resolved")
                                        .with_tooltip("Mark conflict as resolved and stage"),
                                ],
                            ),
                        ])
                    })
                    .collect();
                if total_conflicts > conflict_limit {
                    conflicts.push(
                        UiNode::button(
                            "load-more-conflicts",
                            format!("Load more conflicts ({conflict_limit}/{total_conflicts})"),
                        )
                        .with_tooltip("Load more conflicted files"),
                    );
                }
                let has_conflicts = !conflicts.is_empty();
                if has_conflicts {
                    body.push(UiNode::section(
                        format!("Conflicts ({total_conflicts})"),
                        conflicts,
                    ));
                }

                let staged_count = self.changes.iter().filter(|c| c.is_staged()).count();
                let unstaged_count = self.changes.iter().filter(|c| c.is_unstaged()).count();

                if self.changes.is_empty() && !has_conflicts {
                    body.push(UiNode::empty_state_with_icon(
                        "git",
                        if self.running.is_some() {
                            "Loading Git Status…"
                        } else {
                            "Working Tree Clean"
                        },
                        if self.running.is_some() {
                            "Querying repository status."
                        } else {
                            "No modified or untracked files in this repository."
                        },
                        Some("git-refresh"),
                        Some("Refresh"),
                    ));
                } else {
                    body.push(UiNode::section(
                        format!("Staged ({staged_count})"),
                        self.render_tree_section("staged", true),
                    ));
                    body.push(UiNode::section(
                        format!("Changes ({unstaged_count})"),
                        self.render_tree_section("unstaged", false),
                    ));
                }
                if self.truncated_changes > 0 {
                    body.push(txt(
                        format!(
                            "Showing first {} changes (+{} more not shown)",
                            self.changes.len(),
                            self.truncated_changes
                        ),
                        true,
                        false,
                        false,
                    ));
                }
            }
            Tab::History => {
                if self.commits.is_empty() {
                    body.push(UiNode::empty_state_with_icon(
                        "git",
                        if self.running.is_some() {
                            "Loading Commit History…"
                        } else {
                            "No Commits Found"
                        },
                        "Refresh to load recent git commits.",
                        Some("git-refresh"),
                        Some("Refresh"),
                    ));
                }
                for c in &self.commits {
                    let is_open = self.expanded_commits.contains(&c.hash);
                    let mut children = Vec::new();
                    if is_open {
                        children.push(row_between(vec![
                            txt(format!("Author: {}", c.author), true, false, false),
                            UiNode::button(format!("show-commit:{}", c.hash), "Full Diff"),
                        ]));
                        if let Some(files) = self.commit_files.get(&c.hash) {
                            let file_limit = *self
                                .commit_file_limits
                                .get(&c.hash)
                                .unwrap_or(&DEFAULT_COMMIT_FILE_PAGE);
                            for (status, path) in files.iter().take(file_limit) {
                                children.push(row_between(vec![
                                    UiNode::row(
                                        4.0,
                                        vec![
                                            UiNode::badge(status.clone()),
                                            UiNode::button(format!("open:{path}"), path.clone()),
                                        ],
                                    ),
                                    UiNode::button(
                                        format!("commit-file-diff:{}:{path}", c.hash),
                                        "Diff",
                                    )
                                    .with_tooltip("View file diff in commit"),
                                ]));
                            }
                            if files.len() > file_limit {
                                children.push(
                                    UiNode::button(
                                        format!("load-more-commit-files:{}", c.hash),
                                        format!("Load more files ({file_limit}/{})", files.len()),
                                    )
                                    .with_tooltip("Load more files in this commit"),
                                );
                            }
                        } else {
                            children.push(txt("Loading changed files…", true, false, false));
                        }
                    }
                    body.push(UiNode::Collapsible {
                        id: format!("commit:{}", c.hash),
                        title: format!("{} · {} ({})", c.hash, c.subject, c.when),
                        badge: self
                            .commit_files
                            .get(&c.hash)
                            .map(|f| f.len().to_string()),
                        open: is_open,
                        children,
                    });
                }
                if self.has_more_commits {
                    body.push(
                        UiNode::button(
                            "load-more-commits",
                            format!("Load more commits… ({} loaded)", self.commits.len()),
                        )
                        .with_tooltip("Fetch the next 25 commits from git history"),
                    );
                }
            }
            Tab::Branches => {
                body.push(UiNode::TextInput {
                    id: "git-new-branch".to_string(),
                    value: self.new_branch_name.clone(),
                    placeholder: "New branch name (Enter)...".to_string(),
                    submit_label: Some("Create".to_string()),
                    style: Some("inline".to_string()),
                    clear_on_submit: Some(true),
                });
                let branch_limit = if self.branch_limit == 0 {
                    DEFAULT_BRANCH_PAGE
                } else {
                    self.branch_limit
                };
                for b in self.branches.iter().take(branch_limit) {
                    let right = if b.current {
                        UiNode::badge("current")
                    } else {
                        UiNode::row(
                            2.0,
                            vec![
                                UiNode::button(format!("checkout:{}", b.name), "Checkout")
                                    .with_tooltip("Switch to branch"),
                                UiNode::button(format!("merge:{}", b.name), "Merge")
                                    .with_tooltip("Merge branch into current branch"),
                                UiNode::button(format!("delete-branch:{}", b.name), "Delete")
                                    .with_tooltip("Delete local branch"),
                            ],
                        )
                    };
                    body.push(row_between(vec![
                        txt(&b.name, false, b.current, true),
                        right,
                    ]));
                }
                if self.branches.len() > branch_limit {
                    body.push(
                        UiNode::button(
                            "load-more-branches",
                            format!("Load more branches ({branch_limit}/{})", self.branches.len()),
                        )
                        .with_tooltip("Load more local branches"),
                    );
                }
                let stash_limit = if self.stash_limit == 0 {
                    DEFAULT_STASH_PAGE
                } else {
                    self.stash_limit
                };
                let mut stash_nodes = vec![UiNode::button("git-stash-push", "Stash Push")];
                for (r, msg) in self.stashes.iter().take(stash_limit) {
                    stash_nodes.push(row_between(vec![
                        UiNode::row(4.0, vec![UiNode::badge(r.clone()), txt(msg, true, false, false)]),
                        UiNode::row(
                            2.0,
                            vec![
                                UiNode::button(format!("stash-pop:{r}"), "Pop")
                                    .with_tooltip("Apply and remove stash"),
                                UiNode::button(format!("stash-drop:{r}"), "Drop")
                                    .with_tooltip("Discard stash"),
                            ],
                        ),
                    ]));
                }
                if self.stashes.len() > stash_limit {
                    stash_nodes.push(
                        UiNode::button(
                            "load-more-stashes",
                            format!("Load more stashes ({stash_limit}/{})", self.stashes.len()),
                        )
                        .with_tooltip("Load more git stashes"),
                    );
                }
                body.push(UiNode::section(
                    format!("Stashes ({})", self.stashes.len()),
                    stash_nodes,
                ));
            }
        }

        let branch_label = if self.branch.is_empty() {
            "git".to_string()
        } else if self.ahead_behind.is_empty() {
            format!("⎇ {}", self.branch)
        } else {
            format!("⎇ {} ({})", self.branch, self.ahead_behind)
        };
        let right_status = match &self.running {
            Some(cur) => format!("Running git {}...", cur.cmd_label),
            None => "Ready".to_string(),
        };
        let total_changed = self.changes.len() + self.truncated_changes;
        let status = UiNode::status_bar(
            format!("{branch_label} · {total_changed} changed"),
            right_status,
        );

        UiNode::column(
            0.0,
            0.0,
            vec![
                toolbar,
                UiNode::scroll_column("git-studio-scroll", 4.0, body),
                status,
            ],
        )
    }
}

export_plugin!(GitStudioPlugin);

#[cfg(test)]
mod tests {
    use super::*;

    fn has_button_id(node: &UiNode, needle: &str) -> bool {
        match node {
            UiNode::Button { id, .. } => id == needle,
            UiNode::Column { children, .. }
            | UiNode::Row { children, .. }
            | UiNode::ScrollColumn { children, .. }
            | UiNode::Toolbar { children }
            | UiNode::Section { children, .. }
            | UiNode::Card { children, .. }
            | UiNode::Collapsible { children, .. } => {
                children.iter().any(|c| has_button_id(c, needle))
            }
            _ => false,
        }
    }

    #[test]
    fn tree_section_emits_lazy_load_buttons_and_expands_limits_on_click() {
        let mut p = GitStudioPlugin::default();
        for d in 0..30 {
            p.changes.push(FileChange {
                index_status: ' ',
                work_status: 'M',
                path: format!("dir_{d:02}/file.rs"),
            });
        }
        let nodes = p.render_tree_section("unstaged", false);
        assert!(nodes.iter().any(|n| has_button_id(n, "load-more-dirs:unstaged")));
        p.on_event(UiEvent::Click {
            id: "load-more-dirs:unstaged".into(),
        });
        let nodes2 = p.render_tree_section("unstaged", false);
        assert!(!nodes2.iter().any(|n| has_button_id(n, "load-more-dirs:unstaged")));
    }

    #[test]
    fn parse_log_append_preserves_previous_commits_and_tracks_has_more() {
        let mut p = GitStudioPlugin::default();
        let batch1: String = (0..25)
            .map(|i| format!("h{i}\tAlice\t1h\tmsg {i}\n"))
            .collect();
        p.parse_log(&batch1, false);
        assert_eq!(p.commits.len(), 25);
        assert!(p.has_more_commits);

        p.parse_log("h25\tBob\t2h\tlast\n", true);
        assert_eq!(p.commits.len(), 26);
        assert!(!p.has_more_commits);
    }
}
