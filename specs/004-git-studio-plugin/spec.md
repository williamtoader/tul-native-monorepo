# Feature Specification: Git Studio WASM Plugin (`git-studio-rs`)

**Feature Branch**: `main` (Brown-Field Baseline)  
**Created**: 2026-12-16  
**Status**: Active Baseline  
**Linked Plan / Tasks**: `P-26` (`T-100`, `T-108`, `T-112`, `T-114`, `T-115`, `T-116`, `B-8`)  
**Input**: User request: "inspect how git plugin works and build spec for it"

---

## Overview & Plugin Manifest Contract

`git-studio-rs` is an out-of-workspace Rust WASM plugin (`plugins/git-studio-rs/src/lib.rs`, compiled to `plugins/git-studio-rs/plugin.wasm` using `tul-plugin-sdk`) that provides native Git source control inside TulStudio without blocking the 120fps GPUI UI thread.

### Manifest (`plugins/git-studio-rs/plugin.toml`)
- **Plugin ID / Name / Version**: `git-studio-rs` / `"Git Studio"` / `0.1.0`
- **Declared Permissions**:
  - `panels = true`
  - `menus = true`
  - `storage = true`
  - `workspace_read = true`
  - `editor_decorate = true`
  - `tool_runners = ["git"]`
- **Registered Panel**: `id = "git-studio"`, `title = "Git"`, `default_stack = "left"`, `closeable = true`
- **Registered Menus / Commands**:
  - `Tools -> Open Git Studio` (`git_studio.open`)
  - `Tools -> Toggle Git Blame` (`git_studio.toggle_blame`)

---

## User Scenarios & Testing *(mandatory)*

### User Story 1 — Working Tree Changes, Staging, Committing & Conflict Resolution (`Tab::Changes`) (Priority: P0)

As a developer, I want to view staged, unstaged, and conflicted files grouped by directory, filter paths, stage/unstage/discard changes, resolve merge conflicts, and commit directly from the Git panel.

**Why this priority**: Core daily source-control workflow for any IDE.

**Independent Test**: Modify, add, or conflict files in a Git repository; open the `Git` panel (`Changes` tab), filter paths, toggle directory nodes, stage/unstage individual files or `Stage All`, and commit via `git-commit-input`.

**Acceptance Scenarios**:

1. **Given** modified/untracked files exist in the workspace, **When** `GitStudioPlugin` initializes or refreshes (`git status --porcelain=v1 -b`), **Then** `Staged` and `Changes` sections display directory-grouped collapsibles with status badges (`M`, `A`, `D`, `??`, etc.), branch pill, and `open:<path>`, `diff:<path>`, `stage:<path>`, `unstage:<path>`, and `discard:<path>` actions.
2. **Given** more than 500 unstaged changes exist, **When** the user clicks `Stage All` (`git-stage-all`), **Then** an inline confirmation card (`git-confirm-stage-all` / `git-cancel-stage-all`) warns to check `.gitignore` before running `git add -A`.
3. **Given** merge conflicts (`UU`, `AA`, `DD`, or `U` in either column) exist, **When** the `Conflicts` section renders (up to 20 entries), **Then** `Ours` (`git checkout --ours`), `Theirs` (`git checkout --theirs`), and `Resolved` (`git add`) buttons resolve and stage each conflicted path.
4. **Given** a commit message is entered in `git-commit-input` and submitted, **When** `InputSubmit` fires with non-empty text, **Then** the plugin clears the input, runs `git commit -m <msg>`, and triggers `refresh_all()`.

---

### User Story 2 — Rich Full-Context Diff Viewer Integration (Priority: P1)

As a developer, I want to inspect file diffs from either the `Changes` or `History` tab in TulStudio's built-in Unified/Split diff viewer with syntax highlighting, LSP navigation, and collapsible unchanged lines.

**Why this priority**: Reviewing exact code changes is essential before staging, committing, or auditing history.

**Independent Test**: Click `Diff` on a modified file in `Changes` or on a changed file inside an expanded commit in `History`; verify `<fname>.diff` opens in `FileEditorPanel` with unchanged lines collapsed and `Show Unchanged` / `Unified` / `Split` / `↑ Prev` / `↓ Next` controls active.

**Acceptance Scenarios**:

1. **Given** a modified working-tree file, **When** the user clicks `diff:<path>`, **Then** the plugin runs `git --no-optional-locks diff -U99999 -- <path>` and opens `<fname>.diff` via `host::editor::open_virtual_doc`.
2. **Given** a single-file `-U99999` diff opens in `FileEditorPanel`, **When** `parse_unified_diff` parses it, **Then** contiguous unchanged runs are folded into `UnchangedRegion`s (keeping 3 context lines around edits, collapsed by default behind `↕ N unchanged lines (lines A–B)` bars) and redundant single-file `@@` hunk headers are omitted.
3. **Given** the diff view is open, **When** the user clicks `Show Unchanged` / `Hide Unchanged` or an individual collapsed bar, toggles `Unified` / `Split`, hovers an identifier, or `Cmd+Click`s a symbol, **Then** the view updates immediately with tree-sitter syntax highlighting and LSP hover/definition support.

---

### User Story 3 — Expandable Commit History (`Tab::History`) (Priority: P1)

As a developer, I want to browse recent commits, expand any commit to lazily view its changed files, and open either the full commit patch or a single file's diff from that commit.

**Why this priority**: Provides lightweight repository history inspection without crowding the initial panel render.

**Independent Test**: Switch to `History`, click a commit collapsible (`commit:<hash>`), verify changed files load lazily via `git diff-tree`, and click `Full Diff` or a file's `Diff` button.

**Acceptance Scenarios**:

1. **Given** the `History` tab is active, **When** `git log -n 25 --pretty=format:%h\t%an\t%ar\t%s` completes, **Then** up to 25 commits render as collapsed `UiNode::Collapsible` items (`<hash> · <subject> (<when>)`).
2. **Given** a commit collapsible is clicked for the first time, **When** `commit:<hash>` toggles open, **Then** the plugin lazily enqueues `git --no-optional-locks diff-tree --no-commit-id --name-status -r --root <hash>` and caches up to 500 parsed `(status, path)` entries (rendering up to 60 rows plus an overflow notice).
3. **Given** an expanded commit, **When** the user clicks `Full Diff` (`show-commit:<hash>`) or a file's `Diff` (`commit-file-diff:<hash>:<path>`), **Then** `git show --stat -p <hash>` opens `commit-<hash>.diff`, or `git show -U99999 <hash> -- <path>` opens `<fname>.diff` showing that commit's changes.

---

### User Story 4 — Branches, Remote Sync & Stashes (`Tab::Branches` & Toolbar) (Priority: P1)

As a developer, I want to fetch, pull, push, create/checkout/merge/delete branches, and create/pop/drop stashes from the Git panel.

**Why this priority**: Completes day-to-day branching and remote synchronization workflows.

**Independent Test**: Switch to `Branches`, create a branch via `git-new-branch`, switch between branches, stash working changes (`Stash Push`), and pop or drop a stash entry.

**Acceptance Scenarios**:

1. **Given** the toolbar is visible across all tabs, **When** the user clicks `Fetch`, `Pull`, `Push`, or `↻` (`git-refresh`), **Then** remote operations run with a 400-tick watchdog timeout and refresh all state on completion, while `↻` kills any running `git` process, clears `last_error`, and re-runs `refresh_all()`.
2. **Given** the `Branches` tab is active, **When** `git branch` and `git stash list` complete, **Then** up to 40 branches render (current badged `"current"`, others with `Checkout`, `Merge`, `Delete`) alongside up to 20 stashes (`Pop`, `Drop`).
3. **Given** a branch name is submitted in `git-new-branch`, **When** `InputSubmit` fires, **Then** the plugin runs `git checkout -b <name>` and refreshes all state.

---

### User Story 5 — Live Editor Decorations: Gutter Diff Bars & Toggleable Git Blame (Priority: P1)

As a developer, I want live gutter diff bars/line highlights on the active workspace file and a toggleable inline Git Blame mode from the Command Palette.

**Why this priority**: Surfaces Git context directly inside the code editor while coding.

**Independent Test**: Open a modified tracked Rust file in `FileEditorPanel`, verify `"git-diff"` decorations appear; run `git_studio.toggle_blame` via Command Palette and verify `"git-blame"` `InlineText` decorations and the `FileEditorPanel` blame gutter appear and clear on toggle-off.

**Acceptance Scenarios**:

1. **Given** an active file inside `ctx.workspace_root` on `refresh_all()`, **When** `git --no-optional-locks diff -U0 -- <file>` completes, **Then** `parse_diff_decorations` emits `GutterBar` and `LineHighlight` (`added`, `modified`, `deleted`, capped at 200 lines per hunk) to `host::editor::set_layer(file, "git-diff", decs)`.
2. **Given** the user invokes `git_studio.toggle_blame`, **When** blame is enabled on an active file, **Then** `git --no-optional-locks blame --porcelain -L 1,500 -- <file>` parses `author · summary` into `EditorDecoration::InlineText` on layer `"git-blame"`; toggling off clears `"git-blame"` on both the current and previously blamed file.

---

## Execution Model & Edge Cases

- **Sequential Command Queue**: `GitStudioPlugin` maintains a single-flight `VecDeque<(Vec<String>, GitOp)>` (`queue`) and `Option<RunningGit>` (`running`), spawning `git` in `workspace_root` via `host::tools::spawn` and draining stdout/stderr asynchronously across `poll_tick()`.
- **Chunked Non-Blocking I/O (`B-8`)**: `ToolHandle::poll_read()` loops over `PollChunk::Data` chunks until `Pending` or `Eof`, ensuring outputs larger than the 512KB guest IPC buffer (e.g., large `git status` or `-U99999` diffs) are never dropped or stuck.
- **Watchdog Timeouts**: Each `RunningGit` tracks `ticks` against `max_ticks` (`400` for `fetch`/`pull`/`push`, `120` for local commands), killing stalled subprocesses and surfacing `"git <cmd> timed out"` in `last_error`.
- **Large Working Trees**: `parse_status` caps parsed entries at `MAX_PARSED_CHANGES = 2000` (tracking overflow in `truncated_changes`); `render_tree_section` caps directories at `MAX_DIRS = 25`, open rows at `MAX_OPEN_ROWS = 120` (25 per directory), and auto-collapses directory nodes when total files exceed `30` (unless filtered).
- **Lock Avoidance & Non-Repo / Virtual Files**: Read-only commands pass `--no-optional-locks`; `refresh_all` skips `ActiveDiff`/`ActiveBlame` if `active_file` is outside `ctx.workspace_root` (preventing errors on virtual `.diff` tabs).
- **Empty Diffs**: If `diff:` returns empty output, the plugin opens a virtual doc containing `"No diff for <path>\n"`.

---

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001 (Manifest & Sandbox)**: `git-studio-rs` MUST declare `panels`, `menus`, `storage`, `workspace_read`, `editor_decorate`, and `tool_runners = ["git"]` in `plugin.toml` and execute solely through `tul-plugin-sdk` host APIs.
- **FR-002 (Non-Blocking Git Runner)**: All `git` invocations MUST run asynchronously via `host::tools::spawn` + `poll_tick()`, draining `PollChunk::Data` chunks without size truncation and enforcing per-command tick watchdogs.
- **FR-003 (Changes & Conflicts UI)**: `Tab::Changes` MUST support commit input, stash push, stage/unstage all (with `>500`-file confirmation), path filtering, conflict resolution (`Ours`/`Theirs`/`Resolved`), and directory-grouped file actions (`open`, `diff`, `stage`, `unstage`, `discard`).
- **FR-004 (Full-Context Single-File Diffs)**: Single-file diffs (`diff:<path>` and `commit-file-diff:<hash>:<path>`) MUST pass `-U99999` and open virtual `.diff` documents in `FileEditorPanel`; multi-file `show-commit:<hash>` MUST use `git show --stat -p <hash>`.
- **FR-005 (Lazy Commit History)**: `Tab::History` MUST display the latest 25 commits and lazily fetch `git diff-tree` changed files only when a commit row is expanded.
- **FR-006 (Branches & Stashes)**: `Tab::Branches` MUST support branch creation, checkout, merge, deletion, and stash push/pop/drop alongside toolbar `Fetch`/`Pull`/`Push`/`Refresh`.
- **FR-007 (Editor Layers)**: The plugin MUST publish `"git-diff"` (`GutterBar` + `LineHighlight`) and toggleable `"git-blame"` (`InlineText`) editor layers via `host::editor::set_layer`.
- **FR-008 (Error Visibility & Status Bar)**: Git failures (`fatal:` / `error:` lines, timeouts, spawn/read errors) MUST surface in an error card (`last_error`), while the status bar displays branch, ahead/behind counts, total changed files, and live command activity (`Running git <cmd>...` vs `Ready`).

### Non-Functional Requirements

- **NFR-001 (120fps Main-Thread Sanctity)**: Zero blocking waits inside `init`, `on_event`, `on_command`, or `render`; subprocess reads are strictly polled per tick.
- **NFR-002 (Render Caps)**: Tree rendering MUST remain bounded (`MAX_DIRS = 25`, `MAX_OPEN_ROWS = 120`, 25 commits, 40 branches, 20 stashes, 60 commit files) to keep `UiNode` serialization fast.
- **NFR-003 (Offline Reproducible WASM Build)**: `plugins/git-studio-rs` MUST build offline via `cargo build --offline --manifest-path plugins/git-studio-rs/Cargo.toml --target wasm32-unknown-unknown --release` and hot-reload via `tul-ctl reload-plugin`.

---

## Key Entities

- **`GitStudioPlugin`**: Root plugin state holding `tab`, `branch`, `ahead_behind`, `changes`, `commits`, `branches`, `stashes`, `commit_files`, UI toggle/input state, and the `queue`/`running` Git executor.
- **`FileChange`**: `{ index_status: char, work_status: char, path: String }` with `is_conflict()`, `is_staged()`, `is_unstaged()`, and `badge()`.
- **`CommitInfo` / `BranchInfo`**: Parsed metadata for `Tab::History` and `Tab::Branches`.
- **`GitOp` & `RunningGit`**: Typed operation tags routing `PollChunk::Eof` stdout buffers to parsers, editor virtual docs, or editor decoration layers.

---

## Known Brown-Field Gaps (Verified from Source Inspection)

1. **Staged-Only File Diffs**: Clicking `Diff` (`diff:<path>`) on a staged-only change runs `git diff -U99999 -- <path>` without `--cached`, resulting in `"No diff for <path>"` when there are no unstaged modifications.
2. **Untracked File Diff Preview**: Untracked (`??`) files produce empty output from `git diff`; no fallback preview (e.g., `git diff --no-index /dev/null <path>` or opening file contents) exists yet.
3. **Missing Plugin Unit Tests**: `plugins/git-studio-rs/src/lib.rs` currently has no `#[cfg(test)]` unit tests covering `parse_status`, `parse_log`, `parse_branches`, `parse_stashes`, `parse_commit_files`, `parse_hunk_header`, `parse_diff_decorations`, or `parse_blame_decorations`.
4. **Fixed Pagination / Line Caps**: `git log -n 25` has no "Load More" pagination, and `git blame -L 1,500` stops blaming after line 500 on large files.
5. **Unconfirmed Destructive Actions**: `discard:` (`git checkout -- <path>`), `delete-branch:` (`git branch -d`), and `stash-drop:` (`git stash drop`) execute immediately on click without an inline confirmation step (unlike `>500`-file `Stage All`).
