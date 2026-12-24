use serde::{Deserialize, Deserializer};
use tul_plugin_sdk::host::tools::{PollChunk, ToolHandle};
use tul_plugin_sdk::prelude::*;

fn de_str<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Option::<String>::deserialize(d).map(|o| o.unwrap_or_default())
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Notebook {
    project: String,
    plans: Vec<Plan>,
    tasks: Vec<Task>,
    problems: Vec<Problem>,
    notes: Vec<Note>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Plan {
    #[serde(default, deserialize_with = "de_str")]
    id: String,
    #[serde(default, deserialize_with = "de_str")]
    title: String,
    #[serde(default, deserialize_with = "de_str")]
    goal: String,
    #[serde(default, deserialize_with = "de_str")]
    status: String,
    #[serde(default, deserialize_with = "de_str")]
    crate_scope: String,
    #[serde(default, deserialize_with = "de_str")]
    updated_at: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Task {
    #[serde(default, deserialize_with = "de_str")]
    id: String,
    #[serde(default, deserialize_with = "de_str")]
    plan_id: String,
    #[serde(default, deserialize_with = "de_str")]
    title: String,
    #[serde(default, deserialize_with = "de_str")]
    status: String,
    #[serde(default, deserialize_with = "de_str")]
    priority: String,
    #[serde(default, deserialize_with = "de_str")]
    owner: String,
    #[serde(default, deserialize_with = "de_str")]
    verification: String,
    #[serde(default, deserialize_with = "de_str")]
    updated_at: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Problem {
    #[serde(default, deserialize_with = "de_str")]
    id: String,
    #[serde(default, deserialize_with = "de_str")]
    plan_id: String,
    #[serde(default, deserialize_with = "de_str")]
    task_id: String,
    #[serde(default, deserialize_with = "de_str")]
    title: String,
    #[serde(default, deserialize_with = "de_str")]
    symptom: String,
    #[serde(default, deserialize_with = "de_str")]
    root_cause: String,
    #[serde(default, deserialize_with = "de_str")]
    resolution: String,
    #[serde(default, deserialize_with = "de_str")]
    severity: String,
    #[serde(default, deserialize_with = "de_str")]
    status: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Note {
    #[serde(default, deserialize_with = "de_str")]
    id: String,
    #[serde(default, deserialize_with = "de_str")]
    plan_id: String,
    #[serde(default, deserialize_with = "de_str")]
    task_id: String,
    #[serde(default, deserialize_with = "de_str")]
    author: String,
    #[serde(default, deserialize_with = "de_str")]
    kind: String,
    #[serde(default, deserialize_with = "de_str")]
    body: String,
    #[serde(default, deserialize_with = "de_str")]
    created_at: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum Tab {
    #[default]
    Overview,
    Plans,
    Tasks,
    Problems,
    Notes,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CmdKind {
    Refresh,
    Mutate,
}

struct PendingCmd {
    handle: ToolHandle,
    kind: CmdKind,
    buf: String,
    empty_ticks: u32,
}

const KV_TARGET_PLAN_KEY: &str = "selected_plan_id";

#[derive(Default)]
pub struct TulPlanPlugin {
    notebook: Notebook,
    tab: Tab,
    plans_active_only: bool,
    tasks_open_only: bool,
    problems_open_only: bool,
    selected_plan_id: Option<String>,
    plan_picker_open: bool,
    task_draft: String,
    note_draft: String,
    last_error: Option<String>,
    pending: Option<PendingCmd>,
}

impl TulPlanPlugin {
    fn resolve_tul_plan_bin() -> &'static str {
        if let Some(root) = host::context::active()
            .ok()
            .map(|c| c.workspace_root)
            .filter(|s| !s.trim().is_empty())
        {
            let _ = root;
        }
        // Try standard workspace debug/release binaries first, then PATH lookup.
        "./target/debug/tul-plan"
    }

    fn spawn_cmd(&mut self, args: Vec<String>, kind: CmdKind) {
        if let Some(prev) = self.pending.take() {
            let _ = prev.handle.kill();
        }
        let candidates = ["tul-plan", "./target/release/tul-plan", "./target/debug/tul-plan"];
        let mut last_err = None;
        for bin in candidates {
            match host::tools::spawn(bin, args.clone(), None) {
                Ok(handle) => {
                    self.pending = Some(PendingCmd {
                        handle,
                        kind,
                        buf: String::new(),
                        empty_ticks: 0,
                    });
                    return;
                }
                Err(err) => {
                    last_err = Some(err);
                }
            }
        }
        let _ = Self::resolve_tul_plan_bin();
        if let Some(err) = last_err {
            self.last_error = Some(format!("Failed to run tul-plan: {err:?}"));
        }
    }

    fn spawn_refresh(&mut self) {
        self.spawn_cmd(
            vec!["status".to_string(), "--json".to_string()],
            CmdKind::Refresh,
        );
    }

    fn target_plan(&self) -> (String, String) {
        if let Some(ref sel) = self.selected_plan_id
            && let Some(p) = self.notebook.plans.iter().find(|p| p.id == *sel)
        {
            return (p.id.clone(), p.title.clone());
        }
        self.notebook
            .plans
            .iter()
            .rev()
            .find(|p| p.status == "active")
            .or_else(|| {
                self.notebook
                    .plans
                    .iter()
                    .rev()
                    .find(|p| p.status != "completed" && p.status != "archived")
            })
            .or_else(|| self.notebook.plans.last())
            .map(|p| (p.id.clone(), p.title.clone()))
            .unwrap_or_else(|| ("P-1".to_string(), String::new()))
    }

    fn set_target_plan(&mut self, pid: String) {
        self.selected_plan_id = Some(pid.clone());
        self.plan_picker_open = false;
        let _ = host::kv::set_json(KV_TARGET_PLAN_KEY, &pid);
    }

    fn render_target_plan_selector(&self) -> UiNode {
        let (target_id, target_title) = self.target_plan();
        let short_title = if target_title.chars().count() > 38 {
            let truncated: String = target_title.chars().take(37).collect();
            format!("{truncated}…")
        } else {
            target_title
        };
        let mut header_left = vec![
            txt("Target Plan", true, false, false),
            UiNode::badge_tone(target_id.clone(), Tone::Accent),
        ];
        if !short_title.is_empty() {
            header_left.push(txt(short_title, false, true, false));
        }
        let mut children = vec![UiNode::Row {
            gap: Some(6.0),
            pad: None,
            justify: Some("between".to_string()),
            children: vec![
                UiNode::row(6.0, header_left),
                UiNode::button(
                    "toggle-plan-picker",
                    if self.plan_picker_open {
                        "Close ▴"
                    } else {
                        "Change ▾"
                    },
                )
                .with_tooltip("Choose which plan receives quick-added tasks and notes"),
            ],
        }];

        if self.plan_picker_open {
            let mut choices: Vec<&Plan> = self
                .notebook
                .plans
                .iter()
                .rev()
                .filter(|p| p.status != "completed" && p.status != "archived")
                .collect();
            if choices.len() < 15 {
                let remaining = 15 - choices.len();
                choices.extend(
                    self.notebook
                        .plans
                        .iter()
                        .rev()
                        .filter(|p| p.status == "completed" || p.status == "archived")
                        .take(remaining),
                );
            }
            if choices.is_empty() {
                children.push(txt("No plans loaded yet.", true, false, false));
            } else {
                for p in choices {
                    let label = format!("{} [{}] {}", p.id, p.status, p.title);
                    children.push(UiNode::selectable_row(
                        format!("select-target-plan:{}", p.id),
                        label,
                        p.id == target_id,
                    ));
                }
            }
        }
        UiNode::card(6.0, 4.0, children)
    }

    fn render_task_card(&self, t: &Task) -> UiNode {
        let mut actions = Vec::new();
        if t.status != "in_progress" && t.status != "done" {
            actions.push(
                UiNode::button(format!("task-start:{}", t.id), "Start")
                    .with_tooltip("Mark task in progress"),
            );
        }
        if t.status != "done" {
            actions.push(
                UiNode::primary_button(format!("task-done:{}", t.id), "Done")
                    .with_tooltip("Mark task done"),
            );
        }
        let mut header = vec![
            UiNode::badge(t.id.clone()),
            UiNode::badge(t.priority.to_uppercase()),
            UiNode::badge(t.status.clone()),
            txt(&t.plan_id, true, false, false),
        ];
        header.extend(actions);
        let mut children = vec![UiNode::row(6.0, header), txt(&t.title, false, true, false)];
        if !t.verification.is_empty() {
            children.push(txt(format!("✓ {}", t.verification), true, false, false));
        }
        UiNode::card(8.0, 4.0, children)
    }

    fn render_plan_card(&self, p: &Plan) -> UiNode {
        let total = self.notebook.tasks.iter().filter(|t| t.plan_id == p.id).count();
        let done = self
            .notebook
            .tasks
            .iter()
            .filter(|t| t.plan_id == p.id && t.status == "done")
            .count();
        let (target_id, _) = self.target_plan();
        let is_target = p.id == target_id;
        let target_btn = if is_target {
            UiNode::primary_button(format!("set-target-plan:{}", p.id), "Target ✓")
                .with_tooltip("Currently receives quick-added tasks and notes")
        } else {
            UiNode::button(format!("set-target-plan:{}", p.id), "Target")
                .with_tooltip("Route quick-added tasks and notes to this plan")
        };
        let mut children = vec![
            UiNode::row(
                6.0,
                vec![
                    UiNode::badge(p.id.clone()),
                    UiNode::badge(p.status.clone()),
                    txt(format!("{done}/{total} tasks"), true, false, false),
                    target_btn,
                ],
            ),
            txt(&p.title, false, true, false),
        ];
        if !p.goal.is_empty() {
            children.push(txt(&p.goal, true, false, false));
        }
        if !p.crate_scope.is_empty() {
            children.push(txt(format!("scope: {}", p.crate_scope), true, false, true));
        }
        UiNode::card(8.0, 4.0, children)
    }

    fn render_problem_card(&self, pr: &Problem) -> UiNode {
        let mut children = vec![
            UiNode::row(
                6.0,
                vec![
                    UiNode::badge(pr.id.clone()),
                    UiNode::badge(pr.severity.clone()),
                    UiNode::badge(pr.status.clone()),
                    txt(format!("{} {}", pr.plan_id, pr.task_id), true, false, false),
                ],
            ),
            txt(&pr.title, false, true, false),
        ];
        if !pr.symptom.is_empty() {
            children.push(txt(format!("Symptom: {}", pr.symptom), true, false, false));
        }
        if !pr.resolution.is_empty() {
            children.push(txt(format!("Fix: {}", pr.resolution), true, false, false));
        }
        UiNode::card(8.0, 4.0, children)
    }

    fn render_note_card(&self, n: &Note) -> UiNode {
        UiNode::card(
            8.0,
            4.0,
            vec![
                UiNode::row(
                    6.0,
                    vec![
                        UiNode::badge(n.id.clone()),
                        UiNode::badge(n.kind.clone()),
                        txt(
                            format!("@{} · {} {}", n.author, n.plan_id, n.task_id),
                            true,
                            false,
                            false,
                        ),
                    ],
                ),
                txt(&n.body, false, false, false),
            ],
        )
    }
}

impl Plugin for TulPlanPlugin {
    fn init(&mut self) {
        self.selected_plan_id = host::kv::get_json(KV_TARGET_PLAN_KEY).ok();
        self.spawn_refresh();
        host::log("info", "tul-plan-rs initialized");
    }

    fn poll_tick(&mut self) -> bool {
        let Some(mut pending) = self.pending.take() else {
            return false;
        };
        loop {
            match pending.handle.poll_read() {
                Ok(PollChunk::Data(bytes)) => {
                    pending.buf.push_str(&String::from_utf8_lossy(&bytes));
                    if pending.kind == CmdKind::Refresh
                        && let Ok(nb) = serde_json::from_str::<Notebook>(&pending.buf)
                    {
                        self.notebook = nb;
                        self.last_error = None;
                        return true;
                    }
                }
                Ok(PollChunk::Pending) => {
                    self.pending = Some(pending);
                    return false;
                }
                Ok(PollChunk::Eof) => {
                    if pending.kind == CmdKind::Refresh && pending.buf.is_empty() && pending.empty_ticks < 40 {
                        pending.empty_ticks += 1;
                        self.pending = Some(pending);
                        return false;
                    }
                    match pending.kind {
                        CmdKind::Refresh => {
                            match serde_json::from_str::<Notebook>(&pending.buf) {
                                Ok(nb) => {
                                    self.notebook = nb;
                                    self.last_error = None;
                                }
                                Err(err) => {
                                    self.last_error = Some(format!("JSON parse error: {err}"));
                                }
                            }
                        }
                        CmdKind::Mutate => {
                            self.spawn_refresh();
                        }
                    }
                    return true;
                }
                Err(err) => {
                    self.last_error = Some(format!("Tool read error: {err:?}"));
                    return true;
                }
            }
        }
    }

    fn on_event(&mut self, event: UiEvent) -> bool {
        match event {
            UiEvent::Click { id } => {
                match id.as_str() {
                    "tab-overview" => self.tab = Tab::Overview,
                    "tab-plans" => self.tab = Tab::Plans,
                    "tab-tasks" => self.tab = Tab::Tasks,
                    "tab-problems" => self.tab = Tab::Problems,
                    "tab-notes" => self.tab = Tab::Notes,
                    "dismiss-error" => self.last_error = None,
                    "refresh-btn" => self.spawn_refresh(),
                    "plans-filter-toggle" => self.plans_active_only = !self.plans_active_only,
                    "tasks-filter-toggle" => self.tasks_open_only = !self.tasks_open_only,
                    "problems-filter-toggle" => {
                        self.problems_open_only = !self.problems_open_only
                    }
                    "toggle-plan-picker" => self.plan_picker_open = !self.plan_picker_open,
                    other => {
                        if let Some(pid) = other.strip_prefix("set-target-plan:") {
                            self.set_target_plan(pid.to_string());
                        } else if let Some(tid) = other.strip_prefix("task-start:") {
                            self.spawn_cmd(
                                vec!["task".into(), "start".into(), tid.into()],
                                CmdKind::Mutate,
                            );
                        } else if let Some(tid) = other.strip_prefix("task-done:") {
                            self.spawn_cmd(
                                vec!["task".into(), "done".into(), tid.into()],
                                CmdKind::Mutate,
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
                    "quick-add-task" => self.task_draft = value,
                    "quick-add-note" => self.note_draft = value,
                    _ => return false,
                }
                true
            }
            UiEvent::InputSubmit { id, value } => {
                let trimmed = value.trim().to_string();
                if trimmed.is_empty() {
                    return false;
                }
                let (plan_id, _) = self.target_plan();
                match id.as_str() {
                    "quick-add-task" => {
                        self.task_draft.clear();
                        self.spawn_cmd(
                            vec![
                                "task".into(),
                                "add".into(),
                                "--plan".into(),
                                plan_id,
                                "--title".into(),
                                trimmed,
                                "--priority".into(),
                                "P1".into(),
                            ],
                            CmdKind::Mutate,
                        );
                        true
                    }
                    "quick-add-note" => {
                        self.note_draft.clear();
                        self.spawn_cmd(
                            vec![
                                "note".into(),
                                "add".into(),
                                "--plan".into(),
                                plan_id,
                                "--kind".into(),
                                "progress".into(),
                                "--author".into(),
                                "human".into(),
                                "--body".into(),
                                trimmed,
                            ],
                            CmdKind::Mutate,
                        );
                        true
                    }
                    _ => false,
                }
            }
            UiEvent::SelectRow { id } => {
                if let Some(pid) = id.strip_prefix("select-target-plan:") {
                    self.set_target_plan(pid.to_string());
                    return true;
                }
                false
            }
        }
    }

    fn render(&self, _panel_id: &str) -> UiNode {
        let active_tab_id = match self.tab {
            Tab::Overview => "tab-overview",
            Tab::Plans => "tab-plans",
            Tab::Tasks => "tab-tasks",
            Tab::Problems => "tab-problems",
            Tab::Notes => "tab-notes",
        };
        let toolbar = UiNode::toolbar(vec![
            segmented(
                "tul-plan-tabs",
                &[
                    ("tab-overview", "Overview"),
                    ("tab-plans", "Plans"),
                    ("tab-tasks", "Tasks"),
                    ("tab-problems", "Problems"),
                    ("tab-notes", "Notes"),
                ],
                active_tab_id,
            ),
            UiNode::button("refresh-btn", "Refresh").with_tooltip("Reload tul-plan notebook"),
        ]);

        let mut body = Vec::new();
        if let Some(ref err) = self.last_error {
            body.push(UiNode::Card {
                tone: Some("error".to_string()),
                pad: Some(8.0),
                gap: Some(4.0),
                children: vec![
                    UiNode::Row {
                        gap: Some(6.0),
                        pad: None,
                        justify: Some("between".to_string()),
                        children: vec![
                            txt("Error", false, true, false),
                            UiNode::button("dismiss-error", "Dismiss")
                                .with_tooltip("Dismiss error banner"),
                        ],
                    },
                    txt(err, true, false, false),
                ],
            });
        }

        match self.tab {
            Tab::Overview => {
                let active_plans: Vec<_> = self
                    .notebook
                    .plans
                    .iter()
                    .rev()
                    .filter(|p| p.status != "completed")
                    .take(5)
                    .map(|p| self.render_plan_card(p))
                    .collect();
                let open_tasks: Vec<_> = self
                    .notebook
                    .tasks
                    .iter()
                    .rev()
                    .filter(|t| t.status != "done")
                    .take(10)
                    .map(|t| self.render_task_card(t))
                    .collect();
                let open_problems: Vec<_> = self
                    .notebook
                    .problems
                    .iter()
                    .rev()
                    .filter(|p| p.status != "resolved")
                    .take(5)
                    .map(|p| self.render_problem_card(p))
                    .collect();
                let recent_notes: Vec<_> = self
                    .notebook
                    .notes
                    .iter()
                    .rev()
                    .take(5)
                    .map(|n| self.render_note_card(n))
                    .collect();

                if active_plans.is_empty()
                    && open_tasks.is_empty()
                    && open_problems.is_empty()
                    && recent_notes.is_empty()
                {
                    body.push(UiNode::empty_state_with_icon(
                        "plan",
                        "No Active Plan Items",
                        "All plans, tasks, and problems are empty or completed.",
                        Some("refresh-btn"),
                        Some("Refresh"),
                    ));
                } else {
                    if !active_plans.is_empty() {
                        body.push(UiNode::section("Active Plans", active_plans));
                    }
                    if open_tasks.is_empty() {
                        body.push(UiNode::section(
                            "Open Tasks",
                            vec![txt("All tasks are done.", true, false, false)],
                        ));
                    } else {
                        body.push(UiNode::section("Open Tasks", open_tasks));
                    }
                    if !open_problems.is_empty() {
                        body.push(UiNode::section("Open Problems", open_problems));
                    }
                    if !recent_notes.is_empty() {
                        body.push(UiNode::section("Recent Notes", recent_notes));
                    }
                }
            }
            Tab::Plans => {
                body.push(
                    UiNode::button(
                        "plans-filter-toggle",
                        if self.plans_active_only {
                            "Showing: Active Only"
                        } else {
                            "Showing: All Plans"
                        },
                    )
                    .with_tooltip("Toggle active/all plans filter"),
                );
                let cards: Vec<_> = self
                    .notebook
                    .plans
                    .iter()
                    .rev()
                    .filter(|p| !self.plans_active_only || p.status != "completed")
                    .take(30)
                    .map(|p| self.render_plan_card(p))
                    .collect();
                if cards.is_empty() {
                    body.push(UiNode::empty_state_with_icon(
                        "plan",
                        "No Plans",
                        "No plans match the current filter.",
                        None,
                        None,
                    ));
                } else {
                    body.extend(cards);
                }
            }
            Tab::Tasks => {
                let (target_id, _) = self.target_plan();
                body.push(self.render_target_plan_selector());
                body.push(
                    UiNode::button(
                        "tasks-filter-toggle",
                        if self.tasks_open_only {
                            "Showing: Open Only"
                        } else {
                            "Showing: All Tasks"
                        },
                    )
                    .with_tooltip("Toggle open/all tasks filter"),
                );
                body.push(UiNode::TextArea {
                    id: "quick-add-task".to_string(),
                    value: self.task_draft.clone(),
                    placeholder: format!("Quick-add P1 task to {target_id} (Enter)..."),
                    submit_label: None,
                    style: Some("inline".to_string()),
                    clear_on_submit: Some(true),
                    min_rows: Some(1),
                    max_rows: Some(5),
                    submit_on_enter: Some(true),
                });
                let cards: Vec<_> = self
                    .notebook
                    .tasks
                    .iter()
                    .rev()
                    .filter(|t| !self.tasks_open_only || t.status != "done")
                    .take(30)
                    .map(|t| self.render_task_card(t))
                    .collect();
                if cards.is_empty() {
                    body.push(UiNode::empty_state_with_icon(
                        "plan",
                        "No Tasks",
                        "No tasks match the current filter.",
                        None,
                        None,
                    ));
                } else {
                    body.extend(cards);
                }
            }
            Tab::Problems => {
                body.push(
                    UiNode::button(
                        "problems-filter-toggle",
                        if self.problems_open_only {
                            "Showing: Open Only"
                        } else {
                            "Showing: All Problems"
                        },
                    )
                    .with_tooltip("Toggle open/all problems filter"),
                );
                let cards: Vec<_> = self
                    .notebook
                    .problems
                    .iter()
                    .rev()
                    .filter(|p| !self.problems_open_only || p.status != "resolved")
                    .take(25)
                    .map(|p| self.render_problem_card(p))
                    .collect();
                if cards.is_empty() {
                    body.push(UiNode::empty_state_with_icon(
                        "plan",
                        "No Open Problems",
                        "No problems match the current filter.",
                        None,
                        None,
                    ));
                } else {
                    body.extend(cards);
                }
            }
            Tab::Notes => {
                let (target_id, _) = self.target_plan();
                body.push(self.render_target_plan_selector());
                body.push(UiNode::TextArea {
                    id: "quick-add-note".to_string(),
                    value: self.note_draft.clone(),
                    placeholder: format!("Add human note to {target_id} (Enter)..."),
                    submit_label: None,
                    style: Some("inline".to_string()),
                    clear_on_submit: Some(true),
                    min_rows: Some(1),
                    max_rows: Some(6),
                    submit_on_enter: Some(true),
                });
                let cards: Vec<_> = self
                    .notebook
                    .notes
                    .iter()
                    .rev()
                    .take(25)
                    .map(|n| self.render_note_card(n))
                    .collect();
                if cards.is_empty() {
                    body.push(UiNode::empty_state_with_icon(
                        "plan",
                        "No Notes Yet",
                        "Add a progress note above or via `tul-plan note add`.",
                        None,
                        None,
                    ));
                } else {
                    body.extend(cards);
                }
            }
        }

        let active_plans = self
            .notebook
            .plans
            .iter()
            .filter(|p| p.status != "completed")
            .count();
        let open_tasks = self
            .notebook
            .tasks
            .iter()
            .filter(|t| t.status != "done")
            .count();
        let open_problems = self
            .notebook
            .problems
            .iter()
            .filter(|p| p.status != "resolved")
            .count();

        let status = UiNode::status_bar(
            format!(
                "Plans: {active_plans}/{} · Tasks: {open_tasks}/{} · Problems: {open_problems}/{}",
                self.notebook.plans.len(),
                self.notebook.tasks.len(),
                self.notebook.problems.len()
            ),
            if self.pending.is_some() {
                "Loading..."
            } else if self.last_error.is_some() {
                "Error"
            } else {
                "Ready"
            },
        );

        UiNode::column(
            0.0,
            0.0,
            vec![
                toolbar,
                UiNode::scroll_column("tul-plan-scroll", 6.0, body),
                status,
            ],
        )
    }
}

export_plugin!(TulPlanPlugin);

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_plugin() -> TulPlanPlugin {
        TulPlanPlugin {
            notebook: Notebook {
                project: "tul-native".into(),
                plans: vec![
                    Plan {
                        id: "P-26".into(),
                        title: "IDE Grand Plan".into(),
                        status: "active".into(),
                        ..Default::default()
                    },
                    Plan {
                        id: "P-35".into(),
                        title: "Theme API Parity".into(),
                        status: "completed".into(),
                        ..Default::default()
                    },
                    Plan {
                        id: "P-37".into(),
                        title: "User Feedback Bucket".into(),
                        status: "active".into(),
                        ..Default::default()
                    },
                    Plan {
                        id: "P-38".into(),
                        title: "Steering Feedback Plugin".into(),
                        status: "draft".into(),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            },
            ..Default::default()
        }
    }

    #[test]
    fn target_plan_defaults_to_latest_active_and_respects_selection() {
        let mut p = sample_plugin();
        assert_eq!(p.target_plan().0, "P-37");

        assert!(p.on_event(UiEvent::Click {
            id: "set-target-plan:P-26".into(),
        }));
        assert_eq!(p.target_plan().0, "P-26");

        assert!(p.on_event(UiEvent::Click {
            id: "toggle-plan-picker".into(),
        }));
        assert!(p.plan_picker_open);

        assert!(p.on_event(UiEvent::SelectRow {
            id: "select-target-plan:P-38".into(),
        }));
        assert_eq!(p.target_plan().0, "P-38");
        assert!(!p.plan_picker_open);
    }

    #[test]
    fn tasks_tab_renders_target_plan_selector_and_placeholder() {
        let mut p = sample_plugin();
        p.tab = Tab::Tasks;
        let json = serde_json::to_string(&p.render("tul-plan")).unwrap();
        assert!(json.contains("toggle-plan-picker"));
        assert!(json.contains("\"type\":\"text_area\""));
        assert!(json.contains("Quick-add P1 task to P-37 (Enter)..."));
        assert!(json.contains("User Feedback Bucket"));
    }
}
