# Tasks: IDE & Plugin UI Polish, Design System Unification & Render Architecture Overhaul

**Spec**: [spec.md](file:///Users/madnerd/tul-rust/specs/008-ide-ui-polish-and-architecture/spec.md) | **Plan**: [plan.md](file:///Users/madnerd/tul-rust/specs/008-ide-ui-polish-and-architecture/plan.md) | **Plan ID**: `P-33`

---

## Phase 1 — Overlays, Focus & Accessibility (`T-130`, Priority: P0)

- [x] **T-130**: Fix overlay occlusion/scroll-bleed/Escape handling and hit-target/a11y gaps:
  - `crates/tul-gpui/src/views/workspace.rs`: add `.occlude()`, `.on_scroll` propagation guard, and `.on_mouse_down` stop-propagation on `#tul-context-menu` & `#context-menu-backdrop`; add `Escape` dismissal for context menu and overflow menu
  - `crates/tul-studio/src/studio/root.rs`: anchor `#ide-run-config-popover` dynamically to its trigger and dismiss on `Escape`
  - `crates/tul-studio/src/studio/panels/file_editor.rs`: add `.track_focus(...)` and `Escape` dismissal for `lsp_overlay`, `diff_hover_popover`, and `mermaid_lightbox`
  - `crates/tul-gpui/src/views/stack.rs`: raise tab close button hit target to `>= 22×22px`
  - `crates/tul-ui/src/{controls.rs, overlay.rs}` & `tul-studio` panels: fix `tul_ui::icon_button` & `modal_backdrop` invariants, and add `.label(...)` + `.tooltip(...)` to all 21 unlabeled icon-only buttons (`debugger.rs`, `script_editor.rs`, `inspector.rs`, `console.rs`, `settings.rs`)
  - **Verify**: `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test --workspace --lib` and `tul-ctl audit --name studio --fail-on error`

## Phase 2 — Semantic Theme Tokens & Design System Consolidation (`T-131`, Priority: P1)

- [x] **T-131**: Unify semantic `Theme` tokens, remove theme-identity layout branches, and expand `ThemeContribution`:
  - `crates/tul-gpui/src/{theme.rs, views/stack.rs}`: add semantic status/surface/chrome tokens (`success`, `warning`, `danger`, `info`, `bg_hover`, `bg_elevated`, `text_muted`, `tab_border_width`, `tab_gap`, `tab_indicator_style`) and remove all 7 `is_retro`/`is_orbit` branches from `stack.rs`
  - Replace Light/Retro-breaking hardcoded `rgb()`/`rgba()` literals across `workspace.rs`, `file_editor.rs`, `script_editor.rs`, `debugger.rs`, `plugin_panel.rs`, etc.
  - Standardize font & radius tokens in `tul-ui`, adopt `tul_ui::overlay` in `command_palette.rs`/`settings.rs`, and clean up dead `tul-style` duplication
  - Expand `ThemeContribution` in `crates/tul-plugin-abi/src/lib.rs` and `plugin_panel.rs` so `theme-pack-rs` overrides editor/header/active-tab/border tokens cleanly
  - **Verify**: `tul-ctl matrix --name studio --themes orbit,light,retro --contrast` and `cargo test --workspace --lib`

## Phase 3 — Layout Declutter, IDE Density & Chrome Unification (`T-132`, Priority: P1)

- [x] **T-132**: Declutter default layout, compact Orbit chrome, unify bottom status bars, and fix Settings UX:
  - `crates/tul-studio/src/studio/layout.rs` & `theme.rs`: tighten Orbit `tab_height`/`radius_panel` to dense IDE proportions, make left-dock Sandbox closeable, keep empty right-dock Inspector collapsed until connected, and add a Welcome / Quick Actions empty state in the center editor stack
  - Merge `terminal.rs`, `file_editor.rs`, and `script_editor.rs` per-panel status strips into `ide-global-status-bar` (`root.rs`)
  - Fix nested `top_bar` + `panel_toolbar` in `settings.rs` and make `settings-kb-search` filter across all category tabs
  - Remove `debugger.rs` redundant inner `left_rail` and standardize `panel_toolbar` / `tul_ui::empty_state` across `inspector.rs`, `state_inspector.rs`, `launcher.rs`, and `search_replace.rs`
  - **Verify**: `cargo test -p tul-studio --lib` and live `tul-ctl layout` / `tul-ctl audit --name studio`

## Phase 4 — Plugin ABI v2.1 & Plugin UX Overhaul (`T-133`, Priority: P1)

- [x] **T-133**: Fix host `UiNode` rendering bugs, expand `tul-plugin-abi`, and polish all plugins:
  - `crates/tul-studio/src/studio/panels/plugin_panel.rs`: fix `UiNode::TextInput` inline mode + `value` preservation + explicit submit-clear behavior, fix `UiNode::Text` flex sizing inside `Row`, honor `Row.pad` / `Row.justify`, use unique fallback IDs on `CodeBlock`, pass toast severity, and allow custom `EmptyState` icons
  - `crates/tul-plugin-abi/src/lib.rs` & `crates/tul-plugin-sdk/src/lib.rs`: add semantic `Tone`, `UiNode::Segmented`, `UiNode::Spacer`, `Tooltip`/`Icon` metadata, and shared `txt`/`segmented` builders
  - `plugins/git-studio-rs`: add confirmation before destructive `discard`/`delete-branch`/`drop-stash`, clean up 5-control row clutter, add loading/empty states, and remove floating 6px root padding
  - `plugins/tul-plan-rs`: resolve `tul-plan` portably, switch fake tab buttons to `Segmented`, add empty/dismissible error states, and remove floating 6px root padding
  - `plugins/acp-chat-go`: sync Go `UiNode` mirror struct, fix overflowing composer action bar, and assign unique IDs to tool-call `CodeBlock`s
  - `plugins/go-lang-rs`: remove dead `render()`/`on_event()` UI and implement `on_command()` for `go.test`, `go.vet`, and `go.debug`
  - **Verify**: `cargo test --workspace --lib`, `--offline` WASM builds for Rust plugins, and Go WASM build for `acp-chat-go`

## Phase 5 — Monolith Decomposition & Zero `W003` (`T-134`, Priority: P2)

- [x] **T-134**: Decompose `file_editor.rs`, eliminate sync `std::fs` I/O in UI paths, and scope `StudioState` observers:
  - Split `crates/tul-studio/src/studio/panels/file_editor.rs` (4.5k LOC) into `panels/file_editor/{mod.rs, code_view.rs, diff_view.rs, markdown_view.rs, lsp_overlays.rs}`
  - Move `save_file`, LSP disk reloads, and `search_replace.rs` diff generation off `render()` / UI click handlers onto `cx.background_executor()` with temp-file cleanup on `Drop`
  - Migrate `StudioRootView` and the 11 panels from `cx.observe(&studio)` to domain entities (`editor_domain`, `project_domain`, `debug_domain`, `chrome_domain`, `perf_domain`) and gate `codegen.rs` on `script_revision`
  - **Verify**: `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo run -p tul-lint -- --strict` passes with **0 errors and 0 warnings**, and `cargo test --workspace --lib` passes
