# Feature Specification: P-26 P1 IDE Wave (Shortcuts, Chrome, History, Theming, Rust Plugin & ACP)

**Feature Branch**: `010-p26-p1-ide-wave`  
**Created**: 2026-12-23  
**Status**: Draft  
**Plan Tracking**: `tul-plan` **P-26** (`T-156`, `T-157`, `T-158`, `T-159`, `T-160`, `T-161`, `T-163`, `T-164`, `T-165`, `T-166`, `T-168`, `T-169`, `T-170`, `T-171`)  
**Companion Spec**: [`specs/011-decouple-tul-framework-plugin/`](../011-decouple-tul-framework-plugin/spec.md) (`T-162`)  
**Input**: User request: *"iplemement the open p1 tickets in p26"* + *"also draft a spec before you implement"*

---

## Problem Statement & Multi-Perspective Framing

With `P-26` already at 36/53 completed tasks (including Editor Plugin API v2, Git Studio, Diff Viewer syntax/LSP, and UI polish), 14 open P1 implementation tickets remain alongside one P1 architecture spec (`T-162`, authored separately as `specs/011-decouple-tul-framework-plugin/`). Together, these 14 tickets close daily-driver editing regressions, chrome/layout bugs, plugin lifecycle management gaps, code navigation/recovery workflows, advanced theming + tooling, Rust plugin modularization, and ACP Chat usability issues.

### Multi-Perspective Summary

- **Business Analyst**: Every ticket directly unblocks daily-driver IDE adoption—broken `Cmd+S`, single-line-only `Cmd+/`, missing `Cmd+D`, slow workspace text search via `Cmd+Shift+F`, no plugin disable toggle, no persistent file history, flat syntax/editor theming, and ACP links kicking users out to an external IDE erode trust and retention.
- **UX Designer**: Shortcuts behave consistently with macOS IDE muscle memory (`Cmd+S`, `Cmd+/` multiline, `Cmd+D`, `Cmd+Shift+F` text palette); right-edge vertical tabs face inward toward the workspace; wizard badges never clip; Find References becomes a collapsible file→occurrence tree in the center-bottom dock; Local History offers visual diff & safe one-click restore; Theme Designer previews colors live with WCAG contrast feedback; ACP Chat auto-approve is explicit, reversible, and visibly signaled.
- **Senior Engineer**: Keep host logic minimal, async, and theme-agnostic; reuse existing `diff_engine`, `compute_diff_syntax_highlights`, `PluginManager`, `TextView::markdown::on_link_click`, and `go-lang-rs` plugin conventions; maintain strict backward compatibility on `StudioSettings` and `ThemeContribution` via `#[serde(default)]`; honor all 6 Constitution articles (`120fps`, capability sandboxing, `.id(...).test_support()`, spec-first, GPUI overlay/flex invariants, verification).

---

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Core Editor Shortcuts, Focus Reliability & Text Search Palette (Priority: P1)

As a developer editing code in `TulStudio`, I want `Cmd+S` to always save the focused editor, `Cmd+/` to toggle line comments across multiline selections, `Cmd+D` to duplicate the current line or selection, and `Cmd+Shift+F` to open the Command Palette directly in text search mode so my core editing flow never drops keystrokes or interrupts focus.

**Tickets**: `T-158`, `T-161`, `T-171`, `T-166`

**Why this priority**: P1 — Save, comment, duplicate, and find-text are the highest-frequency daily editing actions in any IDE.

**Independent Test**: Open a multi-line file in `FileEditorPanel`, type edits and press `Cmd+S` (verify disk write & dirty dot cleared even when focus switched between split/tabbed editors without going through `open_file_in_workspace`); select 3 lines and press `Cmd+/` twice (comment then uncomment cleanly); press `Cmd+D` with caret only and with a partial selection; press `Cmd+Shift+F` and confirm Command Palette opens immediately in `SearchScope::Text` with input focused.

**Acceptance Scenarios**:

1. **Given** a `FileEditorPanel` has keyboard focus (including after clicking directly into the editor, switching tabs, or opening via non-primary path), **When** the user presses `Cmd+S` (`SaveActiveFile`), **Then** the focused buffer writes atomically to disk, clears its dirty dot and `StudioState::dirty_files` entry, sends `lsp_manager.did_save`, and reindexes the file for search.
2. **Given** multiple `FileEditorPanel` tabs exist and the user focuses one via `InputEvent::Focus` or activates its tab, **When** `StudioState::active_file_path` is queried or `Cmd+S` / `RevertActiveFile` is invoked, **Then** the focused/target editor (`is_target_editor(...)`) handles the request, and `gpui-kit` `BaseKeybindings` in `"Input"` context never swallow `secondary-s`.
3. **Given** a multiline selection spanning lines `start..=end` (excluding `end` when the selection ends at column `0` with `end > start`), **When** the user presses `Cmd+/` (`ToggleLineComment`), **Then**:
   - If every non-blank line in the range begins (after leading whitespace) with the language's comment prefix (`// `, `# `, or `-- `), all non-blank lines are uncommented (accepting either `"prefix "` or trimmed `"prefix"`).
   - Otherwise, all non-blank lines are commented at the minimum common leading indentation column.
   - Blank lines are skipped when deciding toggle direction; selection stays covering the affected lines and editor focus is retained.
4. **Given** an active editor inside `"Input && mode == editor"`, **When** the user presses `Cmd+D` (`DuplicateLineOrSelection`), **Then**:
   - With an empty selection (caret only), the current line is duplicated immediately below and the caret moves to the same column on the duplicated line.
   - With a non-empty selection, the exact selected text is inserted immediately after the selection end and the newly inserted duplicate becomes selected.
5. **Given** any panel is focused, **When** the user presses `Cmd+Shift+F` (`FindInWorkspace`), **Then** `CommandPaletteView` opens immediately in `SearchScope::Text` with its input focused and ready for typing, while `ReplaceInWorkspace` continues to open the `search_replace` panel for batch replace workflows.

---

### User Story 2 - Workspace Chrome Orientation, Dialog Layout & Plugin Enable/Disable Switches (Priority: P1)

As a `TulStudio` user managing docks, run configurations, and WASM plugins, I want vertical tabs on the right dock to read cleanly facing inward toward the workspace, wizard `"Selected"` badges to fit inside their cards without clipping, and Settings → Plugins to expose live on/off switches for every discovered plugin.

**Tickets**: `T-160`, `T-163`, `T-156`

**Why this priority**: P1 — Fixes visible layout defects and enables safe runtime management of plugins (prerequisite for cleanly toggling `rust-lang-rs` in `T-164`).

**Independent Test**: Collapse/inspect both left and right vertical dock tab strips (verify left rotates `-90°`, right rotates `+90°`); open Settings → Debugger → Add Run Configuration Wizard and click through runner types (verify `"Selected"` badge stays inside card border even on narrow/long labels); open Settings → Plugins, toggle a plugin off, confirm its panels/menus/layers unload and survive app restart, then toggle it back on and confirm live reload.

**Acceptance Scenarios**:

1. **Given** a stack with `TabPosition::Left`, **When** its vertical tab SVG label renders, **Then** the SVG uses `rotate(-90 {cx} {cy})` (text reads bottom-to-top, baseline facing inward/right toward the workspace).
2. **Given** a stack with `TabPosition::Right`, **When** its vertical tab SVG label renders, **Then** the SVG uses `rotate(90 {cx} {cy})` (text reads top-to-bottom, baseline facing inward/left toward the workspace), and the SVG cache key distinguishes `TabPosition::Left` vs `TabPosition::Right` so cached SVGs never render with the wrong orientation.
3. **Given** the Run Configuration Wizard Step 0 runner-type card grid in `settings.rs`, **When** any card is selected, **Then** the card uses `.overflow_hidden()`, the header row uses `.w_full().min_w_0().gap(px(6.0))`, the runner label truncates gracefully (`.flex_1().min_w_0().truncate()`), and the `Tag::info().outline().child("Selected")` badge uses `.flex_none()` and never clips outside its parent card.
4. **Given** discovered plugins in `./plugins/` (or `TUL_PLUGINS_DIR`), **When** opening Settings → Plugins, **Then** every discovered plugin (both enabled and disabled) renders with an accessible `Switch` (`id: settings-plugin-toggle-{id}`, `.label(...)`).
5. **Given** a user toggles a plugin switch OFF, **When** `disable_plugin(id)` executes, **Then** the plugin ID is persisted in `StudioSettings::disabled_plugins`, its WASM instance is unloaded, child tool processes are terminated, its editor layers/panels/menus/LSP/DAP specs are cleared, and deferred `cx.set_menus()` runs without re-entrancy panics.
6. **Given** the disabled plugin was providing the active `plugin_theme_id`, **When** it is disabled, **Then** `TulStudio` safely falls back to the base built-in theme (`settings.theme_id()`) and syncs `gpui_kit::component::Theme` instead of crashing or retaining stale theme state.
7. **Given** a user toggles a previously disabled plugin switch ON, **When** `enable_plugin(id)` executes, **Then** its ID is removed from `disabled_plugins`, `PluginManager` loads it from its recorded directory, and its panels/menus/LSP/DAP/theme contributions become active live.
8. **Given** `TulStudio` restarts with entries in `disabled_plugins`, **When** `PluginManager::load_directory_with_disabled` runs, **Then** disabled plugins are indexed in `discovered_plugins` (so they appear in Settings with switch OFF) without compiling or running their WASM modules.

---

### User Story 3 - References Tree Panel & Local File Undo History (Priority: P1)

As a developer navigating and modifying code, I want LSP Find References (`Shift+F12`) displayed in a dedicated collapsible file→occurrence tree panel in the center-bottom dock, and JetBrains-style Local File History persisting timestamped file snapshots with diff preview and safe one-click restore.

**Tickets**: `T-168`, `T-159`

**Why this priority**: P1 — Eliminates cramped inline reference overlays and protects developers against accidental overwrites, refactors, or reverts outside Git.

**Independent Test**: Invoke `Shift+F12` on a symbol with references across ≥2 files (verify `ReferencesPanel` opens in the center-bottom stack with collapsible file nodes, occurrence counts, and working jump-to-location); save a file twice, revert it, open Local History from the Editor context menu or Command Palette, inspect the unified syntax-highlighted diff against the previous snapshot, and restore it (verifying a `"Before Restore"` snapshot is captured first).

**Acceptance Scenarios**:

1. **Given** the user triggers `FindReferences` (`Shift+F12`, Edit menu, Editor context menu, or Command Palette), **When** LSP returns locations, **Then** `ReferencesPanel` (component `"references"`) opens/activates in the center-bottom stack (`TabPosition::Bottom`, alongside `Terminal`) instead of showing `EditorLspOverlay::References` inline inside the editor.
2. **Given** `ReferencesPanel` has results, **When** rendered, **Then** results are grouped by file in a collapsible tree (chevron toggle, relative file path, occurrence count badge) with indented occurrence rows showing `line:col` and a trimmed source line preview; clicking an occurrence navigates to `(path, line, col)`.
3. **Given** `ReferencesPanel` is open, **When** using its toolbar, **Then** the user sees the symbol title, total match/file counts, and working `Expand All`, `Collapse All`, `Refresh`, and `Clear` controls; scrollable rows obey `.flex_none()` inside `flex_1 min_h_0 overflow_hidden`.
4. **Given** a non-secret, non-binary workspace file `<= 2 MiB` is saved (`FileEditorPanel::save_file`), reverted (`revert_from_disk`), modified by LSP `apply_workspace_edit`, or restored from history, **When** the operation executes, **Then** `LocalHistoryStore` captures a snapshot asynchronously on a background thread (Article I) under `<project_root>/.tul-studio/history/` (`index.json` + SHA-256 content-addressed blobs) with appropriate label (`"Save"`, `"Before Revert"`, `"Before Refactor"`, `"Before Restore"`, plus initial pre-save baseline when no prior entry exists).
5. **Given** identical file bytes are written consecutively, **When** `LocalHistoryStore` records the event, **Then** duplicate content is deduplicated (no redundant blob or noisy duplicate entry).
6. **Given** a secret path (`is_secret_path`), binary file (NUL bytes), or file exceeding `2 MiB`, **When** capture is attempted, **Then** `LocalHistoryStore` skips capture safely without erroring or stalling the UI.
7. **Given** workspace history exceeds retention limits (`100` entries per file or `50 MiB` total blob storage), **When** pruning runs after a write, **Then** oldest entries and unreferenced blobs are evicted cleanly.
8. **Given** the user opens `LocalHistoryPanel` (component `"local_history"`) via Command Palette, `File` menu, Editor context menu, or Project Files context menu, **When** selecting a snapshot, **Then** the right pane renders a unified syntax-highlighted diff (reusing `diff_engine` + `compute_diff_syntax_highlights`) with `+N / -M` delta; clicking `Restore This Version` captures a `"Before Restore"` snapshot first, writes atomically, and updates any open editor buffer; `Copy Snapshot` copies snapshot contents to clipboard.

---

### User Story 4 - Advanced Editor Theming & Theme Designer Plugin (Priority: P1)

As a theme author or developer customizing workspace aesthetics, I want full editor chrome and Tree-sitter syntax token theming across both built-in and plugin themes, plus an interactive Theme Designer WASM plugin that previews themes live, checks contrast ratios, exports `ThemeContribution` JSON, and codegens compilable Rust structs.

**Tickets**: `T-165`, `T-157`

**Why this priority**: P1 — Delivers visual polish parity with modern IDEs while empowering community/user theme creation via a first-class plugin.

**Independent Test**: Switch across built-in and `theme-pack-rs` themes and verify distinct gutter, active line, selection, cursor, diff, diagnostic, and syntax token colors in `FileEditorPanel` and `DiffView`; launch `Theme Designer`, load a preset, edit hex values across categories, verify WCAG contrast indicators and live preview update, revert cleanly, export valid `ThemeContribution` JSON, and copy compilable Rust struct output.

**Acceptance Scenarios**:

1. **Given** `tul_gpui::Theme` and `tul_plugin_abi::ThemeContribution`, **When** deserializing legacy plugin `plugin.toml` / JSON files lacking new fields, **Then** all new `EditorChromeTheme` and `SyntaxPalette` fields default gracefully via `#[serde(default)]` with zero breaking changes.
2. **Given** a built-in theme (`Orbit`, `Executive`, `Nordic`, `Cyber`, `Light`, `Retro`) or a plugin theme from `theme-pack-rs`, **When** activated, **Then** `sync_kit_theme_from_tul_theme(theme, cx)` updates `gpui_kit::component::Theme` and `HighlightTheme` (`SyntaxColors`) so `FileEditorPanel`, `DiffView`, gutter, active line, selection, cursor, inlay hints, blame, diff hunks, diagnostics, and all 23 syntax token slots reflect the theme's palette.
3. **Given** `StudioSettings` exposes `editor_font_family`, `editor_line_height`, and `highlight_active_line`, **When** changed in Settings, **Then** open `FileEditorPanel` instances update live without restart.
4. **Given** `plugins/theme-designer-rs` is loaded with `permissions.themes = true`, **When** calling host ABI `host_preview_theme` with valid JSON (or empty string to clear/revert preview), **Then** the host applies a temporary live preview theme without mutating `settings.plugin_theme_id`, and refuses the call with `PERMISSION_DENIED` if a plugin lacks `permissions.themes`.
5. **Given** the user interacts with the `Theme Designer` panel, **When** they load a preset (built-in or `theme-pack-rs`), edit metadata (`id`, `name`, `base`), adjust colors across `Workspace Chrome`, `Editor Chrome`, `Diagnostics/Diff`, and `Syntax Palette`, **Then** each row displays a live color swatch, hex input validation, and WCAG contrast ratio badge against its paired background, alongside a live sample code preview card.
6. **Given** the user clicks **Export JSON**, **Then** valid `ThemeContribution` v2 JSON is generated, copied to clipboard, and optionally written to a workspace path (guarded against path traversal and secret paths).
7. **Given** the user clicks **Codegen Rust Struct**, **Then** compilable Rust source defining a `tul_gpui::Theme` initializer (using `rgba(0xRRGGBBAA).into()` literals) and a `ThemeContribution` constructor is generated and copied to clipboard.

---

### User Story 5 - Rust Language Plugin & ACP Chat Improvements (Priority: P1)

As a Rust developer and ACP Chat user, I want Rust LSP/DAP/Cargo tooling cleanly packaged as a headless WASM plugin (`rust-lang-rs`) matching `go-lang-rs`, an explicit persistent "Allow All Commands" option in ACP Chat, and markdown file links in ACP Chat (and all plugin panels) opening inside `TulStudio` instead of an external IDE.

**Tickets**: `T-164`, `T-169`, `T-170`

**Why this priority**: P1 — Decouples Rust language support to match Go's plugin architecture, removes repetitive permission prompts during trusted ACP sessions, and eliminates broken external-IDE navigation from ACP markdown outputs.

**Independent Test**: Verify `rust-lang-rs` builds `--offline` to WASM, probes `rustc`/`cargo`/`rust-analyzer`/`lldb-dap`, registers `Tools → Rust: Cargo *` commands, and disabling `rust-lang-rs` in Settings cleanly disables Rust LSP with `"Rust LSP plugin (rust-lang-rs) not loaded"`; toggle `"Allow All Commands"` in ACP Chat and verify Go unit tests + auto-approval behavior; click `file:///...#L10-L20` (both workspace and external artifact paths) and relative links inside ACP Chat markdown and confirm `TulStudio` opens the file at line 10.

**Acceptance Scenarios**:

1. **Given** `plugins/rust-lang-rs/` is installed and enabled, **When** `TulStudio` starts, **Then** its `plugin.toml` declares `panels = false`, `[[languages]]` (`rust`, `["rs"]`), `[[lsp_servers]]` (`rust-analyzer` + fallback paths including `rustup which` support via host discovery), `[[dap_adapters]]` (`lldb-dap` / `codelldb`), `[[settings]]` (`cargo_package`, `cargo_extra_args`, `rust_backtrace`), and `[[menus]]` under `Tools` (`Rust: Cargo Check`, `Rust: Cargo Test`, `Rust: Cargo Clippy`, `Rust: Cargo Build`, `Rust: Install rust-analyzer`).
2. **Given** `rust-lang-rs` is disabled via Settings → Plugins (`T-156`), **When** opening a `.rs` file, **Then** `LspManager` reports `LspServerStatus::Unavailable("Rust LSP plugin (rust-lang-rs) not loaded")` instead of silently bypassing plugin registration to spawn a hardcoded `rust-analyzer`.
3. **Given** `plugins/acp-chat-go/` receives a `session/request_permission` RPC while `allow_all_commands` is `true`, **When** `handlePermissionRequest` runs, **Then** it selects the first matching option in priority order (`allow_always` → `allow_once` → any option whose `kind` contains `"allow"`), replies immediately with JSON-RPC `selected`, logs a concise audit notice in the thread, and falls back to displaying the manual prompt banner if no allow option exists.
4. **Given** the user toggles `"Allow All Commands"` via the ACP Chat header switch/button (styled with `warning` tone when active) OR clicks `"Allow All Commands"` inside a pending permission banner, **Then** the preference persists to plugin KV + `plugin.toml` setting (`default = false`) and immediately resolves the pending permission if present.
5. **Given** a `UiNode::Markdown` inside `PluginPanelView` (including ACP Chat) contains a link:
   - `file:///abs/path#L10-L20` or `file:///abs/path:10:4` (including percent-encoded spaces and absolute paths outside `workspace_root`, such as `~/.gemini/...` artifacts/plans) → opens in a `TulStudio` editor tab at the parsed line/column.
   - Relative path (`crates/tul-studio/src/lib.rs#L42`) → resolves against `workspace_root` and opens in a `TulStudio` editor tab at line 42.
   - `http://` or `https://` → opens via `cx.open_url(&url)`.
   - Dangerous schemes (`javascript:`, `data:`, `vbscript:`) → blocked with a status notice (never passed to OS `open_url`).

---

## Edge Cases

- **Save with stale `active_file_path` (`T-158`)**: Two editors open side-by-side; user clicks into the second editor whose path was not yet synced into `active_file_path`. `is_target_editor` + `InputEvent::Focus` sync must guarantee only the focused editor saves.
- **Multiline comment ending at column 0 (`T-161`)**: Selecting lines 1–3 by dragging from line 1 col 0 to line 4 col 0 must toggle lines 1–3 only, not line 4.
- **Mixed commented/uncommented selection (`T-161`)**: If 2 lines are commented and 1 non-blank line is uncommented, `Cmd+/` comments all non-blank lines; pressing `Cmd+/` a second time uncomments all of them cleanly.
- **Duplicate on last line without trailing newline (`T-171`)**: Caret-only `Cmd+D` must insert a `\n` separator before the duplicated line so lines never concatenate.
- **Disabling plugin that owns active theme or open panel (`T-156`)**: Active plugin theme must fall back cleanly to built-in `settings.theme_id()`; already-open `PluginPanelView` tabs must show a clean disabled state with an `"Enable in Settings"` / close option rather than panicking or trapping.
- **Local History disk safety & secrets (`T-159`)**: Never store `.env`, private keys, credentials (`is_secret_path`), binary files, or files `> 2 MiB`; concurrent rapid saves must serialize `index.json` updates via atomic write-rename.
- **Theme Designer invalid hex / low contrast (`T-157`)**: Malformed hex edits must be rejected inline without corrupting the live preview theme or panicking; WCAG contrast ratio `< 4.5:1` displays a warning indicator.
- **ACP Chat `allow_all_commands` with deny-only options (`T-169`)**: If a tool call only exposes reject/cancel options, never auto-reject or silently hang—surface the manual permission prompt.
- **Plugin markdown links with percent-encoding or missing files (`T-170`)**: `%20` in `file:///Users/me/My%20Docs/notes.md#L12` must decode before checking `path.is_file()`; nonexistent local files show a clear status notice instead of launching Antigravity IDE or Finder.
- **Non-existent `rust-analyzer` with `rustup` (`T-164`)**: Discovery must still check `rustup which rust-analyzer` / `~/.cargo/bin/rust-analyzer` / `/opt/homebrew/bin/rust-analyzer` when `rust-lang-rs` is enabled.

---

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001 (`T-158`)**: `FileEditorPanel` MUST handle `SaveActiveFile` and `RevertActiveFile` using `self.is_target_editor(...)`, attach `.on_action::<SaveActiveFile>` directly on its root element, and sync `StudioState::active_file_path` on `InputEvent::Focus` and tab activation.
- **FR-002 (`T-158`)**: Keybinding registration MUST ensure `gpui-kit` `BaseKeybindings` in `"Input"` context do not intercept `secondary-s` when a file editor is focused.
- **FR-003 (`T-161`)**: `ToggleLineComment` MUST support multiline selections (excluding trailing line at col 0), toggle based on whether all non-blank lines already start with the comment prefix, indent new comment markers at minimum common indentation, and preserve selection + focus.
- **FR-004 (`T-171`)**: System MUST register command `edit.duplicate` (`Cmd+D` / `secondary-d`), GPUI action `DuplicateLineOrSelection`, `EditorCommand::Duplicate`, and menu entry under `Edit` to duplicate the current line (caret-only) or exact selection (non-empty selection).
- **FR-005 (`T-166`)**: `FindInWorkspace` (`Cmd+Shift+F`) MUST open `CommandPaletteView` directly in `SearchScope::Text` with input focused; `ReplaceInWorkspace` MUST continue opening `search_replace`.
- **FR-006 (`T-160`)**: `tul-gpui` vertical tab SVG rendering MUST rotate `TabPosition::Left` by `-90°` and `TabPosition::Right` by `+90°`, keying `VERTICAL_LABEL_CACHE` on orientation (`tab_pos`).
- **FR-007 (`T-163`)**: Run Configuration Wizard Step 0 runner-type cards MUST constrain header layout so the `"Selected"` badge never clips outside its parent card.
- **FR-008 (`T-156`)**: `StudioSettings` MUST persist `disabled_plugins: BTreeSet<String>` (default empty).
- **FR-009 (`T-156`)**: `PluginManager` MUST track all discovered plugins (`discovered_plugins`), skip instantiating disabled plugins during `load_directory_with_disabled`, and expose `disable_plugin(&id)` and `enable_plugin(&id)` with full resource cleanup.
- **FR-010 (`T-156`)**: Settings → Plugins MUST render an accessible `Switch` per discovered plugin (`settings-plugin-toggle-{id}`), support live toggling, refresh menus/LSP/DAP/panels, and fall back safely if the disabled plugin owned the active theme.
- **FR-011 (`T-168`)**: System MUST introduce `ReferencesPanel` (component `"references"`) opened in the center-bottom stack (`TabPosition::Bottom`) rendering a collapsible file→occurrence tree with counts, trimmed previews, navigation, Expand/Collapse All, Refresh, and Clear; remove inline `EditorLspOverlay::References`.
- **FR-012 (`T-159`)**: System MUST implement `LocalHistoryStore` persisting SHA-256 content-addressed snapshots and `index.json` under `<project_root>/.tul-studio/history/`, with deduplication, `is_secret_path` / binary / `2 MiB` exclusions, and retention pruning (`100`/file, `50 MiB` total).
- **FR-013 (`T-159`)**: System MUST capture snapshots asynchronously on `save_file`, `revert_from_disk`, `apply_workspace_edit`, and history restore, and expose `LocalHistoryPanel` (component `"local_history"`) with diff preview, `Restore This Version`, and `Copy Snapshot`.
- **FR-014 (`T-165`)**: `tul_gpui::Theme` and `tul_plugin_abi::ThemeContribution` MUST be extended backward-compatibly (`#[serde(default)]`) with `EditorChromeTheme` and `SyntaxPalette` token sets, and all 6 built-in + 6 `theme-pack-rs` themes MUST populate them.
- **FR-015 (`T-165`)**: `StudioSettings` MUST add `editor_font_family`, `editor_line_height`, and `highlight_active_line`, applied live to open editors.
- **FR-016 (`T-165`)**: `sync_kit_theme_from_tul_theme` MUST synchronize `gpui_kit::component::Theme` and `HighlightTheme` (`SyntaxColors`) on every built-in, plugin, or preview theme change.
- **FR-017 (`T-157`)**: Host ABI MUST add capability-gated `host_preview_theme` (`permissions.themes = true`) in `tul-plugin-abi`, `tul-plugin-host`, and `tul-plugin-sdk` for live temporary preview and revert.
- **FR-018 (`T-157`)**: `plugins/theme-designer-rs/` MUST build `--offline` to WASM and provide preset loading, metadata editing, categorized color editors with swatches & WCAG contrast ratios, live preview sample, **Export JSON**, and **Codegen Rust Struct** (`tul_gpui::Theme` + `ThemeContribution`).
- **FR-019 (`T-164`)**: `plugins/rust-lang-rs/` MUST ship as a headless WASM plugin (`panels = false`) declaring Rust language, `rust-analyzer` LSP, `lldb-dap`/`codelldb` DAP, settings, and `Tools → Rust: *` menu commands using `host::tools::spawn`.
- **FR-020 (`T-164`)**: `LspManager` MUST resolve `LspKind::Rust` through registered plugin LSP specs so disabling `rust-lang-rs` disables Rust LSP with an explicit unavailable status message.
- **FR-021 (`T-169`)**: `plugins/acp-chat-go/` MUST persist `allow_all_commands` (default `false`), expose a warning-styled header toggle and a permission-banner button, auto-approve `session/request_permission` (`allow_always` → `allow_once` → any `allow*`) with an audit message, and fall back to prompting if no allow option exists.
- **FR-022 (`T-170`)**: `markdown.rs` MUST provide `resolve_plugin_markdown_link(href, workspace_root)` supporting `file://` (percent-decoded, `#L` / `:line[:col]`, workspace and external absolute paths like artifacts/plans), relative workspace paths, `http`/`https`, and blocking dangerous schemes.
- **FR-023 (`T-170`)**: `PluginPanelView` MUST attach `.on_link_click(...)` to `TextView::markdown` routing local files to `StudioState::open_file_in_workspace`.

### Non-Functional Requirements

- **NFR-001 (Main-Thread 120fps)**: Snapshot capture/pruning (`T-159`), plugin loading/reloading (`T-156`), and Cargo/LSP probes (`T-164`) MUST run off the GPUI UI thread; UI reads use snapshots or `try_lock()`.
- **NFR-002 (Security)**: `LocalHistoryStore` enforces `is_secret_path`; `host_preview_theme` enforces `permissions.themes`; `resolve_plugin_markdown_link` blocks `javascript:`, `data:`, `vbscript:`; Theme Designer file export blocks path traversal and secret paths.
- **NFR-003 (Backward Compatibility)**: Existing `settings.json`, `plugin.toml`, and `theme-pack-rs` manifests load cleanly without migration errors.
- **NFR-004 (Inspectability & Accessibility)**: All new panels, switches, buttons, and rows chain `.id(...).test_support()`, provide `.label(...)` / `.tooltip(...)`, and satisfy `cargo run -p tul-lint -- --strict`.
- **NFR-005 (GPUI Layout & Overlay Invariants)**: Scrollable trees/lists (`ReferencesPanel`, `LocalHistoryPanel`, `Theme Designer`) use `flex_1 min_h_0 overflow_hidden` wrappers with `.flex_none()` children; overlays use `.occlude()` and stop scroll/click propagation.
- **NFR-006 (Offline Plugin Builds)**: All Rust WASM plugins (`rust-lang-rs`, `theme-designer-rs`, `theme-pack-rs`) build cleanly with `--offline --target wasm32-unknown-unknown --release`.

### Key Entities

- **`EditorChromeTheme` & `SyntaxPalette`** (`tul_gpui::Theme` & `tul_plugin_abi::ThemeContribution`): Semantic structs defining gutter, caret, selection, active line, diff, diagnostic, and 23 Tree-sitter syntax token colors.
- **`LocalHistoryEntry` & `LocalHistoryIndex`** (`tul-studio::studio::local_history`): Metadata linking file path → chronological list of `{ id, timestamp_ms, label, blob_sha256, byte_len, added_lines, removed_lines }`.
- **`ReferencesState` / `ReferenceGroup`** (`tul-studio::studio::panels::references`): `{ symbol: String, groups: Vec<ReferenceGroup>, expanded: BTreeSet<PathBuf> }` stored in `StudioState` and observed by `ReferencesPanel`.
- **`DiscoveredPlugin`** (`tul-plugin-host`): `(PathBuf, PluginManifest)` retained regardless of enabled/disabled state so Settings can render toggles and re-enable plugins without rescanning disk.

---

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `Cmd+S` saves the focused editor in 100% of focus scenarios (single tab, split/multi-tab, post-focus-switch) and clears dirty state without requiring a toolbar click.
- **SC-002**: Multiline `Cmd+/` handles single-line, multi-line, trailing-col-0, blank-line, and mixed-state selections cleanly across `//`, `#`, and `--` comment syntaxes with unit test coverage.
- **SC-003**: `Cmd+D` duplicates caret lines and exact selections accurately, including last-line buffers without trailing newlines.
- **SC-004**: `Cmd+Shift+F` opens `CommandPaletteView` in `SearchScope::Text` in a single keystroke with input focus active.
- **SC-005**: Right-side vertical tab SVG tests verify `rotate(90 ...)` and left-side tests verify `rotate(-90 ...)`; Settings wizard `"Selected"` badge stays within card bounds at narrow/standard widths.
- **SC-006**: Disabling and re-enabling any plugin via Settings → Plugins persists across restart and updates loaded menus/LSP/DAP/theme state with zero panics or leaks.
- **SC-007**: `ReferencesPanel` opens in the bottom dock with collapsible file groups and zero inline `EditorLspOverlay::References` regressions.
- **SC-008**: `LocalHistoryStore` deduplicates identical saves, blocks secret/binary/`>2 MiB` files, enforces retention limits, and restores previous versions non-destructively (capturing `"Before Restore"`).
- **SC-009**: All 6 built-in themes and 6 `theme-pack-rs` themes apply full `EditorChromeTheme` + `SyntaxPalette` colors; `theme-designer-rs` exports valid JSON and compilable Rust struct code.
- **SC-010**: `rust-lang-rs` builds `--offline` to WASM and controls Rust LSP lifecycle; `acp-chat-go` passes `go test ./...` for `allow_all_commands`; `resolve_plugin_markdown_link` passes unit tests covering `file://`, `%20`, `#L`, `:line:col`, external artifacts, relative paths, `https://`, and blocked schemes; `cargo test --workspace --lib` and `cargo run -p tul-lint -- --strict` pass with zero errors.

---

## Assumptions

- `gpui-kit` exposes `HighlightTheme` / `SyntaxColors` mutation via `gpui_kit::component::Theme::global_mut(cx)` (verified during `T-165` implementation; if any syntax slot lacks a direct `gpui-kit` mapping, map it cleanly to its closest `SyntaxColors` token and document the mapping).
- Existing `plugins/rust-lang-rs/` and `plugins/theme-designer-rs/` crates are out-of-workspace (matching `plugins/go-lang-rs/` and `plugins/theme-pack-rs/`) and compiled with `--offline --target wasm32-unknown-unknown --release`.
- `LocalHistoryStore` uses `.tul-studio/history/` inside `<project_root>` and should be ignored by Git users (does not modify `.gitignore` automatically unless requested).
- `T-162` (decoupling Tul framework-specific tooling into a separate plugin) is intentionally scoped as a specification-only deliverable in [`specs/011-decouple-tul-framework-plugin/`](../011-decouple-tul-framework-plugin/spec.md), not implemented inside this wave.
