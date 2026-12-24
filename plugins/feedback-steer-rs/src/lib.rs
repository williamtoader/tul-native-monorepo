use serde::{Deserialize, Deserializer, Serialize};
use tul_plugin_sdk::host::tools::{PollChunk, ToolHandle};
use tul_plugin_sdk::prelude::*;

const KV_SELECTED_PLAN: &str = "selected_plan_id";
const KV_RECENT_CAPTURES: &str = "recent_captures";
const KV_TOGGLES: &str = "attachment_toggles";
const DEFAULT_FEEDBACK_PLAN: &str = "P-37";
const MAX_RECENT_CAPTURES: usize = 10;

fn de_str<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Option::<String>::deserialize(d).map(|o| o.unwrap_or_default())
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct NotebookStatus {
    plans: Vec<PlanInfo>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
struct PlanInfo {
    #[serde(default, deserialize_with = "de_str")]
    id: String,
    #[serde(default, deserialize_with = "de_str")]
    title: String,
    #[serde(default, deserialize_with = "de_str")]
    status: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum FeedbackKind {
    #[default]
    Task,
    Bug,
    SteeringNote,
}

impl FeedbackKind {
    fn label(self) -> &'static str {
        match self {
            Self::Task => "Task",
            Self::Bug => "Bug",
            Self::SteeringNote => "Note",
        }
    }

    fn seg_id(self) -> &'static str {
        match self {
            Self::Task => "kind-task",
            Self::Bug => "kind-bug",
            Self::SteeringNote => "kind-note",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Priority {
    P0,
    #[default]
    P1,
    P2,
    P3,
}

impl Priority {
    fn as_str(self) -> &'static str {
        match self {
            Self::P0 => "P0",
            Self::P1 => "P1",
            Self::P2 => "P2",
            Self::P3 => "P3",
        }
    }

    fn seg_id(self) -> &'static str {
        match self {
            Self::P0 => "prio-p0",
            Self::P1 => "prio-p1",
            Self::P2 => "prio-p2",
            Self::P3 => "prio-p3",
        }
    }

    fn bug_severity(self) -> &'static str {
        match self {
            Self::P0 => "critical",
            Self::P1 => "high",
            Self::P2 => "medium",
            Self::P3 => "low",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum NoteKind {
    #[default]
    Decision,
    Question,
    Handoff,
}

impl NoteKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Decision => "decision",
            Self::Question => "question",
            Self::Handoff => "handoff",
        }
    }

    fn seg_id(self) -> &'static str {
        match self {
            Self::Decision => "note-decision",
            Self::Question => "note-question",
            Self::Handoff => "note-handoff",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct AttachmentToggles {
    attach_context: bool,
    attach_layout_snapshot: bool,
    attach_screenshot: bool,
    attach_selection: bool,
}

impl Default for AttachmentToggles {
    fn default() -> Self {
        Self {
            attach_context: true,
            attach_layout_snapshot: true,
            attach_screenshot: true,
            attach_selection: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct CaptureRecord {
    id: String,
    plan_id: String,
    kind: FeedbackKind,
    priority: Priority,
    title: String,
    layout_snapshot: Option<String>,
    screenshot: Option<String>,
    prompt: String,
}

#[derive(Clone, Debug)]
struct PendingMeta {
    plan_id: String,
    kind: FeedbackKind,
    priority: Priority,
    title: String,
    details: String,
    context_block: String,
    layout_snapshot: Option<String>,
    screenshot: Option<String>,
    rel_file_loc: Option<String>,
    active_panel: Option<String>,
    active_theme: Option<String>,
}

enum CmdKind {
    RefreshPlans,
    CreateItem {
        handoff_after: bool,
        meta: PendingMeta,
    },
    AppendHandoffNote {
        meta: PendingMeta,
        created_ref_id: Option<String>,
    },
}

struct PendingToolCmd {
    handle: ToolHandle,
    kind: CmdKind,
    buf: String,
    empty_ticks: u32,
}

#[derive(Default)]
pub struct FeedbackSteerPlugin {
    plans: Vec<PlanInfo>,
    selected_plan_id: Option<String>,
    plan_picker_open: bool,
    kind: FeedbackKind,
    priority: Priority,
    note_kind: NoteKind,
    title_draft: String,
    details_draft: String,
    captured_ctx: ActiveContext,
    toggles: AttachmentToggles,
    recent_captures: Vec<CaptureRecord>,
    last_error: Option<String>,
    last_status: Option<String>,
    last_created_prompt: Option<String>,
    last_snapshot_path: Option<String>,
    pending: Option<PendingToolCmd>,
}

fn rel_path_for(workspace_root: &str, path: &str) -> String {
    let root = workspace_root.trim_end_matches('/');
    if !root.is_empty()
        && let Some(stripped) = path.strip_prefix(root)
    {
        let clean = stripped.trim_start_matches('/');
        if !clean.is_empty() {
            return clean.to_string();
        }
    }
    path.to_string()
}

fn format_file_loc(ctx: &ActiveContext) -> Option<String> {
    let raw = ctx.active_file.as_deref()?;
    if raw.trim().is_empty() {
        return None;
    }
    let rel = rel_path_for(&ctx.workspace_root, raw);
    match (ctx.cursor_line, ctx.cursor_col) {
        (Some(ln), Some(col)) => Some(format!("{rel}:{ln}:{col}")),
        (Some(ln), None) => Some(format!("{rel}:{ln}")),
        _ => Some(rel),
    }
}

fn truncate_preview(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    let head: String = s.chars().take(max_chars.saturating_sub(1)).collect();
    format!("{head}…")
}

fn resolve_target_plan<'a>(
    plans: &'a [PlanInfo],
    selected_plan_id: Option<&str>,
) -> (String, String) {
    if let Some(sel) = selected_plan_id
        && let Some(p) = plans.iter().find(|p| p.id == sel)
    {
        return (p.id.clone(), p.title.clone());
    }
    if let Some(p) = plans.iter().find(|p| p.id == DEFAULT_FEEDBACK_PLAN) {
        return (p.id.clone(), p.title.clone());
    }
    plans
        .iter()
        .rev()
        .find(|p| p.status == "active")
        .or_else(|| {
            plans
                .iter()
                .rev()
                .find(|p| p.status != "completed" && p.status != "archived")
        })
        .or_else(|| plans.last())
        .map(|p| (p.id.clone(), p.title.clone()))
        .unwrap_or_else(|| (DEFAULT_FEEDBACK_PLAN.to_string(), String::new()))
}

fn format_context_block(ctx: &ActiveContext, toggles: &AttachmentToggles) -> String {
    let mut lines = Vec::new();
    if toggles.attach_context {
        if !ctx.workspace_root.trim().is_empty() {
            lines.push(format!("- Workspace: `{}`", ctx.workspace_root));
        }
        if let Some(loc) = format_file_loc(ctx) {
            lines.push(format!("- File: `{loc}`"));
        }
        if let Some(ref panel) = ctx.active_panel
            && !panel.trim().is_empty()
        {
            lines.push(format!("- Panel: {panel}"));
        }
        if let Some(ref theme) = ctx.active_theme
            && !theme.trim().is_empty()
        {
            lines.push(format!("- Theme: {theme}"));
        }
    }
    if toggles.attach_layout_snapshot
        && let Some(ref snap) = ctx.latest_layout_snapshot
        && !snap.trim().is_empty()
    {
        lines.push(format!("- Layout Snapshot: `{snap}`"));
    }
    if toggles.attach_screenshot
        && let Some(ref shot) = ctx.latest_screenshot
        && !shot.trim().is_empty()
    {
        lines.push(format!("- Screenshot: `{shot}`"));
    }
    if toggles.attach_selection
        && let Some(ref snippet) = ctx.selection_snippet
        && !snippet.trim().is_empty()
    {
        let preview = truncate_preview(snippet.trim(), 1200);
        lines.push(format!("- Selection:\n```\n{preview}\n```"));
    }
    lines.join("\n")
}

fn compose_body(details: &str, context_block: &str) -> String {
    let d = details.trim();
    if d.is_empty() && context_block.is_empty() {
        String::new()
    } else if d.is_empty() {
        format!("Captured Context:\n{context_block}")
    } else if context_block.is_empty() {
        d.to_string()
    } else {
        format!("{d}\n\nCaptured Context:\n{context_block}")
    }
}

fn build_create_args(
    meta: &PendingMeta,
    note_kind: NoteKind,
    ctx: &ActiveContext,
    attach_context: bool,
) -> Vec<String> {
    let body = compose_body(&meta.details, &meta.context_block);
    match meta.kind {
        FeedbackKind::Task => {
            let mut args = vec![
                "task".into(),
                "add".into(),
                "--plan".into(),
                meta.plan_id.clone(),
                "--title".into(),
                meta.title.clone(),
                "--priority".into(),
                meta.priority.as_str().to_lowercase(),
                "--id-only".into(),
            ];
            if !body.is_empty() {
                args.push("--desc".into());
                args.push(body);
            }
            if attach_context
                && let Some(ref file) = ctx.active_file
                && !file.trim().is_empty()
            {
                args.push("--file".into());
                args.push(rel_path_for(&ctx.workspace_root, file));
            }
            args
        }
        FeedbackKind::Bug => {
            let mut args = vec![
                "problem".into(),
                "add".into(),
                "--plan".into(),
                meta.plan_id.clone(),
                "--title".into(),
                meta.title.clone(),
                "--severity".into(),
                meta.priority.bug_severity().to_string(),
                "--id-only".into(),
            ];
            if !body.is_empty() {
                args.push("--symptom".into());
                args.push(body);
            }
            args
        }
        FeedbackKind::SteeringNote => {
            let note_body = if body.is_empty() {
                meta.title.clone()
            } else {
                format!("{}\n\n{body}", meta.title)
            };
            vec![
                "note".into(),
                "add".into(),
                "--plan".into(),
                meta.plan_id.clone(),
                "--kind".into(),
                note_kind.as_str().to_string(),
                "--author".into(),
                "human".into(),
                "--body".into(),
                note_body,
                "--id-only".into(),
            ]
        }
    }
}

fn format_agent_prompt(meta: &PendingMeta, created_id: &str) -> String {
    let mut parts = vec![format!(
        "[Steering {} | {} | {} {}] {}",
        meta.plan_id,
        created_id,
        meta.priority.as_str(),
        meta.kind.label(),
        meta.title
    )];
    let mut ctx_items = Vec::new();
    if let Some(ref loc) = meta.rel_file_loc {
        ctx_items.push(format!("file={loc}"));
    }
    if let Some(ref panel) = meta.active_panel {
        ctx_items.push(format!("panel={panel}"));
    }
    if let Some(ref theme) = meta.active_theme {
        ctx_items.push(format!("theme={theme}"));
    }
    if let Some(ref snap) = meta.layout_snapshot {
        ctx_items.push(format!("layout={snap}"));
    }
    if let Some(ref shot) = meta.screenshot {
        ctx_items.push(format!("screenshot={shot}"));
    }
    if !ctx_items.is_empty() {
        parts.push(format!("Context: {}", ctx_items.join(", ")));
    }
    if !meta.details.trim().is_empty() {
        parts.push(meta.details.trim().to_string());
    }
    parts.join("\n")
}

fn build_handoff_note_args(
    meta: &PendingMeta,
    created_ref_id: Option<&str>,
    prompt: &str,
) -> Vec<String> {
    let mut args = vec![
        "note".into(),
        "add".into(),
        "--plan".into(),
        meta.plan_id.clone(),
        "--kind".into(),
        "handoff".into(),
        "--author".into(),
        "human".into(),
        "--body".into(),
        prompt.to_string(),
        "--id-only".into(),
    ];
    if let Some(id) = created_ref_id
        && id.starts_with("T-")
    {
        args.push("--task".into());
        args.push(id.to_string());
    }
    args
}

fn extract_created_id(raw: &str) -> String {
    raw.lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("saved")
        .to_string()
}

impl FeedbackSteerPlugin {
    fn sync_live_snapshot_paths(&mut self) {
        if let Ok(live) = host::context::active() {
            if self.captured_ctx.workspace_root.is_empty() {
                self.captured_ctx = live;
                return;
            }
            if live.latest_layout_snapshot.is_some() {
                self.captured_ctx.latest_layout_snapshot = live.latest_layout_snapshot;
            }
            if live.latest_screenshot.is_some() {
                self.captured_ctx.latest_screenshot = live.latest_screenshot;
            }
        }
    }

    fn capture_fresh_context(&mut self) {
        if let Ok(live) = host::context::active() {
            self.captured_ctx = live;
        }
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
                    self.pending = Some(PendingToolCmd {
                        handle,
                        kind,
                        buf: String::new(),
                        empty_ticks: 0,
                    });
                    return;
                }
                Err(err) => last_err = Some(err),
            }
        }
        if let Some(err) = last_err {
            self.last_error = Some(format!("Failed to run tul-plan: {err}"));
        }
    }

    fn spawn_refresh_plans(&mut self) {
        self.spawn_cmd(
            vec!["status".into(), "--json".into()],
            CmdKind::RefreshPlans,
        );
    }

    fn target_plan(&self) -> (String, String) {
        resolve_target_plan(&self.plans, self.selected_plan_id.as_deref())
    }

    fn set_target_plan(&mut self, pid: String) {
        self.selected_plan_id = Some(pid.clone());
        self.plan_picker_open = false;
        let _ = host::kv::set_json(KV_SELECTED_PLAN, &pid);
    }

    fn save_toggles(&self) {
        let _ = host::kv::set_json(KV_TOGGLES, &self.toggles);
    }

    fn record_capture(&mut self, meta: &PendingMeta, created_id: String, prompt: String) {
        self.last_created_prompt = Some(prompt.clone());
        self.last_snapshot_path = meta.layout_snapshot.clone();
        self.recent_captures.insert(
            0,
            CaptureRecord {
                id: created_id,
                plan_id: meta.plan_id.clone(),
                kind: meta.kind,
                priority: meta.priority,
                title: meta.title.clone(),
                layout_snapshot: meta.layout_snapshot.clone(),
                screenshot: meta.screenshot.clone(),
                prompt,
            },
        );
        self.recent_captures.truncate(MAX_RECENT_CAPTURES);
        let _ = host::kv::set_json(KV_RECENT_CAPTURES, &self.recent_captures);
    }

    fn build_pending_meta(&mut self) -> Option<PendingMeta> {
        let title = self.title_draft.trim().to_string();
        if title.is_empty() {
            self.last_error = Some("Enter a short feedback title first.".into());
            return None;
        }
        self.sync_live_snapshot_paths();
        let (plan_id, _) = self.target_plan();
        let context_block = format_context_block(&self.captured_ctx, &self.toggles);
        let layout_snapshot = if self.toggles.attach_layout_snapshot {
            self.captured_ctx.latest_layout_snapshot.clone()
        } else {
            None
        };
        let screenshot = if self.toggles.attach_screenshot {
            self.captured_ctx.latest_screenshot.clone()
        } else {
            None
        };
        Some(PendingMeta {
            plan_id,
            kind: self.kind,
            priority: self.priority,
            title,
            details: self.details_draft.trim().to_string(),
            context_block,
            layout_snapshot,
            screenshot,
            rel_file_loc: self
                .toggles
                .attach_context
                .then(|| format_file_loc(&self.captured_ctx))
                .flatten(),
            active_panel: self
                .toggles
                .attach_context
                .then(|| self.captured_ctx.active_panel.clone())
                .flatten(),
            active_theme: self
                .toggles
                .attach_context
                .then(|| self.captured_ctx.active_theme.clone())
                .flatten(),
        })
    }

    fn submit_feedback(&mut self, handoff_after: bool) {
        let Some(meta) = self.build_pending_meta() else {
            return;
        };
        self.last_error = None;
        self.last_status = Some(if handoff_after {
            format!("Saving & handing off to {}…", meta.plan_id)
        } else {
            format!("Saving {} to {}…", meta.kind.label(), meta.plan_id)
        });
        let args = build_create_args(&meta, self.note_kind, &self.captured_ctx, self.toggles.attach_context);
        self.title_draft.clear();
        self.details_draft.clear();
        self.spawn_cmd(args, CmdKind::CreateItem { handoff_after, meta });
    }

    fn perform_handoff(&mut self, prompt: &str) {
        let _ = host::clipboard::write(prompt);
        let _ = host::agent::handoff(prompt, true);
    }

    fn render_plan_selector(&self) -> UiNode {
        let (target_id, target_title) = self.target_plan();
        let short_title = truncate_preview(&target_title, 34);
        let mut left = vec![
            txt("Target", true, false, false),
            UiNode::badge_tone(target_id.clone(), Tone::Accent),
        ];
        if !short_title.is_empty() {
            left.push(txt(short_title, false, true, false));
        }
        let mut children = vec![UiNode::Row {
            gap: Some(6.0),
            pad: None,
            justify: Some("between".into()),
            children: vec![
                UiNode::row(6.0, left),
                UiNode::button(
                    "toggle-plan-picker",
                    if self.plan_picker_open {
                        "Close ▴"
                    } else {
                        "Change ▾"
                    },
                )
                .with_tooltip("Select target tul-plan plan"),
            ],
        }];

        if self.plan_picker_open {
            let mut choices: Vec<&PlanInfo> = self
                .plans
                .iter()
                .rev()
                .filter(|p| p.status != "completed" && p.status != "archived")
                .collect();
            if choices.len() < 12 {
                let remaining = 12 - choices.len();
                choices.extend(
                    self.plans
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
                    let label = format!("{} [{}] {}", p.id, p.status, truncate_preview(&p.title, 42));
                    children.push(UiNode::selectable_row(
                        format!("select-target-plan:{}", p.id),
                        label,
                        p.id == target_id,
                    ));
                }
            }
        }

        UiNode::card(8.0, 4.0, children)
    }

    fn render_context_card(&self) -> UiNode {
        let mut children = vec![UiNode::Row {
            gap: Some(6.0),
            pad: None,
            justify: Some("between".into()),
            children: vec![
                txt("Auto-Attached Context", false, true, false),
                UiNode::row(
                    4.0,
                    vec![
                        UiNode::switch("toggle-attach-ctx", "Context", self.toggles.attach_context),
                        UiNode::switch("toggle-attach-layout", "Layout", self.toggles.attach_layout_snapshot),
                        UiNode::switch("toggle-attach-shot", "Shot", self.toggles.attach_screenshot),
                        UiNode::switch("toggle-attach-sel", "Sel", self.toggles.attach_selection),
                    ],
                ),
            ],
        }];

        if self.toggles.attach_context {
            if let Some(loc) = format_file_loc(&self.captured_ctx) {
                children.push(txt(format!("File: {loc}"), true, false, true));
            } else {
                children.push(txt("File: (none active)", true, false, false));
            }
            let panel = self
                .captured_ctx
                .active_panel
                .as_deref()
                .unwrap_or("(unknown)");
            let theme = self
                .captured_ctx
                .active_theme
                .as_deref()
                .unwrap_or("(default)");
            children.push(txt(format!("Panel: {panel} · Theme: {theme}"), true, false, false));
        }

        if self.toggles.attach_layout_snapshot {
            if let Some(ref snap) = self.captured_ctx.latest_layout_snapshot {
                children.push(UiNode::Row {
                    gap: Some(6.0),
                    pad: None,
                    justify: Some("between".into()),
                    children: vec![
                        txt(format!("Layout: {snap}"), true, false, true),
                        UiNode::button("open-layout-snapshot", "Open")
                            .with_tooltip("Open saved layout snapshot JSON"),
                    ],
                });
            } else {
                children.push(txt("Layout: not captured yet", true, false, false));
            }
        }

        if self.toggles.attach_screenshot {
            if let Some(ref shot) = self.captured_ctx.latest_screenshot {
                children.push(txt(format!("Screenshot: {shot}"), true, false, true));
            } else {
                children.push(txt("Screenshot: optional (click Screenshot)", true, false, false));
            }
        }

        if self.toggles.attach_selection
            && let Some(ref sel) = self.captured_ctx.selection_snippet
            && !sel.trim().is_empty()
        {
            children.push(txt(
                format!("Selection: {}", truncate_preview(sel.trim(), 120)),
                true,
                false,
                true,
            ));
        }

        UiNode::card(8.0, 4.0, children)
    }
}

impl Plugin for FeedbackSteerPlugin {
    fn init(&mut self) {
        self.selected_plan_id = host::kv::get_json(KV_SELECTED_PLAN).ok();
        self.recent_captures = host::kv::get_json(KV_RECENT_CAPTURES).unwrap_or_default();
        self.toggles = host::kv::get_json(KV_TOGGLES).unwrap_or_default();
        self.capture_fresh_context();
        self.spawn_refresh_plans();
    }

    fn on_command(&mut self, command: &str) -> bool {
        match command {
            "feedback.capture" | "feedback.capture_screenshot" => {
                self.capture_fresh_context();
                self.last_error = None;
                if self.plans.is_empty() {
                    self.spawn_refresh_plans();
                }
                true
            }
            _ => false,
        }
    }

    fn poll_tick(&mut self) -> bool {
        let mut dirty = false;
        if let Ok(live) = host::context::active() {
            if live.latest_layout_snapshot != self.captured_ctx.latest_layout_snapshot
                && live.latest_layout_snapshot.is_some()
            {
                self.captured_ctx.latest_layout_snapshot = live.latest_layout_snapshot;
                dirty = true;
            }
            if live.latest_screenshot != self.captured_ctx.latest_screenshot
                && live.latest_screenshot.is_some()
            {
                self.captured_ctx.latest_screenshot = live.latest_screenshot;
                dirty = true;
            }
        }

        let Some(mut pending) = self.pending.take() else {
            return dirty;
        };
        loop {
            match pending.handle.poll_read() {
                Ok(PollChunk::Data(bytes)) => {
                    pending.buf.push_str(&String::from_utf8_lossy(&bytes));
                }
                Ok(PollChunk::Pending) => {
                    self.pending = Some(pending);
                    return dirty;
                }
                Ok(PollChunk::Eof) => {
                    if matches!(pending.kind, CmdKind::RefreshPlans)
                        && pending.buf.is_empty()
                        && pending.empty_ticks < 40
                    {
                        pending.empty_ticks += 1;
                        self.pending = Some(pending);
                        return dirty;
                    }
                    match pending.kind {
                        CmdKind::RefreshPlans => {
                            match serde_json::from_str::<NotebookStatus>(&pending.buf) {
                                Ok(nb) => {
                                    self.plans = nb.plans;
                                    self.last_error = None;
                                }
                                Err(err) => {
                                    self.last_error = Some(format!("Failed to parse tul-plan status: {err}"));
                                }
                            }
                        }
                        CmdKind::CreateItem { handoff_after, meta } => {
                            let created_id = extract_created_id(&pending.buf);
                            let prompt = format_agent_prompt(&meta, &created_id);
                            self.record_capture(&meta, created_id.clone(), prompt.clone());
                            if handoff_after {
                                if meta.kind == FeedbackKind::SteeringNote && self.note_kind == NoteKind::Handoff {
                                    self.perform_handoff(&prompt);
                                    self.last_status = Some(format!("Handed off {created_id} to Active Agent"));
                                } else {
                                    let args = build_handoff_note_args(&meta, Some(&created_id), &prompt);
                                    self.spawn_cmd(
                                        args,
                                        CmdKind::AppendHandoffNote {
                                            meta,
                                            created_ref_id: Some(created_id),
                                        },
                                    );
                                }
                            } else {
                                self.last_status = Some(format!("Saved {created_id} to {}", meta.plan_id));
                                let _ = host::toast_info(&format!("Saved {created_id} to {}", meta.plan_id));
                            }
                        }
                        CmdKind::AppendHandoffNote { meta, created_ref_id } => {
                            let note_id = extract_created_id(&pending.buf);
                            let ref_id = created_ref_id.as_deref().unwrap_or(&note_id);
                            let prompt = format_agent_prompt(&meta, ref_id);
                            self.last_created_prompt = Some(prompt.clone());
                            self.perform_handoff(&prompt);
                            self.last_status = Some(format!("Saved {ref_id} + handoff note {note_id}"));
                        }
                    }
                    return true;
                }
                Err(err) => {
                    self.last_error = Some(format!("tul-plan error: {err}"));
                    return true;
                }
            }
        }
    }

    fn on_event(&mut self, event: UiEvent) -> bool {
        match event {
            UiEvent::Click { id } => {
                match id.as_str() {
                    "refresh-all" => {
                        self.capture_fresh_context();
                        self.spawn_refresh_plans();
                    }
                    "capture-layout" => {
                        self.capture_fresh_context();
                        if let Err(err) = host::workspace::capture_snapshot(false) {
                            self.last_error = Some(format!("Layout snapshot failed: {err}"));
                        } else {
                            self.last_status = Some("Capturing layout snapshot…".into());
                        }
                    }
                    "capture-screenshot" => {
                        self.capture_fresh_context();
                        if let Err(err) = host::workspace::capture_snapshot(true) {
                            self.last_error = Some(format!("Screenshot capture failed: {err}"));
                        } else {
                            self.last_status = Some("Capturing layout snapshot + screenshot…".into());
                        }
                    }
                    "open-layout-snapshot" => {
                        if let Some(ref snap) = self.captured_ctx.latest_layout_snapshot {
                            let _ = host::editor::open_file(snap.clone(), None);
                        }
                    }
                    "open-last-snapshot" => {
                        if let Some(ref snap) = self.last_snapshot_path {
                            let _ = host::editor::open_file(snap.clone(), None);
                        }
                    }
                    "copy-last-prompt" => {
                        if let Some(ref prompt) = self.last_created_prompt {
                            let _ = host::clipboard::write(prompt);
                            let _ = host::toast_info("Copied steering prompt to clipboard");
                        }
                    }
                    "dismiss-error" => self.last_error = None,
                    "dismiss-status" => self.last_status = None,
                    "toggle-plan-picker" => self.plan_picker_open = !self.plan_picker_open,
                    "kind-task" => self.kind = FeedbackKind::Task,
                    "kind-bug" => self.kind = FeedbackKind::Bug,
                    "kind-note" => self.kind = FeedbackKind::SteeringNote,
                    "prio-p0" => self.priority = Priority::P0,
                    "prio-p1" => self.priority = Priority::P1,
                    "prio-p2" => self.priority = Priority::P2,
                    "prio-p3" => self.priority = Priority::P3,
                    "note-decision" => self.note_kind = NoteKind::Decision,
                    "note-question" => self.note_kind = NoteKind::Question,
                    "note-handoff" => self.note_kind = NoteKind::Handoff,
                    "toggle-attach-ctx" => {
                        self.toggles.attach_context = !self.toggles.attach_context;
                        self.save_toggles();
                    }
                    "toggle-attach-layout" => {
                        self.toggles.attach_layout_snapshot = !self.toggles.attach_layout_snapshot;
                        self.save_toggles();
                    }
                    "toggle-attach-shot" => {
                        self.toggles.attach_screenshot = !self.toggles.attach_screenshot;
                        self.save_toggles();
                    }
                    "toggle-attach-sel" => {
                        self.toggles.attach_selection = !self.toggles.attach_selection;
                        self.save_toggles();
                    }
                    "submit-feedback" => self.submit_feedback(false),
                    "handoff-agent" => self.submit_feedback(true),
                    other => {
                        if let Some(idx_str) = other.strip_prefix("copy-recent:")
                            && let Ok(idx) = idx_str.parse::<usize>()
                            && let Some(rec) = self.recent_captures.get(idx)
                        {
                            let _ = host::clipboard::write(&rec.prompt);
                            let _ = host::toast_info(&format!("Copied prompt for {}", rec.id));
                        } else if let Some(idx_str) = other.strip_prefix("handoff-recent:")
                            && let Ok(idx) = idx_str.parse::<usize>()
                            && let Some(rec) = self.recent_captures.get(idx).cloned()
                        {
                            self.perform_handoff(&rec.prompt);
                            self.last_status = Some(format!("Handed off {}", rec.id));
                        } else {
                            return false;
                        }
                    }
                }
                true
            }
            UiEvent::InputChange { id, value } => {
                match id.as_str() {
                    "feedback-title" => self.title_draft = value,
                    "feedback-details" => self.details_draft = value,
                    _ => return false,
                }
                true
            }
            UiEvent::InputSubmit { id, value } => {
                if id == "feedback-title" {
                    self.title_draft = value;
                    self.submit_feedback(false);
                    true
                } else if id == "feedback-details" {
                    self.details_draft = value;
                    self.submit_feedback(false);
                    true
                } else {
                    false
                }
            }
            UiEvent::SelectRow { id } => {
                if let Some(pid) = id.strip_prefix("select-target-plan:") {
                    self.set_target_plan(pid.to_string());
                    true
                } else {
                    false
                }
            }
        }
    }

    fn render(&self, _panel_id: &str) -> UiNode {
        let (target_id, _) = self.target_plan();
        let toolbar = UiNode::toolbar(vec![
            UiNode::Kbd {
                keys: "⇧⌘.".into(),
            },
            UiNode::button("refresh-all", "Refresh").with_tooltip("Refresh context & plans"),
            UiNode::button("capture-layout", "Snapshot").with_tooltip("Save layout snapshot JSON"),
            UiNode::button("capture-screenshot", "Screenshot")
                .with_tooltip("Save layout snapshot JSON + PNG screenshot"),
        ]);

        let mut body = Vec::new();
        if let Some(ref err) = self.last_error {
            body.push(UiNode::Card {
                tone: Some("error".into()),
                pad: Some(8.0),
                gap: Some(4.0),
                children: vec![
                    UiNode::Row {
                        gap: Some(6.0),
                        pad: None,
                        justify: Some("between".into()),
                        children: vec![
                            txt("Error", false, true, false),
                            UiNode::button("dismiss-error", "Dismiss"),
                        ],
                    },
                    txt(err, true, false, false),
                ],
            });
        }
        if let Some(ref status) = self.last_status {
            let mut action_btns = Vec::new();
            if self.last_created_prompt.is_some() {
                action_btns.push(UiNode::button("copy-last-prompt", "Copy Prompt"));
            }
            if self.last_snapshot_path.is_some() {
                action_btns.push(UiNode::button("open-last-snapshot", "Open Snapshot"));
            }
            action_btns.push(UiNode::button("dismiss-status", "Dismiss"));
            body.push(UiNode::Card {
                tone: Some("success".into()),
                pad: Some(8.0),
                gap: Some(4.0),
                children: vec![
                    txt(status, false, true, false),
                    UiNode::row(4.0, action_btns),
                ],
            });
        }

        body.push(self.render_plan_selector());

        body.push(UiNode::Row {
            gap: Some(6.0),
            pad: None,
            justify: Some("between".into()),
            children: vec![
                segmented(
                    "feedback-kind",
                    &[
                        ("kind-task", "Task"),
                        ("kind-bug", "Bug"),
                        ("kind-note", "Note"),
                    ],
                    self.kind.seg_id(),
                ),
                segmented(
                    "feedback-priority",
                    &[
                        ("prio-p0", "P0"),
                        ("prio-p1", "P1"),
                        ("prio-p2", "P2"),
                        ("prio-p3", "P3"),
                    ],
                    self.priority.seg_id(),
                ),
            ],
        });

        if self.kind == FeedbackKind::SteeringNote {
            body.push(segmented(
                "feedback-note-kind",
                &[
                    ("note-decision", "Decision"),
                    ("note-question", "Question"),
                    ("note-handoff", "Handoff"),
                ],
                self.note_kind.seg_id(),
            ));
        }

        body.push(UiNode::TextArea {
            id: "feedback-title".into(),
            value: self.title_draft.clone(),
            placeholder: format!(
                "Short {} title for {target_id} (Enter to save)…",
                self.kind.label().to_lowercase()
            ),
            submit_label: None,
            style: Some("inline".into()),
            clear_on_submit: Some(true),
            min_rows: Some(1),
            max_rows: Some(4),
            submit_on_enter: Some(true),
        });
        body.push(UiNode::TextArea {
            id: "feedback-details".into(),
            value: self.details_draft.clone(),
            placeholder: "Details / expected behavior / steering guidance (⌘Enter to save)…".into(),
            submit_label: None,
            style: Some("inline".into()),
            clear_on_submit: Some(false),
            min_rows: Some(2),
            max_rows: Some(8),
            submit_on_enter: Some(false),
        });
        body.push(UiNode::row(
            6.0,
            vec![
                UiNode::primary_button("submit-feedback", "Save to tul-plan")
                    .with_tooltip("Save structured item with attached context & snapshot"),
                UiNode::button_tone("handoff-agent", "Send to Active Agent", Tone::Success)
                    .with_tooltip("Save item, append human handoff note, copy prompt & route to ACP Chat"),
            ],
        ));

        body.push(self.render_context_card());

        if !self.recent_captures.is_empty() {
            let cards: Vec<UiNode> = self
                .recent_captures
                .iter()
                .take(5)
                .enumerate()
                .map(|(idx, rec)| {
                    UiNode::card(
                        6.0,
                        4.0,
                        vec![
                            UiNode::Row {
                                gap: Some(6.0),
                                pad: None,
                                justify: Some("between".into()),
                                children: vec![
                                    UiNode::row(
                                        4.0,
                                        vec![
                                            UiNode::badge(rec.id.clone()),
                                            UiNode::badge(rec.priority.as_str().to_string()),
                                            txt(&rec.plan_id, true, false, false),
                                        ],
                                    ),
                                    UiNode::row(
                                        4.0,
                                        vec![
                                            UiNode::button(format!("copy-recent:{idx}"), "Copy"),
                                            UiNode::button(format!("handoff-recent:{idx}"), "Hand Off"),
                                        ],
                                    ),
                                ],
                            },
                            txt(truncate_preview(&rec.title, 72), false, false, false),
                        ],
                    )
                })
                .collect();
            body.push(UiNode::section("Recent Captures", cards));
        }

        let snap_label = if self.captured_ctx.latest_screenshot.is_some() {
            "Layout + Shot"
        } else if self.captured_ctx.latest_layout_snapshot.is_some() {
            "Layout Saved"
        } else {
            "No Snapshot"
        };

        UiNode::column(
            6.0,
            8.0,
            vec![
                toolbar,
                UiNode::scroll_column("feedback-scroll", 8.0, body),
                UiNode::status_bar(
                    format!("{target_id} · {} {}", self.priority.as_str(), self.kind.label()),
                    snap_label,
                ),
            ],
        )
    }
}

export_plugin!(FeedbackSteerPlugin);

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_plans() -> Vec<PlanInfo> {
        vec![
            PlanInfo {
                id: "P-10".into(),
                title: "Horizon 2".into(),
                status: "active".into(),
            },
            PlanInfo {
                id: "P-37".into(),
                title: "User Feedback Bucket".into(),
                status: "active".into(),
            },
            PlanInfo {
                id: "P-38".into(),
                title: "Feedback Plugin".into(),
                status: "active".into(),
            },
        ]
    }

    fn sample_ctx() -> ActiveContext {
        ActiveContext {
            workspace_root: "/Users/dev/tul-native".into(),
            active_file: Some("/Users/dev/tul-native/crates/tul-studio/src/main.rs".into()),
            mcp_servers: Vec::new(),
            cursor_line: Some(42),
            cursor_col: Some(9),
            selection_snippet: Some("let x = 42;".into()),
            active_panel: Some("Code View (file_editor)".into()),
            active_theme: Some("Orbit (orbit)".into()),
            latest_layout_snapshot: Some(".tul-plan/snapshots/layout-100.json".into()),
            latest_screenshot: Some(".tul-plan/snapshots/screenshot-100.png".into()),
        }
    }

    #[test]
    fn target_plan_prefers_p37_then_active_then_explicit() {
        let plans = sample_plans();
        assert_eq!(resolve_target_plan(&plans, None).0, "P-37");
        assert_eq!(resolve_target_plan(&plans, Some("P-10")).0, "P-10");
        assert_eq!(resolve_target_plan(&plans, Some("P-999")).0, "P-37");
        let without_p37: Vec<_> = plans.into_iter().filter(|p| p.id != "P-37").collect();
        assert_eq!(resolve_target_plan(&without_p37, None).0, "P-38");
        assert_eq!(resolve_target_plan(&[], None).0, "P-37");
    }

    #[test]
    fn context_block_respects_attachment_toggles() {
        let ctx = sample_ctx();
        let all = AttachmentToggles::default();
        let block = format_context_block(&ctx, &all);
        assert!(block.contains("crates/tul-studio/src/main.rs:42:9"));
        assert!(block.contains("Code View (file_editor)"));
        assert!(block.contains("Orbit (orbit)"));
        assert!(block.contains(".tul-plan/snapshots/layout-100.json"));
        assert!(block.contains(".tul-plan/snapshots/screenshot-100.png"));
        assert!(block.contains("let x = 42;"));

        let minimal = AttachmentToggles {
            attach_context: true,
            attach_layout_snapshot: true,
            attach_screenshot: false,
            attach_selection: false,
        };
        let min_block = format_context_block(&ctx, &minimal);
        assert!(min_block.contains("layout-100.json"));
        assert!(!min_block.contains("screenshot-100.png"));
        assert!(!min_block.contains("let x = 42;"));
    }

    #[test]
    fn cli_args_and_handoff_prompt_generation() {
        let ctx = sample_ctx();
        let block = format_context_block(&ctx, &AttachmentToggles::default());
        let task_meta = PendingMeta {
            plan_id: "P-37".into(),
            kind: FeedbackKind::Task,
            priority: Priority::P1,
            title: "Tighten tab spacing".into(),
            details: "Right dock tabs feel cramped.".into(),
            context_block: block.clone(),
            layout_snapshot: ctx.latest_layout_snapshot.clone(),
            screenshot: ctx.latest_screenshot.clone(),
            rel_file_loc: format_file_loc(&ctx),
            active_panel: ctx.active_panel.clone(),
            active_theme: ctx.active_theme.clone(),
        };
        let task_args = build_create_args(&task_meta, NoteKind::Decision, &ctx, true);
        assert_eq!(&task_args[..4], ["task", "add", "--plan", "P-37"]);
        assert!(task_args.contains(&"--id-only".into()));
        assert!(task_args.contains(&"--file".into()));
        assert!(task_args.contains(&"crates/tul-studio/src/main.rs".into()));

        let mut bug_meta = task_meta.clone();
        bug_meta.kind = FeedbackKind::Bug;
        bug_meta.priority = Priority::P0;
        let bug_args = build_create_args(&bug_meta, NoteKind::Decision, &ctx, true);
        assert_eq!(&bug_args[..2], ["problem", "add"]);
        assert!(bug_args.contains(&"critical".into()));

        let mut note_meta = task_meta.clone();
        note_meta.kind = FeedbackKind::SteeringNote;
        let note_args = build_create_args(&note_meta, NoteKind::Question, &ctx, true);
        assert_eq!(&note_args[..2], ["note", "add"]);
        assert!(note_args.contains(&"question".into()));
        assert!(note_args.contains(&"human".into()));

        let prompt = format_agent_prompt(&task_meta, "T-200");
        assert!(prompt.contains("[Steering P-37 | T-200 | P1 Task] Tighten tab spacing"));
        assert!(prompt.contains("layout=.tul-plan/snapshots/layout-100.json"));
        assert!(prompt.contains("screenshot=.tul-plan/snapshots/screenshot-100.png"));

        let handoff_args = build_handoff_note_args(&task_meta, Some("T-200"), &prompt);
        assert!(handoff_args.contains(&"handoff".into()));
        assert!(handoff_args.contains(&"--task".into()));
        assert!(handoff_args.contains(&"T-200".into()));
    }

    #[test]
    fn ui_events_and_render_tree_stay_compact() {
        let mut p = FeedbackSteerPlugin::default();
        p.plans = sample_plans();
        p.captured_ctx = sample_ctx();
        assert!(p.on_event(UiEvent::Click { id: "kind-bug".into() }));
        assert_eq!(p.kind, FeedbackKind::Bug);
        assert!(p.on_event(UiEvent::Click { id: "prio-p0".into() }));
        assert_eq!(p.priority, Priority::P0);
        assert!(p.on_event(UiEvent::Click { id: "toggle-attach-shot".into() }));
        assert!(!p.toggles.attach_screenshot);
        assert!(p.on_event(UiEvent::Click { id: "toggle-plan-picker".into() }));
        assert!(p.plan_picker_open);
        assert!(p.on_event(UiEvent::SelectRow { id: "select-target-plan:P-38".into() }));
        assert_eq!(p.selected_plan_id.as_deref(), Some("P-38"));
        assert!(!p.plan_picker_open);

        let tree = p.render("feedback-steer");
        assert!(tree.count_nodes() < tul_plugin_sdk::abi::MAX_UI_NODES);
        let json = serde_json::to_string(&tree).unwrap();
        assert!(json.contains("Send to Active Agent"));
        assert!(json.contains("Save to tul-plan"));
        assert!(json.contains("layout-100.json"));
    }
}
