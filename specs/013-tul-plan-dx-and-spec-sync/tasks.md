# Tasks: Spec 013 — `tul-plan` DX, Spec Kit Sync & Concurrency Safety

**Plan**: `P-36` | **Spec**: [spec.md](./spec.md) | **Plan Doc**: [plan.md](./plan.md)

## Wave A — Concurrency Safety & Schema Foundations
- [x] Add cross-process lockfile guard (`FileLockGuard`) and `NotebookStore::update_locked` with retry backoff and stale-lock recovery in `crates/tul-plan/src/store.rs`.
- [x] Extend `store.rs` schema (`TASK_STATUSES += "waiting_review"`, `Plan.spec_path`, `Task.depends_on`, `Task.commit`, `Note.acked`) with backward-compatible `#[serde(default)]` deserialization.
- [x] Implement `depends_on` existence/cycle validation, dangling-ref cleanup on `delete_task`, and dependency-aware `select_next_tasks` (excluding `waiting_review` and unmet deps).
- [x] Add `resolve_git_short_head()` helper for `--commit auto` (called *before* acquiring file lock) and `spec_path` top-level checklist parser/updater helpers (`import_tasks_from_markdown`, `sync_spec_tasks_markdown`, `sync_spec_status_header`, `check_spec_drift`).
- [x] Add position-aware legacy `Note.acked` migration on load (`Option<bool>` -> `acked: true` only for legacy notes strictly before the last `agent` note).

## Wave B — CLI Filtering, Search, `orient` & Batch Ops
- [x] Route all CLI mutations in `crates/tul-plan/src/main.rs` through `NotebookStore::update_locked`.
- [x] Add `--priority`, `--status open`, `--owner`, `--query` to `task list`; `--plan`, `--task`, `--severity`, `--query` to `problem list`; `--plan`, `--task`, `--author`, `--kind`, `--unacked`, `--query` to `note list`.
- [x] Add `tul-plan search <query> [--json]`, `tul-plan orient [--json]`, and `tul-plan status --compact`.
- [x] Support multi-ID `task start <ID...>` and `task done <ID...>` (atomic validation), plus `--start-next`, `--complete-plan`, `--files`, and `--commit <sha|auto>`.
- [x] Add `--id-only` / `-q` flag to `plan add`, `task add`, `problem add`, and `note add`.
- [x] Add `--spec <dir>` on `plan add`/`update` and `--depends-on <csv>` on `task add`/`update`; display `spec_path` file status in `plan show` and `depends_on`/`commit` in `task show`.

## Wave C — Explicit Note Ack & Spec Kit Sync Commands
- [x] Implement `tul-plan note ack <N-ID...>` and update `unread_human_notes` to read `!n.acked && n.author == "human"`.
- [x] Implement `tul-plan task import --plan <P-ID> [--from <path>] [--dry-run]` (idempotent, top-level checklist scoped) and `tul-plan spec sync <P-ID> [--dry-run]` (updates `tasks.md` checkboxes + `spec.md` `Status:` header atomically).
- [x] Implement `tul-plan spec check [P-ID] [--json]` drift detector returning non-zero exit status on `Status:` or checkbox mismatches.

## Wave D — REST API, Web UI & Verification
- [x] Switch `crates/tul-plan/src/server.rs` mutations to `NotebookStore::update_locked`; extend request DTOs for `spec_path`, `depends_on`, `commit`; add `POST /api/notes/:id/ack` and `POST /api/tasks/batch-done`.
- [x] Update `crates/tul-plan/src/web/index.html` to show `waiting_review` status/filter, `depends_on` badges/input, `spec_path` link, and human note `Ack` button (safe `textContent` rendering only).
- [x] Add unit, concurrency stress, HTTP handler, and Spec Kit roundtrip tests in `crates/tul-plan`.
- [x] Verify `cargo test -p tul-plan`, `cargo run -p tul-lint -- --strict`, rebuild `./target/debug/tul-plan`, and smoke-test `./target/debug/tul-plan orient`.
- [x] *(Post-ship doc follow-up)* Update `AGENTS.md` and `.agents/skills/spec-driven-development/SKILL.md` with SDD Tier 0/1/2 policy, `tul-plan orient`, and `tul-plan spec check`.
