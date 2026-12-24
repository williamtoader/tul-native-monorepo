# Feature Specification: `tul-plan` DX, Spec Kit Sync & Concurrency Safety

**Feature Branch**: `013-tul-plan-dx-and-spec-sync`

**Created**: 2026-12-23

**Status**: Completed

**Plan**: `P-36`

**Input**: User request: *"in your recent usage of tul plan notebook have you idenitfied any fricition in using it, any nice to haves that would improve your development experience?"* -> *"create a spec first"*

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Rich Filtering, Global Search & Single-Command Orientation (Priority: P1)

As an agent or developer working in `tul-native`, I want to filter tasks, problems, and notes precisely, search across the entire notebook, and orient myself with a single compact command so I do not waste round-trips or dump hundreds of completed records into context.

**Why this priority**: Every single task begins with orientation and filtering (e.g., *"implement the open P1 tickets in P-26"*). Today `task list` cannot filter by priority or "open" (non-`done`), `note list` cannot filter by plan/task/author, and `status` prints all 30+ completed plans inline.

**Independent Test**: Seed a notebook with multiple plans (active and completed), tasks across priorities/statuses/owners, problems, and notes. Run `task list --plan P-26 --priority p1 --status open`, `problem list --plan P-26`, `note list --author human --unacked`, `search "solarized"`, and `orient --json`, and verify exact filtering and compact output.

**Acceptance Scenarios**:

1. **Given** tasks in `P-26` with mixed priorities and statuses, **When** running `tul-plan task list --plan P-26 --priority p1 --status open`, **Then** only non-`done` P1 tasks in `P-26` are returned.
2. **Given** 30 completed plans and 2 active plans, **When** running `tul-plan orient`, **Then** output includes active plans, unacked human notes, open problems, in-progress/blocked tasks, and the top 5 actionable `todo` tasks, while omitting the full completed-plans list.
3. **Given** notes and problems across plans, **When** running `tul-plan search <query> [--json]`, **Then** case-insensitive substring matches across plans, tasks, problems, and notes are returned grouped by entity type with IDs and titles/snippets.

---

### User Story 2 - Batch Operations, Auto-Complete Plan & Script-Friendly IDs (Priority: P1)

As an agent or developer managing multi-task waves, I want to start or close multiple tasks in one command, optionally advance to the next task or complete the plan automatically, and emit raw IDs when scripting so multi-step waves require minimal round-trips.

**Why this priority**: Closing a 4–14 task spec wave currently takes one CLI call per task plus a separate `plan update --status completed` call after reading the hint, and parsing IDs out of human-formatted stdout (`Created task T-173 [...]`) is brittle.

**Independent Test**: Create a plan with `--id-only`, create 3 tasks with `--id-only`, start two in one command (`task start T-1 T-2`), close all three with `task done T-1 T-2 T-3 --verify "ok" --complete-plan`, and verify the plan transitions to `completed` cleanly.

**Acceptance Scenarios**:

1. **Given** open tasks `T-1`, `T-2`, `T-3` in active plan `P-1`, **When** running `tul-plan task done T-1 T-2 --verify "cargo test ok"`, **Then** both tasks become `done` with the verification string persisted in a single locked write.
2. **Given** `T-3` is the last non-`done` task in `P-1`, **When** running `tul-plan task done T-3 --complete-plan`, **Then** `T-3` is marked `done` and `P-1` is marked `completed`.
3. **Given** `task done T-1 --start-next`, **When** another eligible actionable task exists in the same plan (or highest priority overall), **Then** that task is automatically transitioned to `in_progress` and printed.
4. **Given** `tul-plan plan add --title "..." --id-only` (or `-q`), **When** it succeeds, **Then** stdout contains only the raw ID (e.g. `P-36\n`).

---

### User Story 3 - Review Gates (`waiting_review`) & Task Dependencies (`depends_on`) (Priority: P1)

As a developer using Spec-Driven Development, I want a `waiting_review` task status for specs/PRs awaiting human approval and a `depends_on` list on tasks so `tul-plan next` and `orient` only surface work that is genuinely ready to execute.

**Why this priority**: Today `T-162` sits in `in_progress` while Spec 011 awaits user approval, causing `tul-plan next` to repeatedly suggest it ahead of unblocked actionable work.

**Independent Test**: Create tasks `T-1` (`waiting_review`), `T-2` (`todo`, `depends_on: ["T-1"]`), and `T-3` (`todo`, no deps). Verify `tul-plan next` selects `T-3`, and after `T-1` becomes `done`, `tul-plan next` selects `T-2`. Verify creating a dependency cycle returns an error.

**Acceptance Scenarios**:

1. **Given** task `T-1` has status `waiting_review`, **When** running `tul-plan next`, **Then** `T-1` is excluded from actionable recommendations (and shown separately under a Waiting Review section in `orient`/`status`).
2. **Given** task `T-2` lists `T-1` in `depends_on` and `T-1` is not `done`, **When** running `tul-plan next`, **Then** `T-2` is skipped until `T-1` is marked `done`.
3. **Given** `T-1` depends on `T-2`, **When** attempting `tul-plan task update T-2 --depends-on T-1`, **Then** the command fails with a cycle-detection error and does not mutate the notebook.

---

### User Story 4 - Explicit Human Note Acknowledgement (`note ack`) (Priority: P2)

As a user adding feedback or questions via the web UI, I want my notes to remain surfaced to agents until explicitly acknowledged rather than disappearing as soon as the agent posts an unrelated progress note.

**Why this priority**: `unread_human_notes` is currently inferred from array position (`author == "human"` after the last `author == "agent"`). Any routine `task done --note` silently hides unanswered human instructions or questions.

**Independent Test**: Add a `human` note `N-1`, add an `agent` progress note `N-2`, run `tul-plan next --json` and confirm `N-1` is still in `unread_human_notes`. Run `tul-plan note ack N-1`, run `tul-plan next --json`, and confirm `N-1` is no longer listed.

**Acceptance Scenarios**:

1. **Given** a new note created with `author = "human"`, **When** saved, **Then** `acked` defaults to `false`.
2. **Given** an unacked human note `N-1` and a newer agent note `N-2`, **When** running `tul-plan orient` or `tul-plan next`, **Then** `N-1` still appears in unacked human notes.
3. **Given** `tul-plan note ack N-1` (or `POST /api/notes/N-1/ack` from the web UI), **When** completed, **Then** `N-1.acked` becomes `true` and it no longer appears in `--unacked` queries.

---

### User Story 5 - First-Class Spec Kit Integration (`spec_path`, Import & Sync) (Priority: P2)

As a developer following Spec Kit + `tul-plan`, I want plans to link directly to their `specs/<NNN-feature>/` directory, import checklist items from `tasks.md` into `tul-plan`, and sync completion checkboxes back to `tasks.md`.

**Why this priority**: Today Spec Kit `tasks.md` files and `tul-plan` tasks are maintained manually in duplicate and drift easily.

**Independent Test**: Create a plan with `--spec specs/demo`, write a temp `tasks.md` with `- [ ] Task A` and `- [x] Task B`, run `tul-plan task import --plan P-1`, re-run import to confirm idempotency, mark `Task A` done in `tul-plan`, run `tul-plan spec sync P-1`, and verify `tasks.md` updates `[ ]` -> `[x]` and annotates task IDs without destroying surrounding Markdown prose.

**Acceptance Scenarios**:

1. **Given** a plan created with `--spec specs/013-tul-plan-dx-and-spec-sync`, **When** running `tul-plan plan show P-36`, **Then** the spec path and existence status of `spec.md`, `plan.md`, `tasks.md` are displayed.
2. **Given** `tasks.md` contains checklist lines, **When** running `tul-plan task import --plan P-36`, **Then** missing checklist items are added as linked tasks and already-imported items (matched by embedded `[T-*]` tag or normalized title) are skipped.
3. **Given** tasks in `P-36` change status, **When** running `tul-plan spec sync P-36`, **Then** matching checklist lines in `tasks.md` reflect `[x]` for `done` and `[ ]` for all other statuses while preserving non-checklist content.

---

### User Story 6 - Cross-Process Write Locking, Audit Metadata & Web UI Parity (Priority: P2)

As a user who runs the `tul-plan` web server (`scripts/start-tul-plan-web.sh`) alongside CLI-driving agents, I want concurrent reads/writes serialized safely via a lockfile and optional file/commit metadata recorded when tasks finish.

**Why this priority**: `save_atomic` prevents torn JSON files, but concurrent read-modify-write calls from `tul-plan serve` and an agent CLI can still silently drop updates via last-writer-wins.

**Independent Test**: Spawn concurrent threads/subprocesses performing 20+ independent `task add` / `note add` updates against the same temp notebook file and verify zero lost updates and valid JSON at the end.

**Acceptance Scenarios**:

1. **Given** two processes invoke `NotebookStore::update_locked` simultaneously, **When** both write to the same notebook, **Then** the second waits on `.tul-plan/notebook.json.lock`, reloads the latest state written by the first, applies its mutation, and commits atomically with zero lost records.
2. **Given** a stale lockfile whose holder PID is dead or older than the timeout threshold, **When** a new writer acquires the lock, **Then** the stale lock is safely replaced rather than deadlocking indefinitely.
3. **Given** `tul-plan task done T-1 --files src/a.rs,src/b.rs --commit auto`, **When** executed inside a git repo, **Then** `files` and `commit` (short SHA from `git rev-parse --short HEAD`) are recorded on `T-1`.

---

### Edge Cases

- **Legacy notebooks missing new fields**: Existing `.tul-plan/notebook.json` files without `spec_path`, `depends_on`, `commit`, or `acked` must load without error via `#[serde(default)]`.
- **Legacy `human` notes migration**: To avoid flooding `orient` with dozens of old historical human notes on upgrade, `acked` defaults to `false` when serialized for new human notes; for legacy deserialized notes where `acked` is absent, a helper treats notes created *before* the last `agent` note as implicitly acknowledged unless explicitly marked unacked, OR `note ack --all-before-last-agent` provides a one-shot baseline cleanup (exact policy documented in `plan.md`).
- **Missing or invalid IDs in batch commands**: If `tul-plan task done T-1 T-999` includes a nonexistent ID, fail atomically without partially mutating `T-1`.
- **Dependency deletion / invalid refs**: `task delete T-1` removes or warns if other tasks list `T-1` in `depends_on` (remove dangling reference or reject with error — rejected unless `--force` or auto-cleaned safely; see `plan.md`).
- **Deleted/missing `spec_path` files**: `task import` / `spec sync` return clear errors when `<spec_path>/tasks.md` does not exist; `plan show` simply reports `missing`.
- **Lock timeout**: If lock cannot be acquired within 5 seconds, return an actionable error mentioning the lockfile path.
- **`plugins/tul-plan-rs` compatibility**: Existing plugin deserializers ignore unknown JSON fields (`#[serde(default)]`), so adding optional fields must not break the WASM panel.
- **`git` unavailable or dirty repo**: `--commit auto` records the short HEAD SHA (or gracefully leaves `commit` empty with a warning if `git` fails or is outside a repo).
- **Web UI (`web/index.html`) safety**: All rendered user text continues using `textContent` / escaped rendering; no `innerHTML` with untrusted strings.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: System MUST support `task list` filters `--plan`, `--status` (including pseudo-filter `open` = any status != `done`), `--priority`, `--owner`, `--query`, and `--json`.
- **FR-002**: System MUST support `problem list` filters `--plan`, `--task`, `--status`, `--severity`, `--query`, and `--json`.
- **FR-003**: System MUST support `note list` filters `--plan`, `--task`, `--author`, `--kind`, `--unacked`, `--query`, `--limit`, and `--json`.
- **FR-004**: System MUST provide `tul-plan search <query> [--json]` performing case-insensitive substring matching across plans, tasks, problems, and notes.
- **FR-005**: System MUST provide `tul-plan orient [--json]` and `tul-plan status --compact` summarizing active plans, unacked human notes, open problems, in-progress/blocked/waiting-review tasks, and top 5 actionable `todo` tasks without listing all completed plans.
- **FR-006**: System MUST support multiple task IDs on `task start <ID...>` and `task done <ID...>` with atomic all-or-nothing validation.
- **FR-007**: System MUST support `--start-next`, `--complete-plan`, `--files <csv>`, and `--commit <sha|auto>` on `task done`.
- **FR-008**: System MUST support `--id-only` / `-q` on `plan add`, `task add`, `problem add`, and `note add`.
- **FR-009**: System MUST add `"waiting_review"` to `TASK_STATUSES` and exclude `waiting_review` tasks from `select_next_tasks`.
- **FR-010**: System MUST add `depends_on: Vec<String>` (`#[serde(default)]`) to `Task`, validate referenced IDs exist and introduce no cycles, and exclude tasks with any non-`done` dependency from `select_next_tasks`.
- **FR-011**: System MUST add `acked: bool` (`#[serde(default)]`) to `Note`, default `acked` to `false` for new `human` notes and `true` for `agent` notes, and provide `tul-plan note ack <N-ID...>` and `POST /api/notes/:id/ack`.
- **FR-012**: System MUST add `spec_path: Option<String>` (`#[serde(default)]`) to `Plan` (`--spec <dir>` on `plan add`/`update`).
- **FR-013**: System MUST provide `tul-plan task import --plan <P-ID> [--from <path>]` (idempotent checklist import) and `tul-plan spec sync <P-ID>` (updates checkboxes and annotates `[T-*]` IDs in `tasks.md`).
- **FR-014**: System MUST serialize all CLI and HTTP read-modify-write mutations via an exclusive lockfile (`NotebookStore::update_locked`) with retry backoff and stale-lock recovery.
- **FR-015**: System MUST expose `waiting_review`, `depends_on`, `commit`, `spec_path`, `note ack`, and batch-done in `tul-plan serve` REST API and web UI (`web/index.html`) while remaining backward compatible with `plugins/tul-plan-rs`.
- **FR-016**: System MUST provide `tul-plan spec check [P-ID]` drift detection comparing `spec.md` `Status:` header against plan status and `tasks.md` top-level checkboxes against linked `tul-plan` task statuses, exiting non-zero when drift is detected.
- **FR-017**: System MUST support `--dry-run` on `task import` and `spec sync` so developers and agents can preview proposed notebook or Markdown changes without mutating files.

### Key Entities

- **Plan** *(extended)*: adds `spec_path: Option<String>` pointing to a Spec Kit directory relative to the repo root (e.g. `specs/013-tul-plan-dx-and-spec-sync`).
- **Task** *(extended)*: adds `depends_on: Vec<String>` (prerequisite task IDs), `commit: String` (optional short git SHA), and new status `"waiting_review"`.
- **Note** *(extended)*: adds `acked: bool` for explicit acknowledgement of human notes/questions.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: Agent task startup reduces from 3 CLI calls (`status`, `next`, `note list --limit 10`) to 1 call (`tul-plan orient`) with output excluding the historical completed-plans list.
- **SC-002**: Closing a 5-task verified wave + completing its plan reduces from 6 CLI calls to 1 call (`tul-plan task done T-1 T-2 T-3 T-4 T-5 --verify "..." --complete-plan`).
- **SC-003**: 100% of concurrent write stress test operations (20+ parallel mutators) persist with zero lost updates and valid JSON.
- **SC-004**: `tul-plan task import` followed by `tul-plan task import` again creates zero duplicate tasks; `tul-plan spec sync` round-trips `[x]`/`[ ]` accurately without altering non-checklist Markdown lines.
- **SC-005**: Unacked `human` notes remain surfaced across arbitrary `agent` progress notes until explicitly acknowledged via `note ack` or web UI.
- **SC-006**: Existing `.tul-plan/notebook.json` and `plugins/tul-plan-rs` continue loading without error or schema migration failure.

## Spec-Driven Development (SDD) Retrospective

Grounded in `tul-native` specs `001`–`012` (including the 14-ticket `P-26` wave in Spec 010, the architecture decoupling audit in Spec 011, and the ABI/UI parity work in Spec 012), this section captures what worked, what created friction, and concrete footguns to guard against going forward.

### What Worked Well (Lessons Learned)

- **Pre-code coupling audits prevent expensive mid-flight pivots.** Spec 011's 6,698-LOC coupling audit separated `tul-studio`'s internal `attach_if_env` self-inspection from extractable DevTools panels and surfaced ABI v3 gaps *before* touching production code.
- **Wave-ordered dependency decomposition reduces rework.** Grouping Spec 010 into Waves A–E explicitly surfaced `T-156` (plugin enable/disable switches) as a prerequisite for `T-164` (headless `rust-lang-rs`), eliminating mid-wave thrashing.
- **The Constitution Check acts as an active engineering gate.** Checking `.specify/memory/constitution.md` before coding consistently caught 120fps main-thread risks, `#[serde(default)]` backward-compatibility requirements, `.id(...).test_support()` aborts, and right-dock `Anchor::TopRight` popover clipping.
- **Multi-perspective framing catches blind spots early.** Reviewing behavior through Business Analyst, UX Designer, and Senior Engineer lenses surfaced focus-loss edge cases, badge clipping, and keyboard muscle-memory expectations before implementation.

### What Could Go Better

- **Dual source of truth drift.** Spec Kit Markdown files and `.tul-plan/notebook.json` currently drift immediately after coding starts. For example, `specs/010-p26-p1-ide-wave/spec.md` still reads `Status: Draft` even after all 14 tasks were verified and closed in `tul-plan`, and `tasks.md` checkboxes require manual duplication.
- **Unclear spec tiering and approval boundaries.** Spec 010 bundled 14 heterogeneous tickets into one mega-spec, Spec 012 was a tight single-feature spec, and Spec 011 (`T-162`) remains stuck in `in_progress` while awaiting human approval. Formal **Spec Tiers** solve this:
  - *Tier 0 (trivial single-file fix / script)*: `tul-plan` task only (no Spec Kit directory).
  - *Tier 1 (focused feature / ABI extension)*: concise `spec.md`, `plan.md`, `tasks.md` (like Spec 012).
  - *Tier 2 (architectural refactor / multi-crate migration)*: full spec + coupling audit + mandatory human review gate tracked with `waiting_review` status (like Spec 011).
- **Post-implementation reconciliation gap.** Real discoveries hit during implementation (e.g., `acp-chat-go` requiring `-buildmode=c-shared`, `ThemeStyle.color` being private in `gpui-component`, dropping `Eq` on `ThemeContribution` for `f32`) tend to stay buried in chat transcripts instead of updating `plan.md` or closing out `tul-plan` decision/problem records.
- **Disconnected helper scripts.** `.specify/scripts/` helpers do not integrate with `tul-plan`, so agents skip them and manually mirror plans/tasks across both systems.

### Potential Footguns (SDD Process & Spec 013 Tooling)

| Footgun | Risk | Mitigation in Spec 013 / Process |
|---------|------|----------------------------------|
| **Spec theater** | Boilerplate specs for trivial edits waste context tokens and slow iteration. | Apply Tier 0/1/2 policy; skip Spec Kit dirs for Tier 0 tasks. |
| **Stale specs lying to future agents** | Shipped specs left marked `Draft` or out-of-sync `tasks.md` mislead future sessions into re-doing or mis-scoping work. | `tul-plan spec sync` updates `spec.md` `Status:` header and `tasks.md` checkboxes; `tul-plan spec check` flags drift (non-zero exit). |
| **Premature implementation lock-in in `spec.md`** | Hardcoding Rust struct/field names inside `spec.md` makes requirements brittle during refactors. | Keep `spec.md` focused on user-visible behavior (`what`/`why`); keep exact types, bounds, and file layouts in `plan.md`. |
| **Checklist parser corrupting `tasks.md`** | Naive regex import/sync could duplicate nested sub-bullets, reformat headings, or overwrite prose. | Scope strictly to top-level checklist lines (`^- \[( |x|X)\] `), match by stable `[T-*]` ID first (normalized title second), support `--dry-run`, and write atomically. |
| **Lockfile contention during slow ops** | Running subprocesses like `git rev-parse` while holding `.tul-plan/notebook.json.lock` widens contention windows and risks timeouts. | Resolve `--commit auto` and any external I/O *before* acquiring `NotebookStore::update_locked`. |
| **Legacy `acked` migration blind spot** | Blindly defaulting missing `acked` to `true` on upgrade could silently hide a recent unread human note entered before Spec 013 shipped. | Deserialize `acked` as `Option<bool>` during load migration: mark legacy human notes *before* the last `agent` note as `acked: true`, and leave any legacy human note *after* the last `agent` note as `acked: false`. |
| **Accidental `--complete-plan` on roadmap plans** | Auto-closing long-lived umbrella plans (e.g., `P-26`) when finishing one wave would prematurely hide open work. | Keep `--complete-plan` strictly opt-in and only succeed when zero non-`done` tasks remain in that plan. |

## Assumptions

- `crates/tul-plan` remains zero-new-dependency (only `serde`, `serde_json`, and Rust `std`).
- JSON schema `version` remains `1` with additive `#[serde(default)]` fields so older readers/plugins continue functioning cleanly.
- Cross-process lockfile uses standard filesystem atomic creation (`OpenOptions::new().write(true).create_new(true)`) so it works identically on macOS and Linux without adding `libc`/`fs2`.
- Spec Kit files follow the standard layout `specs/<NNN-feature>/{spec.md, plan.md, tasks.md}`.
