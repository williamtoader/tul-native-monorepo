# Implementation Plan: `tul-plan` DX, Spec Kit Sync & Concurrency Safety

**Branch**: `013-tul-plan-dx-and-spec-sync` | **Date**: 2026-12-23 | **Spec**: [spec.md](./spec.md)

**Plan**: `P-36`

## Summary

Upgrade `crates/tul-plan` with zero new external dependencies to eliminate recent agent/developer workflow friction: cross-process lockfile safety (`NotebookStore::update_locked`), backward-compatible additive schema fields (`Plan.spec_path`, `Task.depends_on`, `Task.commit`, `Note.acked`, `TASK_STATUSES += "waiting_review"`), rich CLI filtering + `search` + `orient`, batch task operations with `--start-next`/`--complete-plan` and `--id-only`, explicit `note ack`, bidirectional Spec Kit `tasks.md` import/sync, and REST/web UI parity.

## Technical Context

**Language/Version**: Rust edition 2024 (workspace toolchain)

**Primary Dependencies**: `serde`, `serde_json`, Rust `std` only (unchanged [Cargo.toml](file:///Users/madnerd/tul-rust/crates/tul-plan/Cargo.toml))

**Storage**: `.tul-plan/notebook.json` (JSON schema v1 with additive `#[serde(default)]` fields) + transient lockfile `.tul-plan/notebook.json.lock`

**Testing**: `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test -p tul-plan` (unit + concurrency + Spec Kit roundtrip tests) + `cargo run -p tul-lint -- --strict`

**Target Platform**: macOS / Linux CLI + localhost HTTP web UI

**Project Type**: Workspace CLI binary & embedded HTTP server (`crates/tul-plan`)

**Performance Goals**: `<25ms` CLI read/write latency on typical notebooks (<1,000 records); lock acquisition retry backoff capped at 5s

**Constraints**: Zero new crate dependencies; 100% backward compatible with existing `.tul-plan/notebook.json` and `plugins/tul-plan-rs`

**Scale/Scope**: Single crate (`crates/tul-plan`) + optional `AGENTS.md` workflow doc update after approval

## Constitution Check

*GATE: Must pass before implementation.*

- **Article I (120fps Main-Thread Sanctity):** `tul-plan` runs out-of-process from `tul-studio`; `plugins/tul-plan-rs` already parses notebook JSON asynchronously via `tul-plugin-host` tool runner and ignores unknown optional fields (`#[serde(default)]`). **PASS.**
- **Article II (Capability-Sandboxed Extensibility):** No plugin permissions or host ABIs expanded. Local HTTP server keeps existing request size limits (`16 KiB` headers, `1 MiB` body) and loopback default (`127.0.0.1`). **PASS.**
- **Article III (Inspectable & Testable by Construction):** CLI offers `--json` and `--id-only` on machine-consumed commands; HTTP API supports direct curl/test verification; `tul-lint --strict` remains clean. **PASS.**
- **Article IV (Spec-First & Unified Tracking):** Spec Kit directory `specs/013-tul-plan-dx-and-spec-sync/` created before implementation and linked to draft plan `P-36`. **PASS.**
- **Article V (GPUI UI & Resource Invariants):** No GPUI host code modified. Web UI keeps `textContent` / safe escaping. **PASS.**
- **Article VI (Verification Before Completion):** Plan includes unit, concurrency, Spec Kit roundtrip, and `tul-lint --strict` verification gates before closing tasks. **PASS.**

## Project Structure

### Documentation (this feature)

```text
specs/013-tul-plan-dx-and-spec-sync/
├── spec.md    # Feature requirements & acceptance scenarios
├── plan.md    # This file
└── tasks.md   # Wave-grouped atomic implementation checklist
```

### Source Code (repository root)

```text
crates/tul-plan/
├── Cargo.toml           # Unchanged (serde, serde_json only)
└── src/
    ├── store.rs         # Lockfile + update_locked, schema fields, validation, Spec Kit parser/sync helpers
    ├── main.rs          # Filters, search, orient, status --compact, batch ops, --id-only, note ack, task import, spec sync
    ├── server.rs        # New REST endpoints & extended request DTOs, using NotebookStore::update_locked
    └── web/
        └── index.html   # waiting_review badge/filter, depends_on display/edit, spec_path link, note Ack button
```

**Structure Decision**: Keep all changes scoped inside `crates/tul-plan/` with no changes to `plugins/tul-plan-rs` required (optional follow-up to display `waiting_review` badge and `spec_path`).

## Data Model Delta (`crates/tul-plan/src/store.rs`)

All new fields use `#[serde(default)]` to preserve full backward compatibility with schema v1 notebooks:

- `TASK_STATUSES`: `&["todo", "in_progress", "blocked", "waiting_review", "done"]`
- `Plan`:
  - `#[serde(default)] pub spec_path: Option<String>`
- `Task`:
  - `#[serde(default)] pub depends_on: Vec<String>`
  - `#[serde(default)] pub commit: String`
- `Note`:
  - `#[serde(default)] pub acked: bool` (deserialized via `Option<bool>` or a small migration helper on load so legacy notes missing `acked` are resolved position-aware: `agent` notes and legacy `human` notes strictly *before* the last `agent` note become `acked: true`, while any legacy `human` note *after* the last `agent` note stays `acked: false` — zero lost unread human notes on upgrade!).
  - `Notebook::add_note` explicitly sets `acked = author != "human"` so every newly created human note starts `acked: false`.

### Locking Strategy (`NotebookStore::update_locked`)

- Lockfile path: `<notebook_path>.lock` (e.g. `.tul-plan/notebook.json.lock`).
- Acquire via `OpenOptions::new().write(true).create_new(true).open(&lock_path)` writing `"{pid} {unix_secs}\n"`.
- On `ErrorKind::AlreadyExists`: check lockfile modified time / age (`> 30s` considered stale -> remove and retry immediately); otherwise sleep with short backoff (`5ms` -> `10ms` -> `25ms` -> `50ms`) up to `5s` total before returning an error naming the lock path.
- Guard struct `FileLockGuard` removes lockfile in `Drop`.
- `update_locked(path, f)` acquires the lock, calls `load_or_default(path)`, executes closure `f(&mut nb)`, and commits via `save_atomic(path, &nb)`.
- **No subprocesses under lock:** resolve `--commit auto` (`git rev-parse --short HEAD`) and read external Markdown files *before* calling `update_locked` so lock hold times stay sub-millisecond.

### Dependency & Deletion Policy

- `validate_task_deps(task_id, deps)`: every dep must exist in `nb.tasks`, cannot equal `task_id`, and BFS/DFS walk over `depends_on` must not reach `task_id` (cycle rejected).
- `delete_task(id)`: removes `id` from any sibling task's `depends_on` list (cleanly preventing dangling refs) and notes cleanup count in stdout.
- `select_next_tasks(nb)`: includes only `todo` / `in_progress` / `blocked` tasks belonging to `active` plans (or unlinked) whose `depends_on` IDs are all `status == "done"`. (`waiting_review` tasks are excluded from `next` and shown separately.)

### Spec Kit Sync Rules

- `task import --plan <P-ID> [--from <path>] [--dry-run]`:
  - Default path: `<repo_root>/<plan.spec_path>/tasks.md`.
  - Parses top-level checklist lines only (`^- \[( |x|X)\] (.*)$`), leaving nested sub-bullets and prose untouched.
  - Extracts optional embedded task ID (`[T-123]` or `T-123:`).
  - Matches existing tasks in the same plan by ID or normalized lowercase title (stripped of backticks/whitespace); creates missing tasks only (`[x]` -> `done`, `[ ]` -> `todo`).
  - With `--dry-run`, prints planned additions/skips without modifying the notebook.
- `spec sync <P-ID> [--dry-run]`:
  - Reads `<spec_path>/tasks.md` and updates only top-level checklist lines matching a task in `<P-ID>` (by embedded `T-*` ID or normalized title), setting `[x]` iff task `status == "done"` and appending `[T-123]` when missing without touching surrounding prose or nested notes.
  - Also updates `**Status**: ...` in `<spec_path>/spec.md` to mirror plan status (`draft` -> `Draft`, `active` -> `Active`, `completed` -> `Completed`, `archived` -> `Archived`).
  - Writes updated files atomically via temp file + rename (skipped under `--dry-run`).
- `spec check [P-ID] [--json]`:
  - Scans the specified plan (or all plans with `spec_path` set) and reports drift between `spec.md` `Status:` vs plan status and `tasks.md` top-level checkboxes vs linked `tul-plan` task statuses.
  - Exits `0` when clean and non-zero when drift exists (suitable for agent close-out checks or CI).

### Recommended SDD Tiering Policy (Post-Approval Doc Follow-Up)

Once Spec 013 ships, update `AGENTS.md` and `.agents/skills/spec-driven-development/SKILL.md` to adopt:
- **Tier 0** (trivial single-file fix / helper script): `tul-plan` task only.
- **Tier 1** (focused feature / ABI change): concise Spec Kit directory + `tul-plan` plan.
- **Tier 2** (architectural refactor / multi-crate migration): full Spec Kit directory + coupling audit + mandatory human review gate (`waiting_review`).
- Orient with `tul-plan orient` and run `tul-plan spec check <P-ID>` before marking a spec-linked plan `completed`.

## REST API Contract Delta (`crates/tul-plan/src/server.rs`)

- Extended DTOs (all new fields optional with `#[serde(default)]`):
  - `CreatePlanReq` / `UpdatePlanReq`: `spec_path: Option<String>`
  - `CreateTaskReq` / `UpdateTaskReq`: `depends_on: Option<Vec<String>>`, `commit: Option<String>`
- New endpoints:
  - `POST /api/notes/:id/ack` -> marks note `acked = true` and returns updated `Note` JSON.
  - `POST /api/tasks/batch-done` -> accepts `{ ids: Vec<String>, verification?: String, note?: String, files?: Vec<String>, commit?: String, complete_plan?: bool, start_next?: bool }`, executes atomically via `update_locked`, returns `{ updated_tasks, started_next, completed_plan }`.
- Existing `GET /api/notebook` continues returning the full `Notebook` JSON (additive fields ignored by old clients).

## Verification Strategy

1. `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test -p tul-plan`
   - Unit tests for filters (`--priority`, `--status open`, `--owner`, `--query`, `--unacked`), `search`, `orient`, batch `task done` atomicity + `--start-next` + `--complete-plan`, `--id-only`, `waiting_review` exclusion, `depends_on` cycle rejection, `note ack` persistence across agent notes, and `task import`/`spec sync` idempotent roundtrip.
   - Multi-thread / multi-process concurrency stress test verifying `NotebookStore::update_locked` loses zero writes.
   - HTTP handler tests for `POST /api/notes/:id/ack` and `POST /api/tasks/batch-done`.
2. `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo run -p tul-lint -- --strict` -> `0 error(s), 0 warning(s)`.
3. Rebuild `./target/debug/tul-plan` and smoke-test `./target/debug/tul-plan orient` against `.tul-plan/notebook.json`.

## Complexity Tracking

No Constitution violations. All additions stay inside `crates/tul-plan` with zero new external dependencies.
