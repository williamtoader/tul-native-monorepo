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

#[derive(Clone, Debug)]
enum GitOp {
    Status,
    Log,
    Branches,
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
    commits: Vec<CommitInfo>,
    branches: Vec<BranchInfo>,
    collapsed_dirs: BTreeSet<String>,
    filter_text: String,
    commit_msg: String,
    new_branch_name: String,
    last_error: Option<String>,
    queue: VecDeque<(Vec<String>, GitOp)>,
    running: Option<RunningGit>,
}

fn txt(text: impl Into<String>, muted: bool, bold: bool, mono: bool) -> UiNode {
    UiNode::Text {
        text: text.into(),
        muted,
        bold,
        mono,
    }
}

fn tab_btn(id: &str, label: &str, active: bool) -> UiNode {
    if active {
        UiNode::primary_button(id, label)
    } else {
        UiNode::button(id, label)
    }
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
            self.enqueue(
                vec![
                    "--no-optional-locks".into(),
                    "blame".into(),
                    "--porcelain".into(),
                    "-L".into(),
                    "1,200".into(),
                    "--".into(),
                    file.clone(),
                ],
                GitOp::ActiveBlame(file),
            );
        }
    }

    fn parse_status(&mut self, out: &str) {
        self.changes.clear();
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

    fn parse_log(&mut self, out: &str) {
        self.commits.clear();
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
            }
        }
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
        const MAX_DIRS: usize = 40;
        let total_dirs = by_dir.len();
        let mut nodes = Vec::new();
        for (dir, files) in by_dir.into_iter().take(MAX_DIRS) {
            let dir_key = format!("{section_id}:{dir}");
            let is_open = !self.collapsed_dirs.contains(&dir_key);
            let mut rows = Vec::new();
            for c in files.into_iter().take(25) {
                let (_, fname) = split_dir_file(&c.path);
                let mut actions = vec![UiNode::button(format!("diff:{}", c.path), "Diff")];
                if staged {
                    actions.push(UiNode::button(format!("unstage:{}", c.path), "−"));
                } else {
                    actions.push(UiNode::button(format!("stage:{}", c.path), "+"));
                    actions.push(UiNode::button(format!("discard:{}", c.path), "↺"));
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
            nodes.push(UiNode::Collapsible {
                id: format!("dir:{dir_key}"),
                title: dir.to_string(),
                badge: Some(rows.len().to_string()),
                open: is_open,
                children: rows,
            });
        }
        if total_dirs > MAX_DIRS {
            nodes.push(txt(
                format!(
                    "… and {} more directories (use filter to narrow)",
                    total_dirs - MAX_DIRS
                ),
                true,
                false,
                false,
            ));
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
                        GitOp::Log => self.parse_log(&buf),
                        GitOp::Branches => self.parse_branches(&buf),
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
                        self.enqueue(vec!["add".into(), "-A".into()], GitOp::MutateStatusOnly)
                    }
                    "git-unstage-all" => self.enqueue(
                        vec!["reset".into(), "HEAD".into()],
                        GitOp::MutateStatusOnly,
                    ),
                    other => {
                        if let Some(dir_key) = other.strip_prefix("dir:") {
                            if !self.collapsed_dirs.remove(dir_key) {
                                self.collapsed_dirs.insert(dir_key.to_string());
                            }
                        } else if let Some(p) = other.strip_prefix("open:") {
                            let _ = host::editor::open_file(p, None);
                        } else if let Some(p) = other.strip_prefix("diff:") {
                            self.enqueue(
                                vec!["--no-optional-locks".into(), "diff".into(), "--".into(), p.into()],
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
                            self.enqueue(
                                vec!["checkout".into(), "--".into(), p.into()],
                                GitOp::MutateStatusOnly,
                            );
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
                        } else {
                            return false;
                        }
                    }
                }
                true
            }
            UiEvent::InputChange { id, value } => {
                match id.as_str() {
                    "git-commit-input" => self.commit_msg = value,
                    "git-filter-input" => self.filter_text = value,
                    "git-new-branch" => self.new_branch_name = value,
                    _ => return false,
                }
                true
            }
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
        let toolbar = UiNode::toolbar(vec![
            UiNode::row(
                4.0,
                vec![
                    tab_btn("tab-changes", "Changes", self.tab == Tab::Changes),
                    tab_btn("tab-history", "History", self.tab == Tab::History),
                    tab_btn("tab-branches", "Branches", self.tab == Tab::Branches),
                ],
            ),
            UiNode::row(
                4.0,
                vec![
                    UiNode::button("git-fetch", "Fetch"),
                    UiNode::button("git-pull", "Pull"),
                    UiNode::button("git-push", "Push"),
                    UiNode::button("git-refresh", "↻"),
                ],
            ),
        ]);

        let mut body = Vec::new();
        if let Some(ref err) = self.last_error {
            body.push(UiNode::card(
                6.0,
                4.0,
                vec![txt("Error", false, true, false), txt(err, true, false, false)],
            ));
        }

        match self.tab {
            Tab::Changes => {
                body.push(UiNode::text_input(
                    "git-commit-input",
                    self.commit_msg.clone(),
                    "Commit message (Enter)...",
                    Some("Commit"),
                ));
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
                            UiNode::button("git-stage-all", "Stage All"),
                            UiNode::button("git-unstage-all", "Unstage All"),
                        ],
                    ),
                ]));
                body.push(UiNode::text_input(
                    "git-filter-input",
                    self.filter_text.clone(),
                    "Filter changed files...",
                    None,
                ));

                let conflicts: Vec<UiNode> = self
                    .changes
                    .iter()
                    .filter(|c| c.is_conflict())
                    .take(20)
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
                                    UiNode::button(format!("ours:{}", c.path), "Ours"),
                                    UiNode::button(format!("theirs:{}", c.path), "Theirs"),
                                    UiNode::primary_button(format!("stage:{}", c.path), "Resolved"),
                                ],
                            ),
                        ])
                    })
                    .collect();
                if !conflicts.is_empty() {
                    body.push(UiNode::section(
                        format!("Conflicts ({})", conflicts.len()),
                        conflicts,
                    ));
                }

                let staged_count = self.changes.iter().filter(|c| c.is_staged()).count();
                let unstaged_count = self.changes.iter().filter(|c| c.is_unstaged()).count();

                body.push(UiNode::section(
                    format!("Staged ({staged_count})"),
                    self.render_tree_section("staged", true),
                ));
                body.push(UiNode::section(
                    format!("Changes ({unstaged_count})"),
                    self.render_tree_section("unstaged", false),
                ));
            }
            Tab::History => {
                for c in self.commits.iter().take(25) {
                    body.push(row_between(vec![
                        UiNode::row(
                            6.0,
                            vec![UiNode::badge(c.hash.clone()), txt(&c.subject, false, true, false)],
                        ),
                        UiNode::row(
                            6.0,
                            vec![
                                txt(format!("{} · {}", c.author, c.when), true, false, false),
                                UiNode::button(format!("show-commit:{}", c.hash), "Diff"),
                            ],
                        ),
                    ]));
                }
            }
            Tab::Branches => {
                body.push(UiNode::text_input(
                    "git-new-branch",
                    self.new_branch_name.clone(),
                    "New branch name (Enter)...",
                    Some("Create"),
                ));
                for b in self.branches.iter().take(40) {
                    let right = if b.current {
                        UiNode::badge("current")
                    } else {
                        UiNode::button(format!("checkout:{}", b.name), "Checkout")
                    };
                    body.push(row_between(vec![
                        txt(&b.name, false, b.current, true),
                        right,
                    ]));
                }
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
        let status = UiNode::status_bar(
            format!("{branch_label} · {} changed", self.changes.len()),
            right_status,
        );

        UiNode::column(
            6.0,
            6.0,
            vec![
                toolbar,
                UiNode::scroll_column("git-studio-scroll", 4.0, body),
                status,
            ],
        )
    }
}

export_plugin!(GitStudioPlugin);
