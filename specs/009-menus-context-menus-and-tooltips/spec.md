# Feature Specification: Menu Bar Menus, Context Menus, and Tooltips

**Feature Branch**: `009-menus-context-menus-and-tooltips`  
**Created**: 2026-12-16  
**Status**: Implemented  
**Plan Tracking**: `tul-plan` **P-34** (`T-135` – `T-139`, Decision `N-104`)  
**Input**: User request: *"ok, draft a spec of menu bar menus, context menus and tooltips that need to be added"*

---

## Problem Statement & Multi-Perspective Framing

After `specs/008-ide-ui-polish-and-architecture/` standardized `TulStudio`'s layout, semantic theme tokens, panel density, and icon-only accessibility labels, an audit of discoverability and mouse/keyboard ergonomics identified three structural gaps:

1. **Incomplete macOS Menu Bar**: `crates/tul-studio/src/studio/menus.rs` currently exposes only 8 top-level menus (`TulStudio`, `File`, `Edit`, `View`, `Sandbox`, `Test`, `Debug`, `Performance`). Key IDE workflows (workspace search, LSP navigation/refactoring, dock/layout controls, Run configurations, `Window`, `Help`) are missing, and plugin-contributed `[[menus]]` entries from `PluginManifest` are never mounted into the native menu bar.
2. **Sparse Right-Click Context Menus**: Only `#tul-context-menu` on workspace stack tabs exists (`crates/tul-gpui/src/views/workspace.rs`). High-frequency surfaces—Project Files tree, Code Editor, Diff Viewer, Terminal, Search & Replace, Debugger, Console, and UI Inspector—have no right-click context menus.
3. **Partial Tooltip Coverage**: **128 of 236 `Button::new` calls** in `crates/tul-studio/src/studio/**/*.rs`, raw `div()` chrome controls in `crates/tul-gpui/src/views/stack.rs`, `#ide-global-status-bar` indicators in `root.rs`, and compact buttons in WASM plugins lack hover tooltips and live keyboard shortcut hints.

### Multi-Perspective Summary

- **Business Analyst**: Closing menu bar, context menu, and tooltip gaps eliminates hidden features, accelerates developer onboarding (including Go/Git/TulPlan/ACP plugin workflows), and brings `TulStudio` to parity with native macOS IDEs.
- **UX Designer**: Consistent native menu hierarchy, predictable right-click actions tailored to the clicked target, and concise hover tooltips with dynamic user-bound shortcuts reduce cognitive load while keeping toolbars visually uncluttered.
- **Senior Engineer**: One reusable, viewport-clamped `tul_ui::context_menu` primitive enforces GPUI overlay invariants (`.occlude()`, scroll/click isolation, single active menu slot per window), `effective_shortcut_by_id` formats live keybindings without duplication, and deferred `cx.set_menus()` via `cx.spawn` preserves 120fps and avoids GPUI re-entrancy panics.

---

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Complete Native macOS Menu Bar & Plugin Menu Integration (Priority: P0)

As a `TulStudio` developer on macOS, I want complete native application menus (`File`, `Edit`, `View`, `Run`, `Tools`, `Window`, `Help`) including dynamically mounted plugin `[[menus]]` entries so every core IDE and plugin workflow is discoverable from the menu bar with accurate keyboard shortcuts.

**Why this priority**: P0 — The native menu bar is the primary macOS command surface and the single canonical directory of IDE and plugin capabilities.

**Independent Test**: Launch `tul-studio`, inspect mounted menus via unit tests of `build_studio_menus(...)` and macOS menu bar / Command Palette parity checks, invoke newly wired actions (e.g., `Save All`, `Find in Workspace…`, `Run Active Configuration`, plugin `Go: Test Package`), and verify hot-reloading a plugin refreshes the `Tools` menu without re-entrancy errors.

**Acceptance Scenarios**:

1. **Given** an open workspace with dirty buffers and closed tab history, **When** inspecting the `File` menu, **Then** `New File…`, `Save All`, `Revert File`, `Reopen Closed Tab`, `Close All Tabs`, `Recent Projects / Files` submenu, and `Reveal in Finder` are present and execute against the active editor/workspace.
2. **Given** an active code editor buffer with LSP support, **When** opening the `Edit` menu, **Then** `Find in Workspace…` (`⌘⇧F`), `Replace in Workspace…`, `Go to Line…`, `Toggle Line Comment`, `Format Document`, `Go to Definition`, `Find References`, `Rename Symbol` (`F2`), and `Code Actions…` (`⌘.`) are listed and dispatch to the active editor/search panel.
3. **Given** active workspace docks and plugins (`Git Studio`, `TulPlan`, `ACP Chat`), **When** opening the `View` menu, **Then** the `Panels` submenu includes `Terminal`, `Welcome`, and plugin-contributed panels, alongside top-level `View` items for `Toggle Document Outline`, `Toggle Left / Bottom / Right Dock`, `Maximize / Restore Active Stack`, and `Zoom In / Zoom Out / Reset Font Size`.
4. **Given** configured run targets and loaded plugins declaring `[[menus]]` in `plugin.toml`, **When** opening the `Run` and `Tools` menus, **Then** `Run` exposes `Run Active Configuration`, `Debug Active Context`, `Stop Active Process`, `Edit Run Configurations…`, and `New Terminal Shell`, while `Tools` groups plugin-contributed commands (e.g., `go.test`, `go.vet`, `go.debug`, `tul_plan.open`, `git_studio.open`) plus `Reload All Plugins` and `Plugin Manager…`.
5. **Given** an active application window, **When** opening `Window` and `Help`, **Then** `Window` provides `Minimize`, `Zoom`, `Popout Active Stack`, and `Close Window`, and `Help` provides `Keyboard Shortcuts Reference`, `Command Palette…`, and `Workspace Diagnostics`.
6. **Given** settings, recent items, or plugins change while inside an `Entity::update`, **When** menus rebuild, **Then** `cx.set_menus()` is deferred via `cx.spawn` so zero re-entrancy panics occur.

#### Native Menu Bar Delta Inventory

| Menu | Status | Items to Add |
|------|--------|--------------|
| `File` | Existing (extend) | `New File…`, `Save All`, `Revert File`, `Reopen Closed Tab`, `Close All Tabs`, `Recent Projects / Files` (submenu), `Reveal in Finder` |
| `Edit` | Existing (extend) | `Find in Workspace…` (`⌘⇧F`), `Replace in Workspace…`, `Go to Line…`, `Toggle Line Comment`, `Format Document`, `Go to Definition`, `Find References`, `Rename Symbol` (`F2`), `Code Actions…` (`⌘.`) |
| `View` | Existing (extend) | `Panels` submenu additions (`Terminal`, `Welcome`, plugin panels: `Git Studio`, `TulPlan`, `ACP Chat`); `Toggle Document Outline`, `Toggle Left Dock`, `Toggle Bottom Dock`, `Toggle Right Dock`, `Maximize / Restore Active Stack`, `Zoom In`, `Zoom Out`, `Reset Font Size` |
| `Run` | **New top-level** | `Run Active Configuration`, `Debug Active Context`, `Stop Active Process`, `Edit Run Configurations…`, `New Terminal Shell` |
| `Tools` | **New top-level** | Dynamic plugin `[[menus]]` grouped by plugin (`go-lang-rs`: `go.test`/`go.vet`/`go.debug`, `tul-plan-rs`: `tul_plan.open`, `git-studio-rs`: `git_studio.open`, etc.), separator, `Reload All Plugins`, `Plugin Manager…` |
| `Window` | **New top-level** | `Minimize`, `Zoom`, `Popout Active Stack`, `Close Window` |
| `Help` | **New top-level** | `Keyboard Shortcuts Reference`, `Command Palette…`, `Workspace Diagnostics` |

---

### User Story 2 - Reusable Context Menu Primitive & Core Surface Context Menus (Priority: P0)

As a user interacting via mouse/trackpad, I want rich, context-aware right-click menus on stack tabs, the Project Files tree, the Code Editor, and the Terminal—backed by a single viewport-clamped popover primitive—so common file, tab, LSP, and shell actions are one click away without hunting through toolbars.

**Why this priority**: P0 — Tabs, Project Tree, Code Editor, and Terminal account for the overwhelming majority of right-click expectations in an IDE, and the shared `tul_ui::context_menu` primitive prevents ad-hoc overlay bugs.

**Independent Test**: Right-click near viewport corners and in the center of a stack tab, a file/folder row in `ProjectFilesPanel`, a code buffer in `FileEditorPanel`, and a `TerminalPanel` session; verify clamping, `.occlude()` isolation, `Escape` / outside-click dismissal, action execution, and `tul-ctl` element inspection via `#tul-context-menu`.

**Acceptance Scenarios**:

1. **Given** any right-click near the right or bottom window edge, **When** `tul_ui::context_menu` renders `#tul-context-menu`, **Then** the popover clamps cleanly inside window bounds, blocks click/scroll bleed to underlying editors, and dismisses cleanly on `Escape`, outside click, or item activation.
2. **Given** a context menu is already open, **When** the user right-clicks another target, **Then** the previous context menu closes cleanly so only one active context menu exists per window at any time.
3. **Given** an open stack tab in `tul-gpui`, **When** right-clicking the tab, **Then** existing stack actions (`Close Tab`, `Close Other Tabs`, `Close All Tabs`, `Popout Stack`) are preserved alongside `Close Tabs to the Right`, `Close Saved Tabs`, and (for file tabs via host extension hook) `Copy Path`, `Copy Relative Path`, `Reveal in Project Tree`, `Split Right`, `Split Down`, `Maximize / Restore Stack`.
4. **Given** a file or folder row in `project_files.rs`, **When** right-clicking that row, **Then** a target-appropriate menu appears (File: `Open`, `Open to Side`, `Reveal in Finder`, `Copy Path`, `Copy Relative Path`, `Rename…`, `Duplicate`, `Delete…`, `View Git Diff`, `Find in Folder…`; Folder: `New File…`, `New Folder…`, `Find in Folder…`, `Open Terminal Here`, `Expand All`, `Collapse All`, `Copy Path`, `Reveal in Finder`, `Refresh Tree`, `Rename…`, `Delete…`).
5. **Given** an active code editor buffer in `file_editor/{mod.rs, code_view.rs}`, **When** right-clicking inside the code view or gutter, **Then** the context menu offers `Go to Definition`, `Find References`, `Rename Symbol (F2)`, `Code Actions… (⌘.)`, `Cut`, `Copy`, `Paste`, `Select All`, `Toggle Breakpoint`, `Run to Cursor`, `Toggle Soft Wrap`, `Format Document`, `Reveal in Project Tree`, and `Copy File Path`.
6. **Given** a terminal session in `terminal.rs`, **When** PTY `mouse_reporting` is off (or user performs `Shift+Right-Click` while `mouse_reporting` is on), **Then** the context menu shows `Copy Selection`, `Paste`, `Select All`, `Clear Terminal`, `New Shell Tab`, `Send Ctrl+C`, and `Close Session`; normal `Right-Click` while `mouse_reporting` is on still forwards the mouse event to the PTY (e.g. Vim/tmux).

---

### User Story 3 - Secondary Panel Context Menus (Priority: P1)

As a user debugging, reviewing diffs, searching across the workspace, reading logs, or inspecting UI elements, I want tailored right-click context menus in Diff Viewer, Search & Replace, Debugger, Console, and UI Inspector so inspection and editing workflows stay uninterrupted.

**Why this priority**: P1 — Builds directly on the `tul_ui::context_menu` primitive from US-2 to complete context-menu parity across every interactive panel in `TulStudio`.

**Independent Test**: Open each secondary panel independently, right-click a representative row/hunk/element, verify menu items appear with deterministic test IDs, execute a copy/navigation/toggle action, and verify expected state change or clipboard content.

**Acceptance Scenarios**:

1. **Given** a diff view in `file_editor/diff_view.rs`, **When** right-clicking a diff line or hunk, **Then** the menu offers `Go to Definition`, `Open File at Line`, `Copy Line / Hunk`, `Toggle Unified / Split`, and `Toggle Git Blame`.
2. **Given** search matches in `search_replace.rs`, **When** right-clicking a file or match row, **Then** the menu offers `Open File`, `Open Diff Preview`, `Replace in This File`, `Copy Path`, `Copy Matched Line`, and `Exclude Folder`.
3. **Given** an active debug session in `debugger.rs`, **When** right-clicking inside Variables/Watches (`Copy Value`, `Copy Expression`, `Add to Watch` / `Remove Watch`, `Expand / Collapse`), Breakpoints (`Go to Source`, `Edit Condition…`, `Enable / Disable`, `Remove`), or Call Stack (`Go to Source`, `Copy Stack Trace`), **Then** the corresponding section menu renders and updates debugger/editor state or clipboard.
4. **Given** log lines in `console.rs`, **When** right-clicking a log entry, **Then** the menu offers `Copy Line`, `Copy All Logs`, `Filter by Level`, and `Clear Console`.
5. **Given** inspected elements in `inspector.rs`, **When** right-clicking an inspected node, **Then** the menu offers `Copy Rust Locator`, `Copy Element ID`, `Add Click Step`, `Add Visible Assertion`, `Add Text Assertion`, and `Highlight in Sandbox`.

---

### User Story 4 - Complete Tooltip Coverage with Live Shortcut Hints (Priority: P1)

As a `TulStudio` user hovering over any toolbar button, panel chrome icon, status bar indicator, truncated tab title, or WASM plugin control, I want an informative tooltip showing what the control does—and its current keyboard shortcut if bound—so zero controls are cryptic.

**Why this priority**: P1 — `tul-studio` has 128 uncovered `Button::new` sites plus `stack.rs` chrome glyphs (`↗`, `−`, `□`, `×`, `‹›`), `#ide-global-status-bar` metrics, and plugin compact buttons that currently give no hover explanation.

**Independent Test**: Audit `crates/tul-studio/src/studio/**/*.rs` for `.tooltip(...)` coverage on interactive `Button::new` sites, inspect `stack.rs` chrome controls and `#ide-global-status-bar` tooltips, rebind a shortcut in Settings and confirm the tooltip dynamically reflects the new binding, and verify plugin WASM buttons render tooltips.

**Acceptance Scenarios**:

1. **Given** the 128 currently uncovered `Button::new` controls across `crates/tul-studio/src/studio/**/*.rs`, **When** hovering each control, **Then** a concise, action-specific tooltip displays (noting consequences/confirmations for destructive actions such as Delete, Clear, Stop, or Reset).
2. **Given** any control backed by a registered command ID in `StudioSettings`, **When** the user hovers that control or changes its shortcut in Keybindings Settings, **Then** `tooltip_with_shortcut` dynamically appends the active formatted shortcut (e.g., `"Format Document (⇧⌥F)"`) via `effective_shortcut_by_id`.
3. **Given** `crates/tul-gpui/src/views/stack.rs` stack headers and tabs, **When** hovering `popout-*`, `min-*`, `max-*`, `close-*`, `overflow-*`, `tab-close-*`, or a truncated tab title, **Then** clear tooltips (`Popout Stack`, `Minimize Stack`, `Maximize / Restore Stack`, `Close Stack`, `Switch Tab…`, `Close Tab`, and full tab title/file path) appear.
4. **Given** `#ide-global-status-bar` segments in `root.rs`, **When** hovering LSP status, active editor cursor/language/encoding summary, loaded plugin count, or active theme indicator, **Then** explanatory tooltips summarize the live status and click action (if interactive).
5. **Given** `plugins/git-studio-rs`, `plugins/tul-plan-rs`, and `plugins/acp-chat-go`, **When** hovering icon-only or compact `UiNode::Button` controls, **Then** ABI v2.1 `Button.tooltip` strings render cleanly inside `PluginPanel`.

#### Button Tooltip Coverage Inventory (128 Uncovered `Button::new` Calls)

| Module / File | Uncovered `Button::new` Count | Primary Control Categories |
|---------------|------------------------------:|----------------------------|
| `crates/tul-studio/src/studio/panels/settings.rs` | 30 | Settings tabs, save/reset actions, keybinding clear/capture, theme/toggle triggers |
| `crates/tul-studio/src/studio/panels/debugger.rs` | 11 | Step/continue/pause/stop controls, watch/breakpoint toolbar buttons |
| `crates/tul-studio/src/studio/panels/preview.rs` | 11 | Sandbox launch/reload/screenshot/viewport/zoom controls |
| `crates/tul-studio/src/studio/panels/launcher.rs` | 10 | App profile CRUD, launch/kill/args actions |
| `crates/tul-studio/src/studio/panels/script_editor.rs` | 9 | Script run, save, format, step edit/delete buttons |
| `crates/tul-studio/src/studio/panels/inspector.rs` | 8 | Pick element, refresh tree, copy locator, assert builders |
| `crates/tul-studio/src/studio/panels/terminal.rs` | 8 | New/close shell tab, clear, split, kill process, copy/paste |
| `crates/tul-studio/src/studio/panels/command_palette.rs` | 6 | Mode filter tabs, clear query, execute/dismiss controls |
| `crates/tul-studio/src/studio/panels/perf.rs` | 6 | Start/stop sampling, reset baseline, export/filter actions |
| `crates/tul-studio/src/studio/panels/file_editor/mod.rs` | 3 | Editor header save/mode/overflow controls |
| `crates/tul-studio/src/studio/panels/file_editor/lsp_overlays.rs` | 3 | LSP hover/code-action/diagnostics popover buttons |
| `crates/tul-studio/src/studio/panels/plugin_panel.rs` | 4 | Reload plugin, open permissions/logs, toolbar actions |
| `crates/tul-studio/src/studio/panels/trace.rs` | 4 | Record/replay/step/clear trace actions |
| `crates/tul-studio/src/studio/root.rs` | 4 | Global shell / run-config / status-bar trigger buttons |
| `crates/tul-studio/src/studio/panels/search_replace.rs` | 3 | Case/regex/whole-word toggles & replace actions |
| `crates/tul-studio/src/studio/panels/state_inspector.rs` | 3 | Refresh, copy snapshot, collapse/expand controls |
| `crates/tul-studio/src/studio/panels/welcome.rs` | 3 | Quick-start / recent project / settings CTA buttons |
| `crates/tul-studio/src/studio/panels/codegen.rs` | 1 | Copy generated code action |
| `crates/tul-studio/src/studio/panels/console.rs` | 1 | Clear / filter console action |
| **Total** | **128** | **100% to be covered with concise `.tooltip(...)`** |

---

### Edge Cases

- **Bottom-Right / Narrow Window Clamping**: If right-clicking near the bottom or right window edge would clip `#tul-context-menu`, its origin shifts leftward and/or upward (capped within viewport padding) so every item remains clickable without scrolling offscreen.
- **Terminal PTY Mouse Reporting**: Interactive TUI apps (`vim`, `tmux`, `htop`) enable PTY mouse reporting; standard right-click must keep forwarding to the PTY, while `Shift+Right-Click` overrides and opens the IDE terminal context menu.
- **Read-Only / Untitled / Non-File Tabs**: File-backed menu/tab actions (`Reveal in Finder`, `Copy Path`, `Revert File`, `Save`) are omitted or disabled with clear state when the target tab is untitled, synthetic (e.g., `Settings`, `Welcome`), or has no backing disk path.
- **Plugin Hot-Reload & Dynamic Menus**: Reloading or disabling a plugin must defer `cx.set_menus()` via `cx.spawn` outside `Entity::update`, preventing GPUI re-entrancy panics and pruning stale plugin `[[menus]]` entries.
- **Keyboard Dismissal & Focus Restoration**: Pressing `Escape` inside an open context menu dismisses only the context menu (not outer panels) and restores focus cleanly to the originating editor or tree; pressing arrow keys (`Up`/`Down`) and `Enter` navigates and activates enabled non-separator items.

---

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001 (Menu Bar Parity)**: `build_studio_menus` MUST populate all additions listed in User Story 1 (`File`, `Edit`, `View`, `Run`, `Tools`, `Window`, `Help`) with valid GPUI `Action` bindings and live shortcuts from `StudioSettings`.
- **FR-002 (Plugin Menu Mounting)**: `Tools` menu MUST dynamically mount every enabled plugin's `[[menus]]` contributions grouped cleanly by plugin, plus `Reload All Plugins` and `Plugin Manager…`, executing safely within existing plugin sandbox permissions (Constitution Article II).
- **FR-003 (Deferred Menu Rebuild)**: Every menu bar rebuild triggered by settings changes, recent file updates, or plugin reload MUST defer `cx.set_menus(...)` via `cx.spawn`.
- **FR-004 (Reusable Context Menu Primitive)**: `crates/tul-ui/src/context_menu.rs` MUST provide a shared declarative context menu overlay (`ContextMenuItem`, `ContextMenuState`, `render_context_menu`) supporting icons, shortcut hints, separators, section headers, disabled state, danger state, keyboard navigation, and viewport edge clamping.
- **FR-005 (GPUI Overlay Invariants)**: `render_context_menu` MUST apply `.occlude()`, `.on_scroll(|_, _, cx| cx.stop_propagation())` on backdrop/surface, `.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())` on the menu card, `Escape` dismissal, outside-click dismissal, and `.id(...).test_support()`.
- **FR-006 (Single Active Context Menu)**: Only one context menu overlay MAY be open per window at a time; opening a new context menu replaces any existing open context menu.
- **FR-007 (Core Context Menus)**: `workspace.rs` (via host extension hook), `project_files.rs`, `file_editor/{mod.rs, code_view.rs}`, and `terminal.rs` MUST trigger `tul_ui::context_menu` with the complete item sets defined in User Story 2.
- **FR-008 (Secondary Context Menus)**: `diff_view.rs`, `search_replace.rs`, `debugger.rs`, `console.rs`, and `inspector.rs` MUST trigger `tul_ui::context_menu` with the contextual item sets defined in User Story 3.
- **FR-009 (100% Button Tooltip Coverage)**: Every interactive `Button::new` across `crates/tul-studio/src/studio/**/*.rs` MUST supply an informative `.tooltip(...)`, eliminating the 128 uncovered sites identified in User Story 4.
- **FR-010 (Dynamic Shortcut Hints in Tooltips)**: Controls mapped to command IDs MUST format tooltips via `tooltip_with_shortcut` reading `StudioSettings::effective_shortcut_by_id` so customized bindings reflect immediately.
- **FR-011 (Chrome & Status Bar Tooltips)**: `crates/tul-gpui/src/views/stack.rs` header/tab-close buttons and truncated tab titles, `#ide-global-status-bar` segments in `root.rs`, and compact `UiNode::Button`s in `git-studio-rs`, `tul-plan-rs`, and `acp-chat-go` MUST provide tooltips.
- **FR-012 (`tul-ctl` Inspectability)**: `#tul-context-menu` and its action rows MUST expose deterministic `.id(...).test_support()` identifiers so `libdevtuls` / `tul-ctl` can inspect open menus and click items programmatically.

### Non-Functional Requirements

- **NFR-001 (120fps Main-Thread Sanctity)**: Building menu bar definitions, context menus, and tooltips on the UI thread MUST NOT perform blocking filesystem I/O, synchronous LSP/DAP RPCs, or blocking `PluginManager` locks (use snapshots or `try_lock()`, per Constitution Article I).
- **NFR-002 (Theme Agnosticism)**: `tul_ui::context_menu` and tooltip surfaces MUST use semantic `Theme` tokens (`bg_elevated`, `bg_hover`, `text_primary`, `text_muted`, `danger`, etc.) and NEVER branch on theme identity.
- **NFR-003 (Zero Lint Regressions)**: `cargo run -p tul-lint -- --strict` MUST exit with `0 error(s), 0 warning(s)`.
- **NFR-004 (Test & WASM Build Cleanliness)**: `cargo test --workspace --lib` and offline WASM builds (`--offline --target wasm32-unknown-unknown --release`) MUST pass cleanly.
- **NFR-005 (Scope Discipline)**: Host `tul-gpui` MUST remain decoupled from `tul-studio` internals (using a trait/callback hook for extra tab context menu items rather than inverting crate dependencies).

### Key Entities

- **`ContextMenuItem` (`tul-ui`)**: Enum representing `Action { id, label, icon, shortcut, disabled, danger, on_select }`, `Separator`, or `SectionHeader(String)`.
- **`ContextMenuState` (`tul-ui`)**: Window/view-held state containing anchor `position: Point<Pixels>`, `items: Vec<ContextMenuItem>`, and focused index for keyboard navigation.
- **`PluginMenuContribution`**: Existing `PluginManifest` `[[menus]]` metadata mounted dynamically under `Tools` and dispatched via the workspace plugin command router.
- **`TooltipFormatter` (`tul-studio`)**: Helper (`tooltip_with_shortcut`) combining static action descriptions, destructive-action warnings, and `StudioSettings::effective_shortcut_by_id`.

---

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `build_studio_menus` exposes 100% of specified `File`, `Edit`, `View`, `Run`, `Tools` (including dynamic plugin `[[menus]]`), `Window`, and `Help` menu items, verified by unit tests.
- **SC-002**: 9 IDE context menu surfaces (Stack Tabs, Project Files File/Folder, Code Editor, Diff Viewer, Terminal, Search & Replace, Debugger sections, Console, UI Inspector) open via `#tul-context-menu`, clamp inside window bounds, and execute or dismiss cleanly via `Escape` or outside click.
- **SC-003**: Uncovered `Button::new` sites in `crates/tul-studio/src/studio/**/*.rs` drop from **128** to **0**, plus full tooltip coverage across `stack.rs` chrome, `#ide-global-status-bar`, and compact buttons in `git-studio-rs`, `tul-plan-rs`, and `acp-chat-go`.
- **SC-004**: `tul-lint --strict` passes with 0 errors/warnings and `cargo test --workspace --lib` passes 100%.

---

## Assumptions

- GPUI's native menu bar API (`cx.set_menus`) continues to require deferred invocation via `cx.spawn` when triggered inside `Entity::update` closures.
- Clipboard read/write operations use existing GPUI clipboard APIs (`cx.read_from_clipboard()` / `cx.write_to_clipboard()`).
- Destructive actions triggered from new context menus (`Delete…`, `Revert File`, `Clear Console`, `Close Window` with dirty files) reuse existing confirmation dialogs or safe non-blocking prompts rather than deleting silently.
- Existing `tul-plugin-abi` v2.1 `Button.tooltip` and `[[menus]]` manifest fields are sufficient without breaking changes to the WASM ABI.
