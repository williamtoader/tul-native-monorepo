# Feature Specification: tul-native Platform & TulStudio IDE (Brown-Field Baseline)

**Feature Branch**: `main` (Brown-Field Baseline)  
**Created**: 2026-12-16  
**Status**: Active Baseline  
**Linked Plans**: `P-10`, `P-26` (22 completed plans `P-1`..`P-25`, `P-27`)

---

## Overview & Brown-Field Context

`tul-native` is a GPU-accelerated, 120fps native desktop platform and enterprise IDE workbench (`tul-studio`) built in Rust on `gpui-kit` (`0.12.0`). It comprises **17 workspace crates** and **5 out-of-workspace WASM plugins**, combining a capability-sandboxed WASM plugin host (`wasmi`), a zero-GUI DevTools introspection/automation bus (`libdevtuls` + `tul-ctl` + `tul-mcp`), native DAP debugging, multi-LSP language intelligence, an integrated POSIX PTY terminal, and a unified planning notebook (`tul-plan`).

---

## User Scenarios & Testing

### User Story 1 — Core IDE Workbench & Multi-Language Editor (Priority: P0)
As a software engineer, I want a responsive 120fps code editor with syntax highlighting, multi-LSP intelligence, and inline annotations so I can read, edit, and refactor code across Rust, Go, TypeScript, and Python.

**Acceptance Scenarios**:
1. **Given** a source file is opened in `FileEditorPanel`, **When** the language is supported by a built-in or plugin LSP, **Then** `LspManager::did_open` starts/notifies the server and `Drop` pairs with `did_close`.
2. **Given** the cursor is on a symbol, **When** I trigger **Fixes** (`textDocument/codeAction`), **Rename** (`textDocument/rename`), or **Refs** (`textDocument/references`), **Then** the editor executes the RPC off the UI thread and applies `WorkspaceEdit`s or jumps to references.
3. **Given** a plugin publishes `InlineText` or `VirtualBlock` decorations, **When** I view the file, **Then** caret-line inline notes and virtual block cards render cleanly above the status bar.

### User Story 2 — intuitive Search Everywhere (Priority: P0)
As a developer, I want a single keyboard-driven palette (`Cmd+Shift+P`) to search files, symbols, directory-scoped text, built-in actions, run configurations, and plugin commands.

**Acceptance Scenarios**:
1. **Given** a large workspace, **When** `ProjectSearchIndex` runs its two-phase parallel scan, **Then** files and extracted symbols are indexed without blocking the UI thread.
2. **Given** the Command Palette is open, **When** I type a query or switch scopes with `Tab`/`Shift+Tab`, **Then** matching files, symbols, text hits, run configs, and plugin `[[menus]]` commands appear with a live preview pane and scroll isolation.

### User Story 3 — Git Studio & Rich Diff Viewer (Priority: P1)
As a developer, I want integrated Git staging, committing, branching, stashing, conflict resolution, and an enterpise-style diff viewer with syntax highlighting and LSP navigation.

**Acceptance Scenarios**:
1. **Given** `plugins/git-studio-rs` is loaded, **When** I stage, unstage, commit, stash, merge, or resolve conflicts, **Then** `ToolProcessManager::poll_read` streams chunked output (>512KB safe), watchdog timeouts prevent hangs, and >500-file `Stage All` prompts for confirmation.
2. **Given** a `.diff` or `.patch` tab is open, **When** I toggle **Unified** or **Split** mode, **Then** tree-sitter syntax highlighting renders per side, hovering an identifier shows debounced LSP docs + diagnostics, and `Cmd+Click` jumps to the symbol's definition.
3. **Given** I invoke **Toggle Git Blame** (`git_studio.toggle_blame`) from the Command Palette, **When** `git blame` completes, **Then** a `116px` blame author column renders directly before the line numbers in `FileEditorPanel` in scroll lockstep.

### User Story 4 — Integrated GPU PTY Terminal & Run/Debug Configurations (Priority: P1)
As a developer, I want an integrated PTY terminal and enterpise-style run/debug configurations (including 1-click native WASM plugin debugging in an isolated Sandbox IDE).

**Acceptance Scenarios**:
1. **Given** a terminal tab is open, **When** I run `vim` or alt-screen TUI apps, **Then** SGR mouse/scroll escape codes are forwarded and `Cmd+C`/`Cmd+A` text selection works.
2. **Given** `.tulstudio/run-configs.json`, **When** I launch a `DebugPlugin` or compound configuration, **Then** `tul-studio` can debug native Rust/Go plugin builds via `lldb-dap` / `dlv dap` against an isolated Sandbox IDE host (identified by a red bottom status bar).

### User Story 5 — Capability-Sandboxed WASM Plugin Platform (Priority: P1)
As a platform engineer, I want plugins to run in fuel-metered `wasmi` sandboxes with hot-reload and strict capability permissions so untrusted or buggy plugins cannot crash or freeze the IDE.

**Acceptance Scenarios**:
1. **Given** multiple plugins are loaded, **When** one plugin runs a heavy `poll_tick`, **Then** `PluginManager`'s shared `wasmi::Engine` and per-plugin `Arc<Mutex<WasmPluginInstance>>` ensure other plugins and the UI thread do not stall.
2. **Given** a `.wasm` plugin is rebuilt, **When** I run `tul-ctl reload-plugin`, **Then** the plugin hot-reloads in place while preserving KV/settings state.

### User Story 6 — DevTools Introspection, E2E Testing & Unified Planning (Priority: P1)
As an engineer or AI agent, I want `libdevtuls`, `tul-ctl`, `tul-mcp`, `tul-lint`, and `tul-plan` so every UI state is inspectable, testable via TypeScript E2E suites, and tracked in a unified notebook.

---

## Requirements

### Functional Requirements
- **FR-001**: `tul-studio` MUST render a multi-panel dockable IDE workspace (`WorkspaceModel`) with File Explorer, Editor, Diff Viewer, Terminal, Debugger, Settings, Command Palette, and Plugin Panels.
- **FR-002**: `LspManager` MUST support dynamic `language_id` slots, `did_open`/`did_change`/`did_save`/`did_close`, `hover`, `definition`, `complete`, `code_actions`, `rename`, `references`, and `inlay_hints`.
- **FR-003**: `FileEditorPanel` MUST support Unified and Split diff views with `SyntaxHighlighter`, debounced LSP hover popovers, `Cmd+Click` go-to-definition, and a toggleable Git Blame gutter column.
- **FR-004**: `PluginManager` MUST enforce `PluginManifest` permissions, `is_secret_path` denylist, `McpEnvVar` stripping, and fuel-metered execution.
- **FR-005**: `ToolProcessManager::poll_read` MUST drain subprocess output in `max_bytes` chunks without dropping data exceeding the 512KB guest buffer.
- **FR-006**: `CommandPaletteView` MUST expose built-in `CommandSpec`s, `RunConfig`s, `ProjectSearchIndex` results, and plugin `[[menus]]` commands (`plugin_on_command`).

### Non-Functional Requirements
- **NFR-001 (120fps Responsiveness)**: UI-thread `plugin_manager` access MUST use `try_lock()` or background snapshots; WASM execution MUST run on `cx.background_executor()`.
- **NFR-002 (Security)**: No bearer tokens in CLI `argv`, bounded DAP/LSP `Content-Length` headers, and path-traversal validation in `PluginManifest::validate`.
- **NFR-003 (CI Quality)**: `tul-lint --strict`, `tul-core`/`tul-dap`/`tul-ctl`/`tul-plan`/`tul-lint`/`tul-plugin-host` tests, `git-studio-rs` WASM build, and macOS GPUI tests MUST pass in CI.

---

## Edge Cases & Known Brown-Field Gaps
- **Edge Cases**: Large `git status` (>512KB / >15k files) handled via chunked `poll_read`, `2000`-entry parse cap, auto-collapsed directories, and `>500`-file stage confirmation; external `.diff` temp files skipped by `git diff`/`git blame`.
- **Known Gaps (Tracked in `P-10` & `P-26`)**:
  - `T-42`: Workspace Find & Replace with live diff preview & Document Symbol Outline.
  - `T-101`: Split editor groups (vertical/horizontal), sticky scroll & minimap.
  - `T-102`: Persistent Tree-sitter + SQLite symbol & cross-file reference index.
  - `T-44`: Headless remote/DevContainer backend split.
