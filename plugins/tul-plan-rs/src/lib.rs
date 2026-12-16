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

#[derive(Default)]
pub struct TulPlanPlugin {
    notebook: Notebook,
    tab: Tab,
    plans_active_only: bool,
    tasks_open_only: bool,
    problems_open_only: bool,
    task_draft: String,
    note_draft: String,
    last_error: Option<String>,
    pending: Option<PendingCmd>,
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

impl TulPlanPlugin {
    fn spawn_cmd(&mut self, args: Vec<String>, kind: CmdKind) {
        if let Some(prev) = self.pending.take() {
            let _ = prev.handle.kill();
        }
        match host::tools::spawn("./target/debug/tul-plan", args, None) {
            Ok(handle) => {
                self.pending = Some(PendingCmd {
                    handle,
                    kind,
                    buf: String::new(),
                    empty_ticks: 0,
                });
            }
            Err(err) => {
                self.last_error = Some(format!("Failed to run tul-plan: {err:?}"));
            }
        }
    }

    fn spawn_refresh(&mut self) {
        self.spawn_cmd(
            vec!["status".to_string(), "--json".to_string()],
            CmdKind::Refresh,
        );
    }

    fn latest_plan_id(&self) -> String {
        self.notebook
            .plans
            .iter()
            .rev()
            .find(|p| p.status != "completed")
            .or_else(|| self.notebook.plans.last())
            .map(|p| p.id.clone())
            .unwrap_or_else(|| "P-1".to_string())
    }

    fn render_task_card(&self, t: &Task) -> UiNode {
        let mut actions = Vec::new();
        if t.status != "in_progress" && t.status != "done" {
            actions.push(UiNode::button(format!("task-start:{}", t.id), "Start"));
        }
        if t.status != "done" {
            actions.push(UiNode::primary_button(format!("task-done:{}", t.id), "Done"));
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
        let mut children = vec![
            UiNode::row(
                6.0,
                vec![
                    UiNode::badge(p.id.clone()),
                    UiNode::badge(p.status.clone()),
                    txt(format!("{done}/{total} tasks"), true, false, false),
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
                    "refresh-btn" => self.spawn_refresh(),
                    "plans-filter-toggle" => self.plans_active_only = !self.plans_active_only,
                    "tasks-filter-toggle" => self.tasks_open_only = !self.tasks_open_only,
                    "problems-filter-toggle" => {
                        self.problems_open_only = !self.problems_open_only
                    }
                    other => {
                        if let Some(tid) = other.strip_prefix("task-start:") {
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
                let plan_id = self.latest_plan_id();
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
            UiEvent::SelectRow { .. } => false,
        }
    }

    fn render(&self, _panel_id: &str) -> UiNode {
        let toolbar = UiNode::toolbar(vec![
            UiNode::row(
                4.0,
                vec![
                    tab_btn("tab-overview", "Overview", self.tab == Tab::Overview),
                    tab_btn("tab-plans", "Plans", self.tab == Tab::Plans),
                    tab_btn("tab-tasks", "Tasks", self.tab == Tab::Tasks),
                    tab_btn("tab-problems", "Problems", self.tab == Tab::Problems),
                    tab_btn("tab-notes", "Notes", self.tab == Tab::Notes),
                ],
            ),
            UiNode::button("refresh-btn", "Refresh"),
        ]);

        let mut body = Vec::new();
        if let Some(ref err) = self.last_error {
            body.push(UiNode::card(
                8.0,
                4.0,
                vec![txt("Error", false, true, false), txt(err, true, false, false)],
            ));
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
            Tab::Plans => {
                body.push(UiNode::button(
                    "plans-filter-toggle",
                    if self.plans_active_only {
                        "Showing: Active Only"
                    } else {
                        "Showing: All Plans"
                    },
                ));
                let cards: Vec<_> = self
                    .notebook
                    .plans
                    .iter()
                    .rev()
                    .filter(|p| !self.plans_active_only || p.status != "completed")
                    .take(30)
                    .map(|p| self.render_plan_card(p))
                    .collect();
                body.extend(cards);
            }
            Tab::Tasks => {
                body.push(UiNode::row(
                    6.0,
                    vec![
                        UiNode::button(
                            "tasks-filter-toggle",
                            if self.tasks_open_only {
                                "Showing: Open Only"
                            } else {
                                "Showing: All Tasks"
                            },
                        ),
                        UiNode::text_input(
                            "quick-add-task",
                            self.task_draft.clone(),
                            "Quick-add P1 task (Enter)...",
                            None,
                        ),
                    ],
                ));
                let cards: Vec<_> = self
                    .notebook
                    .tasks
                    .iter()
                    .rev()
                    .filter(|t| !self.tasks_open_only || t.status != "done")
                    .take(30)
                    .map(|t| self.render_task_card(t))
                    .collect();
                body.extend(cards);
            }
            Tab::Problems => {
                body.push(UiNode::button(
                    "problems-filter-toggle",
                    if self.problems_open_only {
                        "Showing: Open Only"
                    } else {
                        "Showing: All Problems"
                    },
                ));
                let cards: Vec<_> = self
                    .notebook
                    .problems
                    .iter()
                    .rev()
                    .filter(|p| !self.problems_open_only || p.status != "resolved")
                    .take(25)
                    .map(|p| self.render_problem_card(p))
                    .collect();
                body.extend(cards);
            }
            Tab::Notes => {
                body.push(UiNode::text_input(
                    "quick-add-note",
                    self.note_draft.clone(),
                    "Add progress note (Enter)...",
                    None,
                ));
                let cards: Vec<_> = self
                    .notebook
                    .notes
                    .iter()
                    .rev()
                    .take(25)
                    .map(|n| self.render_note_card(n))
                    .collect();
                body.extend(cards);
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
            6.0,
            6.0,
            vec![
                toolbar,
                UiNode::scroll_column("tul-plan-scroll", 6.0, body),
                status,
            ],
        )
    }
}

export_plugin!(TulPlanPlugin);
