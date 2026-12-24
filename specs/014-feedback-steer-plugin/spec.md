# Feature Specification: Development Steering Feedback Plugin (`feedback-steer-rs`)

**Feature Branch**: `014-feedback-steer-plugin`

**Created**: 2026-12-23

**Status**: Completed

**Plan**: `P-38`

**Input**: User request: *"work on p-38"* — Dedicated first-party TulStudio plugin for one-shortcut capture of development steering feedback, auto-attaching workspace context (active file, cursor/panel, theme + layout snapshot saved to a file and linked in the created issue) and routing structured tickets/notes directly into `tul-plan`.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - One-Shortcut Quick Capture & Structured Routing (Priority: P1)

As a developer using TulStudio to build `tul-native` (or any project tracked with `tul-plan`), I want to press `Cmd+Shift+.` (or invoke **Tools → Quick Feedback & Steering…**) to open a dedicated Feedback panel with a persistent target plan selector (defaulting to `P-37`), feedback kind (`Task`, `Bug`, `Steering Note`), and priority (`P0`–`P3`) so I can log feedback without breaking flow.

**Why this priority**: Low-friction capture is the core purpose of `feedback-steer-rs`; if capturing feedback takes more than a few seconds or loses target plan state, steering feedback stops happening.

**Independent Test**: Trigger `feedback.capture` via `Cmd+Shift+.` or the Tools menu, confirm the right dock un-minimizes if collapsed and opens the Feedback panel, select a plan, choose kind (`Task`/`Bug`/`Steering Note`) and priority, enter a title, submit, and confirm a structured record is created in `tul-plan` with the selected plan and priority.

**Acceptance Scenarios**:

1. **Given** TulStudio is focused on a code editor or tool panel (including while an `Input` has focus), **When** the user presses `Cmd+Shift+.`, **Then** the Feedback panel activates in the right dock (un-minimizing the dock if collapsed).
2. **Given** `P-37` exists in the loaded `tul-plan` notebook and no explicit plan override is saved in KV, **When** the Feedback panel opens, **Then** `P-37` is selected as the default target plan.
3. **Given** the user chooses `Task`, `Bug`, or `Steering Note` with a priority (`P0`–`P3`) and enters a non-empty title, **When** clicking **Save to tul-plan** (or pressing Enter in the title input), **Then** the plugin runs the corresponding `tul-plan` CLI command (`task add`, `problem add`, or `note add`) and records the created ID in Recent Captures.

---

### User Story 2 - Automatic Workspace Context, Layout Snapshot & Optional Screenshot (Priority: P1)

As a developer filing UI/UX or engineering feedback, I want my current workspace context (workspace root, active file, cursor line/col, active panel, active theme) plus a saved workspace layout snapshot JSON file (and optional screenshot PNG and editor selection snippet) automatically attached and linked in the created `tul-plan` record so future agents and developers can reproduce the exact state.

**Why this priority**: Steering feedback like *"this tab feels cramped"* or *"this badge clips"* is ambiguous without knowing which file, panel, theme, and layout geometry were active at the moment of capture.

**Independent Test**: Open a non-secret file with a cursor position and selection, choose a theme, trigger `feedback.capture` (and optionally `feedback.capture_screenshot`), verify `.tul-plan/snapshots/layout-<ts>.json` (and `screenshot-<ts>.png` when requested) are written atomically, verify the plugin freezes pre-activation context (recording the panel the user was looking at rather than the Feedback panel), and verify the created `tul-plan` item links the snapshot path.

**Acceptance Scenarios**:

1. **Given** the user is focused on an editor or tool panel when pressing `Cmd+Shift+.`, **When** `feedback.capture` executes, **Then** the host snapshots the pre-activation `ActiveContext` (including `active_panel` and `active_theme`) and writes `.tul-plan/snapshots/layout-<ts>.json` containing the workspace `LayoutConfig`, read-only `UiSnapshot`, and sanitized context before activating the Feedback panel.
2. **Given** the user invokes **Tools → Capture Layout Snapshot + Screenshot** or clicks **Screenshot** in the panel, **When** capture completes, **Then** a PNG is encoded off the UI thread and saved to `.tul-plan/snapshots/screenshot-<ts>.png` and linked in `ActiveContext.latest_screenshot`.
3. **Given** the active file is a secret path (e.g., `.env`, `*.pem`, `credentials.json`), **When** `ActiveContext` is provided to the plugin or written to snapshot JSON, **Then** `selection_snippet` is redacted (`None`) and MCP environment secrets are never exposed.
4. **Given** the user toggles off any context switch (`Context`, `Layout`, `Screenshot`, `Selection`), **When** submitting feedback, **Then** the disabled attachments are omitted from the generated `tul-plan` payload.

---

### User Story 3 - One-Click Send to Active Agent / Hand Off (Priority: P1)

As a developer collaborating with an AI coding agent in TulStudio (ACP Chat or an external terminal agent), I want a one-click **Send to Active Agent** action that logs the item (if not yet saved), appends a structured `human` `handoff` note in `tul-plan`, copies a concise handoff prompt to the clipboard, and routes the prompt to ACP Chat when enabled.

**Why this priority**: Closing the loop between capturing feedback and steering an active agent eliminates manual copy-pasting and guarantees the steering directive is also durably persisted in `tul-plan`.

**Independent Test**: Enter feedback in the panel, click **Send to Active Agent**, verify the item is created in `tul-plan`, a `human` `handoff` note referencing the created ID and snapshot path is appended, the concise prompt is written to the clipboard, and (when `acp-chat-go` is enabled) the ACP Chat panel opens and receives the prompt.

**Acceptance Scenarios**:

1. **Given** a feedback draft in the panel, **When** the user clicks **Send to Active Agent**, **Then** the plugin persists the feedback item (using `--id-only`), chains a `tul-plan note add --kind handoff --author human` command referencing the created ID and context/snapshot paths, writes a concise steering prompt to the clipboard, and invokes `host::agent::handoff(prompt, true)`.
2. **Given** `acp-chat-go` is loaded and enabled, **When** the host processes `AgentHandoffRequest { open_agent_panel: true, .. }`, **Then** TulStudio opens/activates `plugin:acp-chat-go:acp-chat` (un-minimizing its dock if collapsed) and submits the prompt.
3. **Given** `acp-chat-go` is disabled or absent, **When** the host processes `AgentHandoffRequest`, **Then** the prompt is still copied to the clipboard and a confirmation toast notifies the user.
4. **Given** an item in Recent Captures, **When** clicking **Copy** or **Hand Off**, **Then** the stored concise prompt is copied to the clipboard or handed off without recreating the `tul-plan` ticket.

---

### Edge Cases

- **Secret files & redaction**: `is_secret_path` must strip `selection_snippet` both in `file_editor` / `StudioState::snapshot_active_context` and inside `tul-plugin-host` (`host_get_active_context`). Snapshot JSON files must never include `selection_snippet` or `mcp_servers`.
- **Minimized right dock**: When `Cmd+Shift+.` triggers `feedback.capture` or `host_agent_handoff` opens ACP Chat, `open_or_activate_panel` must un-minimize the target dock stack so the panel is immediately visible.
- **Pre-activation context freeze**: Capturing `ActiveContext` and layout snapshot *before* opening the Feedback panel ensures `active_panel` records what the user was inspecting instead of `"Feedback (plugin:feedback-steer-rs:feedback-steer)"`.
- **Missing `P-37`**: If `P-37` is absent from the notebook, default target plan falls back to the newest `active` plan, then newest non-completed/archived plan, then `"P-37"`.
- **`tul-plan` binary resolution**: Try `tul-plan`, `./target/release/tul-plan`, and `./target/debug/tul-plan` (matching `plugins/tul-plan-rs`).
- **Built-in shortcut safety**: Plugin menu shortcut binding must normalize common syntaxes (`Cmd+Shift+.` → `secondary-shift-.`) and skip binding if the canonical sequence collides with any built-in `COMMANDS` entry.
- **High-frequency typing**: `PluginPanelView` must NOT include `cursor_line`/`cursor_col` in its re-render context key so typing in an editor never triggers 60Hz WASM re-renders.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: System MUST extend `ActiveContext` in `tul-plugin-abi` with optional `#[serde(default)]` fields: `cursor_line`, `cursor_col`, `selection_snippet`, `active_panel`, `active_theme`, `latest_layout_snapshot`, and `latest_screenshot`.
- **FR-002**: System MUST add `AgentHandoffRequest { prompt: String, open_agent_panel: bool }` to `tul-plugin-abi`.
- **FR-003**: System MUST expose `host_capture_snapshot` (gated by `permissions.devtools_read`) and `host_agent_handoff` (gated by `permissions.clipboard`) in `tul-plugin-host` (including native debug proxy) and safe wrappers in `tul-plugin-sdk`.
- **FR-004**: Host MUST redact `selection_snippet` in `host_get_active_context` whenever `active_file` matches `is_secret_path`.
- **FR-005**: `libdevtuls` MUST expose non-drawing `capture_current_frame_snapshot` and async `capture_active_window_png` helpers for in-process host use.
- **FR-006**: `tul-studio` MUST bind `MenuContribution.shortcut` entries (including `Input` context binding for `secondary-*` shortcuts) without overriding conflicting built-in `COMMANDS` bindings.
- **FR-007**: `tul-studio` MUST un-minimize minimized dock stacks in `open_or_activate_panel` and route `plugin:*` panels to the right dock when newly mounted.
- **FR-008**: `tul-studio` MUST capture and atomically persist `.tul-plan/snapshots/layout-<ts>.json` (and `screenshot-<ts>.png` when requested) off the UI thread, excluding `selection_snippet` and `mcp_servers` from the saved JSON.
- **FR-009**: `tul-studio` MUST provide `feedback-steer-rs` with `Cmd+Shift+.` (`feedback.capture`) and Tools menu commands (`feedback.capture`, `feedback.capture_screenshot`).
- **FR-010**: `feedback-steer-rs` MUST support target plan selection (defaulting to `P-37`, persisted in KV), kind (`Task`, `Bug`, `Steering Note`), note kind (`Decision`, `Question`, `Handoff`), priority (`P0`–`P3`), and attachment toggles (`Context`, `Layout`, `Screenshot`, `Selection`).
- **FR-011**: `feedback-steer-rs` MUST route submissions into `tul-plan` via `task add`, `problem add`, or `note add` using `--id-only`, attach formatted context and snapshot links, and persist recent captures in KV (max 10).
- **FR-012**: `feedback-steer-rs` MUST provide one-click **Send to Active Agent** chaining a `human` `handoff` note in `tul-plan`, writing a concise prompt to the clipboard, and invoking `host::agent::handoff(prompt, true)`.

### Key Entities

- **`ActiveContext`** *(extended)*: Workspace root, active file, cursor line/col, redacted selection snippet, active panel label, active theme label, latest layout snapshot relative path, latest screenshot relative path, and (for `agy`-allowed plugins only) MCP servers.
- **`AgentHandoffRequest`**: Structured prompt payload with `open_agent_panel` routing flag.
- **Layout Snapshot File** (`.tul-plan/snapshots/layout-<ts>.json`): Schema-versioned JSON bundling sanitized capture context, `tul_core::LayoutConfig`, and `libdevtuls::UiSnapshot`.
- **`CaptureRecord`**: Persisted recent capture entry inside `feedback-steer-rs` KV containing created ID, plan ID, kind, priority, title, snapshot paths, and generated handoff prompt.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: All existing plugin WASM tests and legacy `ActiveContext` JSON payloads deserialize and pass without regressions.
- **SC-002**: `Cmd+Shift+.` normalizes to `secondary-shift-.`, validates via `validate_keystroke_sequence`, and has zero conflicts with built-in `COMMANDS`.
- **SC-003**: Snapshot files write atomically to `.tul-plan/snapshots/` with zero secret fields (`selection_snippet` / `mcp_servers`) serialized.
- **SC-004**: `plugins/feedback-steer-rs` builds cleanly offline to `wasm32-unknown-unknown` release and passes host integration + unit tests.
- **SC-005**: `tul-lint --strict` reports zero errors/warnings and `tul-plan spec check P-38` exits 0 with zero drift.

## Assumptions

- `plugins/feedback-steer-rs` remains an out-of-workspace crate matching `plugins/tul-plan-rs` (built with `--offline --target wasm32-unknown-unknown --release`).
- `tul-plan` CLI supports `--id-only`, `--desc`, `--file`, `--severity`, `--symptom`, `--kind handoff`, and `--author human` (shipped in Spec 013 / `P-36`).
- Snapshot artifacts live under `<project_root>/.tul-plan/snapshots/` as workspace-relative paths so both humans and agents can open or link them directly.
