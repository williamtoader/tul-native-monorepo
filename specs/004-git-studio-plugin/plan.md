# Technical Plan: Git Studio WASM Plugin (`git-studio-rs`)

**Spec**: [spec.md](file:///Users/madnerd/tul-rust/specs/004-git-studio-plugin/spec.md) | **Tasks**: [tasks.md](file:///Users/madnerd/tul-rust/specs/004-git-studio-plugin/tasks.md) | **Linked Plan**: `P-26`

---

## Constitution Check

| Article | Gate | Status |
|---|---|---|
| **I. 120fps Main-Thread Sanctity** | Subprocesses run via `host::tools::spawn` + async `poll_tick()` draining `PollChunk::Data` without blocking the GPUI UI thread; `PluginManager` uses per-plugin `Arc<Mutex<WasmPluginInstance>>` + shared `wasmi::Engine` | PASS |
| **II. Capability-Sandboxed Extensibility** | Explicit `plugin.toml` permissions (`panels`, `menus`, `storage`, `workspace_read`, `editor_decorate`, `tool_runners = ["git"]`); no direct FS/process access outside host ABI | PASS |
| **III. Inspectable & Testable** | All UI controls emit stable `UiNode` IDs (`tab-changes`, `git-stage-all`, `diff:<path>`, `commit:<hash>`, etc.) rendered by `PluginPanel` and inspectable via `tul-ctl`; unit tests gap tracked in `tasks.md` | PASS (Gap tracked) |
| **IV. Spec-First & Unified Tracking** | Brown-field spec documented in `specs/004-git-studio-plugin/` and linked to `P-26` (`T-100`, `T-108`, `T-112`, `T-114`–`T-116`, `B-8`) | PASS |
| **V. GPUI UI & Resource Invariants** | `PluginPanel` and `FileEditorPanel` host diff views uphold `flex_1 + min_h_0 + overflow_hidden`, `.flex_none()` scroll items, and `Drop -> did_close()` | PASS |
| **VI. Verification Before Completion** | Offline WASM build (`cargo build --offline --manifest-path plugins/git-studio-rs/Cargo.toml --target wasm32-unknown-unknown --release`), `cargo test -p tul-studio --lib`, and `tul-ctl reload-plugin` | PASS |

---

## Architecture & Data Flow

```
+-------------------------------------------------------------------+
|  plugins/git-studio-rs (wasm32-unknown-unknown guest)             |
|                                                                   |
|  GitStudioPlugin                                                  |
|   ├── Tab::Changes / Tab::History / Tab::Branches  -> UiNode tree |
|   ├── queue: VecDeque<(Vec<String>, GitOp)>                       |
|   ├── running: Option<RunningGit> (ticks / max_ticks watchdog)    |
|   └── parsers: parse_status, parse_log, parse_branches,           |
|                parse_stashes, parse_commit_files,                 |
|                parse_diff_decorations, parse_blame_decorations    |
+---------------------------------+---------------------------------+
                                  | tul-plugin-sdk host ABI
                                  v
+-------------------------------------------------------------------+
|  crates/tul-plugin-host                                           |
|   ├── ToolProcessManager::spawn("git", args, workspace_root)      |
|   │     └── chunked PollChunk::{Data, Pending, Eof}               |
|   ├── EditorLayerRegistry ("git-diff", "git-blame")               |
|   └── host::editor::{open_file, open_virtual_doc, set_layer}      |
+---------------------------------+---------------------------------+
                                  |
                                  v
+-------------------------------------------------------------------+
|  crates/tul-studio                                                |
|   ├── PluginPanel ("git-studio")  <-> UiEvent::Click/Input*       |
|   └── FileEditorPanel             <-> diff_engine::parse_unified_diff
|         ├── Unified & Split diff views + collapsed unchanged runs |
|         ├── Tree-sitter SyntaxHighlighter + LSP hover/Cmd+Click   |
|         └── Blame gutter column ("git-blame" layer)               |
+-------------------------------------------------------------------+
```

### Queue & Polling Lifecycle
1. `init()`, `on_event()`, or `on_command()` enqueues `(args, GitOp)` into `self.queue` and calls `pump_queue()`.
2. `pump_queue()` pops one item at a time when `self.running.is_none()`, spawns `git` in `ctx.workspace_root`, and sets `max_ticks` (`400` for `fetch`/`pull`/`push`, `120` otherwise).
3. Each host tick calls `poll_tick()`, looping on `cur.handle.poll_read()` to append all available `PollChunk::Data` bytes into `cur.buf`.
4. On `PollChunk::Eof`, `GitOp` routes `cur.buf` to status/log/branch/stash/commit-file parsers, `open_virtual_doc` (`.diff`), `set_layer` (`"git-diff"` / `"git-blame"`), or `Mutate*` error checks + refresh, then calls `pump_queue()`.

---

## Exact File Scope

- `plugins/git-studio-rs/plugin.toml` — Plugin identity, permissions, `"git-studio"` panel, and `Tools` menu commands.
- `plugins/git-studio-rs/Cargo.toml` — Standalone out-of-workspace crate (`cdylib`, `rlib`, `tul-plugin-sdk`, `serde`, `serde_json`).
- `plugins/git-studio-rs/src/lib.rs` — `GitStudioPlugin`, `GitOp` queue/watchdog, Git output parsers, decoration generators, and `UiNode` renderer.
- `plugins/git-studio-rs/plugin.wasm` — Built release WASM artifact loaded by `PluginManager`.
- `crates/tul-studio/src/studio/diff_engine.rs` — `parse_unified_diff`, `UnchangedRegion` folding, `SplitDiffRow` pairing, identifier/symbol extraction.
- `crates/tul-studio/src/studio/panels/file_editor.rs` — Diff toolbar (`Open File`, `Unified`/`Split`, `↑ Prev`/`↓ Next`, `Show/Hide Unchanged`), collapsed unchanged bars, syntax highlighting, LSP hover/definition, and blame gutter column.

---

## Build & Hot-Reload Workflow

1. **Build WASM offline inside sandbox**:
   ```sh
   DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo build --offline --manifest-path plugins/git-studio-rs/Cargo.toml --target wasm32-unknown-unknown --release && cp plugins/git-studio-rs/target/wasm32-unknown-unknown/release/git_studio_rs.wasm plugins/git-studio-rs/plugin.wasm
   ```
2. **Hot-reload into running TulStudio** (no restart needed when only `plugin.wasm` changes):
   ```sh
   ./target/debug/tul-ctl reload-plugin --name studio git-studio-rs
   ```
3. **Host verification** (when `diff_engine.rs` or `file_editor.rs` changes):
   ```sh
   DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test -p tul-studio --lib
   ```
