# Feature Specification: IDE & Plugin UI Polish, Design System Unification & Render Architecture Overhaul

**Feature Branch**: `008-ide-ui-polish-and-architecture`  
**Created**: 2026-12-16  
**Status**: Draft  
**Linked Plan / Tasks**: `P-33` / `T-130`, `T-131`, `T-132`, `T-133`, `T-134`  
**Audit Report**: [docs/ide-ui-taste-audit.md](file:///Users/madnerd/tul-rust/docs/ide-ui-taste-audit.md)  
**Input**: User request: "review entire ide(plugins and all) ui structure, tell me what has deen done with bad taste in a markdown doc, plan imporvements in a spec"

---

## User Scenarios & Testing *(mandatory)*

### User Story 1 — Overlay Safety, Focus & Accessibility Compliance (Priority: P0)

As a TulStudio user, I want every context menu, popover, and modal to isolate pointer/scroll events, anchor reliably to its trigger, dismiss on `Escape`, and expose accessible labels and comfortable hit targets (`>= 22px`), so overlays never drop clicks, bleed scrolls, or strand focus.

**Why this priority**: Broken context-menu click-through, stranded `ide-run-config-popover` alignment, broken `Escape` dismissal, and `16×16px` / unlabeled buttons directly degrade everyday reliability and fail `tul-ctl audit`.

**Independent Test**: Open `#tul-context-menu`, `#ide-run-config-popover` (with sandbox running and stopped), `#md-mermaid-lightbox`, and `FileEditorPanel` LSP overlays; test padding clicks, wheel scroll isolation, `Escape` dismissal, and run `tul-ctl audit --name studio --fail-on error` across all views.

**Acceptance Scenarios**:

1. **Given** `#tul-context-menu` is open over a scrollable editor, **When** I click menu padding or scroll the wheel inside `#tul-context-menu` / `#context-menu-backdrop`, **Then** clicks inside the card do not dismiss the menu and scroll events do not reach the underlying editor.
2. **Given** `#ide-run-config-popover`, `#tul-context-menu`, `#overflow-dropdown-menu`, `#md-mermaid-lightbox`, or `FileEditorPanel` LSP/hover overlays are open, **When** I press `Escape`, **Then** the active overlay closes cleanly without losing workspace keyboard usability.
3. **Given** `Stop` button visibility toggles in the topbar, **When** I open `#ide-run-config-popover`, **Then** the popover anchors cleanly relative to the Run Config trigger rather than drifting from a hardcoded `right: 130px`.
4. **Given** any stack tab or toolbar across `tul-studio` and `tul-gpui`, **When** audited by `tul-ctl audit`, **Then** tab close buttons meet `>= 22px` hit targets (or `MIN_HIT_TARGET_PX`), all 21+ icon-only buttons carry `.label(...)` + `.tooltip(...)`, and `tul-ui::overlay::modal_backdrop` + `tul-ui::icon_button` satisfy workspace invariants.

---

### User Story 2 — Semantic Theme Tokens & Design System Consolidation (Priority: P1)

As a user switching between dark (`Orbit`, `Executive`, `Nordic`, `Cyber`, plugin themes) and light (`Light`, `Retro`) themes, I want every status badge, toast, diff highlight, border, and hover surface to derive from semantic `Theme` tokens without theme-name layout branches, so no UI looks unreadable on Light/Retro or leaks Orbit blue into theme-pack themes.

**Why this priority**: Eliminates 238 hardcoded colors, 7 `is_retro`/`is_orbit` layout branches in `stack.rs`, and Light/Retro legibility bugs while reviving `tul-ui` as the single design-system source of truth.

**Independent Test**: Cycle across all 6 built-in themes and all 6 `theme-pack-rs` themes (`tul-ctl matrix --themes orbit,light,retro --contrast`) and verify zero contrast failures, zero Orbit blue leaks in plugin themes, and zero `is_retro`/`is_orbit` branches in `stack.rs`.

**Acceptance Scenarios**:

1. **Given** `tul_gpui::Theme`, **When** inspected, **Then** it provides semantic status/surface/chrome tokens (`success`, `warning`, `danger`, `info`, `bg_hover`, `bg_elevated`, `text_muted`, `tab_border_width`, `tab_gap`, `tab_indicator_style`) and removes `is_retro` / `is_orbit` booleans from view layout logic.
2. **Given** `ThemeId::Light` or `ThemeId::Retro` is active, **When** toasts, LSP diagnostics, search diff lines, and Mermaid error banners render, **Then** all foreground/background pairs pass `tul-ctl audit --contrast` without neon or washed-out pastel RGB literals.
3. **Given** a `theme-pack-rs` theme is active, **When** editor, header, active tab, and active stack border render, **Then** expanded `ThemeContribution` overrides apply consistently with zero Orbit blue bleed.
4. **Given** `tul-ui` tokens (`FONT_XS..FONT_L`, `RADIUS_*`, `GAP_*`, `PAD_*`) and `tul_ui::overlay`, **When** `tul-studio` panels render, **Then** shared tokens and primitives replace ad-hoc font/radius magic numbers and dead `tul-style` duplication is pruned or unified.

---

### User Story 3 — Layout Declutter, IDE Density & Chrome Unification (Priority: P1)

As a developer opening TulStudio to write and debug code, I want a focused IDE default layout with compact workstation tab proportions, a single unified bottom status bar, clean toolbars, and working Settings search across all category tabs, so screen space goes to code rather than empty docks and stacked bars.

**Why this priority**: Directly fixes the "consumer card app + 3 stacked status bars" first impression.

**Independent Test**: Launch TulStudio with default layout, verify center workspace shows a clean Welcome/Quick Actions view (when no files are open), right Inspector/State dock starts collapsed or compact until needed, only one bottom status bar is visible globally, and searching in Settings works under every category tab.

**Acceptance Scenarios**:

1. **Given** a fresh TulStudio workspace launch, **When** `studio_default_layout()` mounts, **Then** the center editor stack is prioritized (`>= 70%` width), Sandbox in the left dock is closeable, empty center stack renders a useful Welcome / Quick Actions screen, and Orbit `tab_height`/`radius_panel` use dense workstation proportions (`<= 36px` / `<= 10px`).
2. **Given** Terminal, FileEditor, and ScriptEditor are open, **When** looking at the bottom of the IDE, **Then** there is a single unified `ide-global-status-bar` displaying global status + active editor context (Ln/Col, indent, LSP, wrap) rather than 2–3 stacked status bars.
3. **Given** `SettingsPanel` is open on any category tab (`Appearance`, `Editor`, `Completions`, etc.), **When** I type in the search input, **Then** matching settings across categories filter cleanly (and the nested double-bordered `top_bar` + `panel_toolbar` is collapsed into one clean header).
4. **Given** `DebuggerPanel` and `FileEditorPanel`, **When** rendered, **Then** `DebuggerPanel` removes the redundant inner 34px vertical rail, and `FileEditorPanel` groups secondary actions cleanly without cramming 10+ buttons into one toolbar row.

---

### User Story 4 — Plugin ABI v2.1 & Plugin UX Overhaul (Priority: P1)

As a user interacting with plugins (`git-studio-rs`, `tul-plan-rs`, `acp-chat-go`, `go-lang-rs`, `theme-pack-rs`), I want plugin panels to feel native, compact, and safe—with inline text inputs that preserve values, proper segmented tabs, semantic badges/tones, confirmation on destructive Git actions, working `go-lang-rs` menu commands, and zero ID collisions.

**Why this priority**: Fixes broken/dangerous plugin UIs and eliminates the ABI bottlenecks forcing plugins into walls of buttons.

**Independent Test**: Open `git-studio-rs`, `tul-plan-rs`, `acp-chat-go`, and `go-lang-rs` menu commands; verify filter inputs retain text on Enter, `Segmented` tabs replace wrapping button rows, `Discard`/`Delete Branch`/`Drop Stash` require confirmation, `acp-chat-go` tool code blocks expand without ID collisions, and `go.test`/`go.vet`/`go.debug` execute when triggered.

**Acceptance Scenarios**:

1. **Given** `UiNode::TextInput`, **When** rendered inline inside a `Row` or `Column`, **Then** it renders as a compact inline input honoring `value` and `submit_on_enter` / `clear_on_submit` rather than a full-width chat-composer footer that wipes text on Enter; `acp-chat-go` opts into composer styling explicitly.
2. **Given** `UiNode::Text` inside `UiNode::Row`, **When** rendered, **Then** text shrinks/truncates cleanly without claiming `.w_full()` and breaking sibling badges or `justify: "between"` headers; `Row.pad` and `Row.justify` (`start`/`center`/`end`/`between`) are honored.
3. **Given** `tul-plugin-abi` `UiNode`, **When** extended, **Then** it provides semantic `Tone` (`Neutral`, `Accent`, `Success`, `Warning`, `Danger`), `Segmented` tabs, `Tooltip` / `Icon`, `Spacer`, and `EmptyState` icon customization (removing hardcoded `IconName::Bot` across non-chat plugins), plus unique `CodeBlock` fallback IDs.
4. **Given** `git-studio-rs`, **When** clicking `Discard`, `Delete Branch`, or `Drop Stash`, **Then** an explicit inline confirmation step prevents accidental data loss; empty/loading states render cleanly and flush edge-to-edge toolbars match native panels.
5. **Given** `tul-plan-rs`, **Then** it resolves `tul-plan` dynamically (PATH / workspace binary lookup instead of hardcoded `./target/debug/tul-plan`), renders non-wrapping `Segmented` tabs, and provides empty/dismissible error states on all tabs.
6. **Given** `go-lang-rs`, **Then** dead `render()`/`on_event()` UI is removed (since `panels = false`) and `on_command()` implements `go.test`, `go.vet`, and `go.debug`.

---

### User Story 5 — Monolith `render()` Decomposition & Domain-Scoped Observers (Priority: P2)

As a maintainer and performance-conscious user, I want `file_editor.rs` and oversized panels split into clean single-purpose submodules, zero synchronous `std::fs` I/O inside `render()` or UI handlers (`0` `tul-lint` `W003` warnings), and scoped domain observations so editing or running tests doesn't trigger full-IDE re-render storms.

**Why this priority**: Restores architectural maintainability, guarantees Constitution Article I (120fps sanctity), and brings `tul-lint --strict` to 0 errors AND 0 warnings.

**Independent Test**: Run `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo run -p tul-lint -- --strict` and verify `0 error(s), 0 warning(s)`; confirm `file_editor.rs` is decomposed into focused submodules under `panels/file_editor/`.

**Acceptance Scenarios**:

1. **Given** `crates/tul-studio/src/studio/panels/file_editor/`, **When** inspected, **Then** `file_editor.rs` (4,567 LOC) is split into clean submodules (`mod.rs`, `code_view.rs`, `diff_view.rs`, `markdown_view.rs`, `lsp_overlays.rs`), with `save_file`, LSP disk reloads, and `search_replace.rs` diff generation moved off `render()` / UI-thread sync I/O onto background tasks with temp-file cleanup.
2. **Given** `StudioRootView` and panels currently observing full `StudioState`, **When** refactored, **Then** panels observe fine-grained domain entities (`editor_domain`, `project_domain`, `debug_domain`, `chrome_domain`, `perf_domain`) and `codegen.rs` gates regeneration on `script_revision`.
3. **Given** `cargo run -p tul-lint -- --strict`, **When** executed across the workspace, **Then** it exits `0` with **0 errors and 0 warnings**.

---

### Edge Cases

- **Backwards-compatible plugin JSON/ABI**: Extending `UiNode` and `ThemeContribution` uses `#[serde(default)]` / additive variants so existing `.wasm` plugins deserialize cleanly while upgraded plugins opt into new primitives.
- **Popout windows**: Overlay fixes (`#tul-context-menu`, `#overflow-dropdown-menu`) apply identically to `WorkspaceView` and `PopoutWorkspaceView`.
- **Keyboard focus**: Pressing `Escape` in any overlay restores focus cleanly to the previously active editor/panel without triggering unintended actions.

---

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001 (Overlay Isolation & Escape)**: `#tul-context-menu`, `#context-menu-backdrop`, `#ide-run-config-popover`, `#overflow-dropdown-menu`, and `FileEditorPanel` overlays MUST implement `.occlude()`, `.on_scroll(|_, _, cx| cx.stop_propagation())`, card `.on_mouse_down` stop-propagation, dynamic trigger anchoring, and `Escape` dismissal.
- **FR-002 (Hit Targets & Accessibility)**: Stack tab close buttons MUST meet `>= 22px` hit targets; all icon-only buttons in `tul-studio` and `tul-ui::icon_button` MUST specify `.label(...)` and `.tooltip(...)`.
- **FR-003 (Semantic Theme Tokens)**: `tul_gpui::Theme` MUST expose semantic status (`success`, `warning`, `danger`, `info`), surface (`bg_hover`, `bg_elevated`, `text_muted`), and chrome-layout tokens (`tab_border_width`, `tab_gap`, `tab_indicator_style`) across all built-in themes, eliminating `is_retro`/`is_orbit` branching in `stack.rs`.
- **FR-004 (Expanded Plugin Theme Surface)**: `ThemeContribution` in `tul-plugin-abi` MUST cover editor, header, active tab, and active-stack border tokens so `theme-pack-rs` themes apply end-to-end.
- **FR-005 (Layout & Chrome Unification)**: Default layout MUST center-focus editors, make Sandbox closeable, provide an empty-workspace Welcome screen, unify bottom status info into `ide-global-status-bar`, remove nested `settings.rs` double toolbars, and make Settings search work across all category tabs.
- **FR-006 (Plugin `UiNode` & Host Fixes)**: `plugin_panel.rs` MUST fix `UiNode::TextInput` inline rendering & `value` preservation, `UiNode::Text` flex sizing inside `Row`, `Row.pad`/`Row.justify`, unique `CodeBlock` IDs, and customizable `EmptyState` icons; `tul-plugin-abi` MUST add `Tone`, `Segmented`, and `Tooltip`/`Icon` primitives.
- **FR-007 (Plugin UX & Safety)**: `git-studio-rs` MUST gate destructive Git actions behind confirmation and provide loading/empty states; `tul-plan-rs` MUST resolve `tul-plan` portably and use `Segmented` tabs; `acp-chat-go` MUST sync its Go `UiNode` struct and avoid composer bar clipping; `go-lang-rs` MUST remove dead UI and implement `on_command()` for `go.test`/`go.vet`/`go.debug`.
- **FR-008 (Architecture & Zero `W003`)**: `file_editor.rs` MUST be split into submodules, all sync `std::fs` I/O inside `render()` and UI click handlers MUST move to background tasks, and `StudioState` observers MUST be domain-scoped.

### Non-Functional Requirements

- **NFR-001 (120fps Main-Thread Sanctity)**: Zero `W003` blocking `std::fs` warnings in `tul-lint --strict` and bounded domain re-renders during typing/debugging/testing.
- **NFR-002 (Contrast & Audit Compliance)**: `tul-ctl audit --name studio --contrast --fail-on error` MUST pass with 0 errors across `Orbit`, `Light`, and `Retro` themes.
- **NFR-003 (Clean Build & Tests)**: `cargo test --workspace --lib`, `--offline` WASM plugin builds, and `cargo run -p tul-lint -- --strict` MUST exit `0`.

---

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo run -p tul-lint -- --strict` exits `0` with **0 errors and 0 warnings**.
- **SC-002**: `tul-ctl audit --name studio --contrast --fail-on error` passes with **0 errors** across `Orbit`, `Light`, and `Retro`.
- **SC-003**: `stack.rs` contains **0** `is_retro` / `is_orbit` branches; `tul-studio` & `tul-gpui` replace Light/Retro-breaking hardcoded RGBs with semantic `Theme` tokens; `tul-ui::overlay` and `tul-ui::icon_button` are compliant and actively used (with dead `tul-style` duplication removed or consolidated).
- **SC-004**: Every file under `crates/tul-studio/src/studio/panels/` stays modular (`file_editor` split into `< 1,000` LOC submodules).
- **SC-005**: All 5 plugins build cleanly (`--offline` for Rust WASM, Go build for `acp-chat-go`) and pass functional smoke checks.
