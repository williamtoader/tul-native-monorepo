# Tasks: Menu Bar Menus, Context Menus, and Tooltips

**Input**: Design documents in `/specs/009-menus-context-menus-and-tooltips/`  
**Prerequisites**: [spec.md](./spec.md), [plan.md](./plan.md)  
**Plan Tracking**: `tul-plan` **P-34** (`T-135` – `T-139`)

---

## Phase 1: Foundational Infrastructure — Context Menu Primitive & Tooltip Helpers (`T-135`, Priority: P0)

**Goal**: Establish the reusable, viewport-clamped `tul_ui::context_menu` primitive and dynamic keybinding-aware tooltip helpers so all subsequent menu, context menu, and tooltip tasks share one compliant implementation.

- [x] **T-135.1** Create `crates/tul-ui/src/context_menu.rs` and export from `crates/tul-ui/src/lib.rs` (`ContextMenuItem`, `ContextMenuState`, viewport clamping within `8px` bounds, `ArrowUp`/`ArrowDown`/`Enter`/`Escape` keyboard navigation).
- [x] **T-135.2** Enforce GPUI overlay invariants inside `render_context_menu` (`.occlude()`, `.on_scroll(|_, _, cx| cx.stop_propagation())` on backdrop + card, `.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())` on card, `.id(...).test_support()` on `#tul-context-menu` and rows, semantic `Theme` tokens).
- [x] **T-135.3** Add unit tests in `crates/tul-ui/src/context_menu.rs` verifying bottom/right edge clamping, disabled/separator skipping during keyboard navigation, and empty/action rendering.
- [x] **T-135.4** Create `crates/tul-studio/src/studio/tooltip.rs` (`tooltip_with_shortcut`, `tooltip_destructive`) formatting live bindings from `StudioSettings::effective_shortcut_by_id` + unit tests for bound, rebound, and unbound command IDs.

**Checkpoint**: `cargo test -p tul-ui --lib && cargo test -p tul-studio --lib tooltip` passes.

---

## Phase 2: User Story 1 — Native Menu Bar Completeness & Plugin `[[menus]]` Mounting (`T-136`, Priority: P0)

**Goal**: Deliver complete `File`, `Edit`, `View`, `Run`, `Tools` (dynamically mounting plugin `[[menus]]`), `Window`, and `Help` macOS menus with deferred updates and live action dispatch.

- [x] **T-136.1** [US1] Declare GPUI actions in `crates/tul-studio/src/studio/actions.rs` for new `File`, `Edit`, `View`, `Run`, `Tools` (`ReloadAllPlugins`, `OpenPluginManager`, `TriggerPluginMenuItem`), `Window`, and `Help` commands.
- [x] **T-136.2** [US1] Extend `build_studio_menus` in `crates/tul-studio/src/studio/menus.rs`:
  - `File`: `New File…`, `Save All`, `Revert File`, `Reopen Closed Tab`, `Close All Tabs`, `Recent Projects / Files` submenu, `Reveal in Finder`.
  - `Edit`: `Find in Workspace…`, `Replace in Workspace…`, `Go to Line…`, `Toggle Line Comment`, `Format Document`, `Go to Definition`, `Find References`, `Rename Symbol`, `Code Actions…`.
  - `View`: `Panels` submenu additions (`Terminal`, `Welcome`, plugin panels `Git Studio`, `TulPlan`, `ACP Chat`), `Toggle Document Outline`, `Toggle Left / Bottom / Right Dock`, `Maximize / Restore Active Stack`, `Zoom In / Zoom Out / Reset Font Size`.
  - `Run`: `Run Active Configuration`, `Debug Active Context`, `Stop Active Process`, `Edit Run Configurations…`, `New Terminal Shell`.
  - `Tools`: dynamic grouped plugin `[[menus]]` (`go.test`, `go.vet`, `go.debug`, `tul_plan.open`, `git_studio.open`, etc.), separator, `Reload All Plugins`, `Plugin Manager…`.
  - `Window` & `Help`: `Minimize`, `Zoom`, `Popout Active Stack`, `Close Window`, `Keyboard Shortcuts Reference`, `Command Palette…`, `Workspace Diagnostics`.
- [x] **T-136.3** [US1] Wire all new action handlers and recent-items/plugin-menu snapshot helpers in `crates/tul-studio/src/studio/root.rs`, ensuring all menu rebuilds defer `cx.set_menus()` via `cx.spawn`.
- [x] **T-136.4** [US1] Add unit tests in `crates/tul-studio/src/studio/menus.rs` validating top-level menu structure, plugin `[[menus]]` mounting under `Tools`, and live shortcut formatting.

**Checkpoint**: `cargo test -p tul-studio --lib menus` and `cargo run -p tul-lint -- --strict` pass.

---

## Phase 3: User Story 2 — Core Surface Context Menus (`T-137`, Priority: P0)

**Goal**: Enable single-slot right-click context menus across Stack Tabs, Project Files tree, Code Editor, and Terminal.

- [x] **T-137.1** [US2] Wire single active context menu coordination between `StudioRoot` and `crates/tul-gpui/src/views/workspace.rs` so opening any menu closes any prior menu cleanly.
- [x] **T-137.2** [US2] Upgrade `#tul-context-menu` in `crates/tul-gpui/src/views/workspace.rs` to use `tul_ui::context_menu`, add `Close Tabs to the Right`, `Close Saved Tabs`, `Split Right`, `Split Down`, `Maximize / Restore Stack`, and expose a host contributor hook so `tul-studio` adds `Copy Path`, `Copy Relative Path`, and `Reveal in Project Tree`.
- [x] **T-137.3** [US2] Add File (`Open`, `Open to Side`, `Reveal in Finder`, `Copy Path`, `Copy Relative Path`, `Rename…`, `Duplicate`, `Delete…`, `View Git Diff`, `Find in Folder…`) and Folder (`New File…`, `New Folder…`, `Find in Folder…`, `Open Terminal Here`, `Expand All`, `Collapse All`, `Copy Path`, `Reveal in Finder`, `Refresh Tree`, `Rename…`, `Delete…`) context menus to `crates/tul-studio/src/studio/panels/project_files.rs`.
- [x] **T-137.4** [US2] Add Code Editor right-click context menu (`Go to Definition`, `Find References`, `Rename Symbol`, `Code Actions…`, `Cut`, `Copy`, `Paste`, `Select All`, `Toggle Breakpoint`, `Run to Cursor`, `Toggle Soft Wrap`, `Format Document`, `Reveal in Project Tree`, `Copy File Path`) in `crates/tul-studio/src/studio/panels/file_editor/{mod.rs, code_view.rs}`.
- [x] **T-137.5** [US2] Add Terminal right-click context menu (`Copy Selection`, `Paste`, `Select All`, `Clear Terminal`, `New Shell Tab`, `Send Ctrl+C`, `Close Session`) in `crates/tul-studio/src/studio/panels/terminal.rs` when PTY `mouse_reporting` is off or on `Shift+Right-Click`.

**Checkpoint**: Core panels open `#tul-context-menu` via right-click, execute actions without main-thread FS/LSP blocking, and pass `cargo test --workspace --lib`.

---

## Phase 4: User Story 3 — Secondary Panel Context Menus (`T-138`, Priority: P1)

**Goal**: Complete context-menu parity across Diff Viewer, Search & Replace, Debugger, Console, and UI Inspector.

- [x] **T-138.1** [P] [US3] Add Diff Viewer right-click context menu (`Go to Definition`, `Open File at Line`, `Copy Line / Hunk`, `Toggle Unified / Split`, `Toggle Git Blame`) in `crates/tul-studio/src/studio/panels/file_editor/diff_view.rs`.
- [x] **T-138.2** [P] [US3] Add Search & Replace results right-click context menu (`Open File`, `Open Diff Preview`, `Replace in This File`, `Copy Path`, `Copy Matched Line`, `Exclude Folder`) in `crates/tul-studio/src/studio/panels/search_replace.rs`.
- [x] **T-138.3** [P] [US3] Add Debugger section-specific right-click context menus in `crates/tul-studio/src/studio/panels/debugger.rs` for Variables/Watches (`Copy Value`, `Copy Expression`, `Add to Watch` / `Remove Watch`, `Expand / Collapse`), Breakpoints (`Go to Source`, `Edit Condition…`, `Enable / Disable`, `Remove`), and Call Stack (`Go to Source`, `Copy Stack Trace`).
- [x] **T-138.4** [P] [US3] Add Console right-click context menu (`Copy Line`, `Copy All Logs`, `Filter by Level`, `Clear Console`) in `crates/tul-studio/src/studio/panels/console.rs`.
- [x] **T-138.5** [P] [US3] Add UI Inspector right-click context menu (`Copy Rust Locator`, `Copy Element ID`, `Add Click Step`, `Add Visible Assertion`, `Add Text Assertion`, `Highlight in Sandbox`) in `crates/tul-studio/src/studio/panels/inspector.rs`.

**Checkpoint**: All 5 secondary panels render context menus via `tul_ui::context_menu` and pass `tul-lint --strict` and `cargo test --workspace --lib`.

---

## Phase 5: User Story 4 — Full Tooltip Coverage & End-to-End Verification (`T-139`, Priority: P1)

**Goal**: Eliminate all 128 uncovered `Button::new` sites in `tul-studio`, cover `stack.rs` chrome, `#ide-global-status-bar`, and WASM plugin compact buttons, and run full verification.

- [x] **T-139.1** [P] [US4] Add `.tooltip(...)` (via `tooltip_with_shortcut` / `tooltip_destructive` where applicable) to uncovered `Button::new` controls in high-count panels: `settings.rs` (30), `debugger.rs` (11), `preview.rs` (11), `launcher.rs` (10), `script_editor.rs` (9).
- [x] **T-139.2** [P] [US4] Add `.tooltip(...)` to uncovered `Button::new` controls in remaining panels: `inspector.rs` (8), `terminal.rs` (8), `command_palette.rs` (6), `perf.rs` (6), `file_editor/mod.rs` (3), `file_editor/lsp_overlays.rs` (3), `plugin_panel.rs` (4), `trace.rs` (4), `root.rs` (4), `search_replace.rs` (3), `state_inspector.rs` (3), `welcome.rs` (3), `codegen.rs` (1), `console.rs` (1).
- [x] **T-139.3** [P] [US4] Add `.tooltip(...)` to non-button chrome in `crates/tul-gpui/src/views/stack.rs` (`popout-*`, `min-*`, `max-*`, `close-*`, `overflow-*`, `tab-close-*`, and truncated tab titles) and `#ide-global-status-bar` indicators in `crates/tul-studio/src/studio/root.rs`.
- [x] **T-139.4** [P] [US4] Add ABI v2.1 `tooltip` fields to compact/icon `UiNode::Button` controls in `plugins/git-studio-rs`, `plugins/tul-plan-rs`, and `plugins/acp-chat-go`, and rebuild all WASM plugins (`--offline --target wasm32-unknown-unknown --release` / `GOOS=wasip1 GOARCH=wasm go build -buildmode=c-shared -o plugin.wasm .`).
- [x] **T-139.5** [US4] Final verification gate: confirm zero uncovered `Button::new` calls in `crates/tul-studio/src/studio/`, run `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo run -p tul-lint -- --strict && DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test --workspace --lib`, run `tul-ctl` live smoke check on menus/context menus, and close out `P-34` in `tul-plan`.

---

## Dependencies & Execution Order

1. **Phase 1 (`T-135`)** blocks Phases 3 and 4 (`tul_ui::context_menu`) and informs Phase 5 (`tooltip.rs`), though **Phase 2 (`T-136`)** can run independently or immediately after Phase 1.
2. **Phase 3 (`T-137`)** depends on Phase 1 and Phase 2 actions (`actions.rs` shared handlers).
3. **Phase 4 (`T-138`)** depends on Phase 1; sub-items `T-138.1`–`T-138.5` are independent and parallelizable across panel files.
4. **Phase 5 (`T-139`)** depends on `tooltip.rs` from Phase 1 and final action/command IDs from Phases 2–4; sub-items `T-139.1`–`T-139.4` are parallelizable by module before `T-139.5` final verification.
