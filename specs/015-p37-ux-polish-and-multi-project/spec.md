# Feature Specification: P-37 UX Polish, Stack Policies & Multi-Project Windows

**Feature Branch**: `015-p37-ux-polish-and-multi-project`

**Created**: 2026-12-24

**Status**: Active

**Input**: User request: "draft a spec then do the tickets in p-37" plus steering: drop 3D retro bevels completely if unnecessary complexity (`T-194`), use one unified method of rendering tab text for all tabs (`T-188`), and keep Retina tab titles razor-sharp (see [research.md](./research.md)).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Stack Split & Tab-Drop Policies (Priority: P1)

Layout authors and applications (`tul-studio`, `tul-paint`) need declarative stack policies in the layout schema so fixed sidebars cannot be split in forbidden directions (or at all) and dedicated headless toolbars cannot receive dropped tabs from other stacks.

**Why this priority**: Prevents users from accidentally breaking IDE sidebar geometry (`tul-studio` left/right sidebars) or polluting headless tool palettes (`tul-paint` toolstrip) during drag-and-drop or context-menu splits.

**Independent Test**: Construct a layout with `disableSplit`, `disabledSplitDirections`, and `disableTabDrop`; verify core `execute_drop`, GPUI drop previews, and `split_tab` enforce them and serialize cleanly to JSON.

**Acceptance Scenarios**:

1. **Given** a stack with `disableSplit: true` (such as `tul-studio` left and right sidebars), **When** a user attempts to split it via drag-and-drop edge zones or tab context menu ("Split Right" / "Split Down"), **Then** splitting is prevented, context-menu split items are disabled, and dragging another stack's tab onto it falls back to `Center` docking (if tab drops are allowed).
2. **Given** a stack with `disabledSplitDirections: ["left", "right"]`, **When** a user drags a tab to the left or right edge, **Then** no split preview is shown and `execute_drop` returns `None`, while top and bottom splits remain allowed.
3. **Given** a stack with `disableTabDrop: true` (such as `tul-paint`'s headless tools sidebar), **When** a user drags a tab from another stack or an external config onto its header or body, **Then** drop previews return `None` and `execute_drop` rejects the drop, while same-stack `TabInsert` reordering remains allowed.

---

### User Story 2 - Unified Tab Typography, Vertical Tab Geometry & Retro Theme Cleanup (Priority: P1)

Users switching between horizontal and vertical tabs (and across themes) need identical font weight and crispness across all tab titles, consistent tab spacing (`tab_gap`), matching close-button padding, and zero dead/unused retro bevel configuration.

**Why this priority**: Directly addresses visual inconsistencies in tab chrome (`T-188`, `T-192`, `T-193`) and eliminates dead ABI/theme complexity per user direction (`T-194`).

**Independent Test**: Verify CoreText `1×`/`2×` exact device-pixel dimensions, Left/Right rotation orientation, `400` vs `600` weight distinction, and fringe-free `[b, g, r, 0]` transparent pixels in `crates/tul-gpui/src/views/tab_text.rs`; confirm vertical tab strip uses `theme.tab_gap` and tab axis padding matches horizontal tabs; confirm `retro_bevel_*` fields are completely removed from `tul-gpui`, `tul-plugin-abi`, `tul-studio`, and `theme-designer-rs`.

**Acceptance Scenarios**:

1. **Given** any horizontal or vertical tab, **When** `render_tab` renders its title, **Then** BOTH use the single unified `1:1` physical-pixel CoreText + CoreGraphics `RenderImage` pipeline on macOS (or `SvgSize::ExactSize` `1:1` fallback elsewhere) with font-smoothing dilation disabled, device-pixel-snapped coordinates, and macOS native San Francisco (`400` inactive / `600` active) fallback — matching weight and crispness across orientations without Retina blur.
2. **Given** a theme with `tab_gap` set (e.g., Orbit `6.0`), **When** rendering a vertical tab strip, **Then** the vertical strip applies `theme.tab_gap` instead of a hardcoded `4.0`.
3. **Given** a closeable vertical tab, **When** rendered alongside closeable horizontal tabs, **Then** both use symmetric axis padding (`leading: 10.0`, `trailing: 5.0` if closeable else `10.0`) and `gap: 4.0`.
4. **Given** the user's decision to drop 3D retro bevels, **When** compiling themes, plugins, and `theme-designer-rs`, **Then** no `retro_bevel_light`, `retro_bevel_dark`, or `retro_bevel_enabled` fields, validation, or UI switches remain.

---

### User Story 3 - Auto-Expanding Textareas for Plugin Inputs (Priority: P1)

Users typing multi-line tasks, notes, feedback details, or ACP chat prompts inside plugins need inputs that automatically grow vertically as they type rather than scrolling horizontally on a single line.

**Why this priority**: Improves daily ergonomics across `tul-plan-rs`, `feedback-steer-rs`, and `acp-chat-go` without losing keyboard submit speed.

**Independent Test**: Serialize `UiNode::TextArea` in `tul-plugin-abi`, verify `PluginPanelView` submit gating for all `(submit_on_enter, secondary, shift)` combinations, rebuild all 3 plugin WASMs, and run plugin + host tests.

**Acceptance Scenarios**:

1. **Given** a plugin emits `UiNode::TextArea` with `min_rows`, `max_rows`, and `submit_on_enter`, **When** rendered by `PluginPanelView`, **Then** it mounts a `gpui_kit::component::input::TextareaState` with `.soft_wrap(true)` and `.auto_grow(min_rows, max_rows)` and keeps optional submit buttons bottom-aligned.
2. **Given** `submit_on_enter: true` (`quick-add-task`, `quick-add-note`, `feedback-title`, `chat-input`), **When** the user presses `Enter` or `Cmd/Ctrl+Enter`, **Then** `UiEvent::InputSubmit` fires; when the user presses `Shift+Enter`, **Then** a newline is inserted without submitting.
3. **Given** `submit_on_enter: false` (`feedback-details`), **When** the user presses `Enter` or `Shift+Enter`, **Then** a newline is inserted without submitting; when the user presses `Cmd/Ctrl+Enter`, **Then** `UiEvent::InputSubmit` fires.

---

### User Story 4 - Multi-Project Window Prompt, Clean Project Switch & IntelliJ-Style Window Merging (Priority: P1)

Users opening another project folder should be asked whether to open it in the current window or a new window; switching projects in the same window must cleanly reset old tabs/layout/terminals/debug state; and users with multiple project windows should be able to merge all project windows into a single window with IntelliJ-style project tabs on top.

**Why this priority**: Enables true multi-project workflows without leaking stale tabs, PTYs, or layout state across projects.

**Independent Test**: Unit test `set_project_root` reset invariants, `StudioAppRegistry` window registration/routing/merging helpers, `StudioRootView` tab index clamping/selection, and `COMMANDS` registration; verify `tul-studio` builds cleanly with zero lint errors.

**Acceptance Scenarios**:

1. **Given** a user invokes `Open Project Folder…` or `Recent Projects` for a different directory, **When** a directory is chosen, **Then** an in-app modal prompts **This Window**, **New Window**, or **Cancel** (plus **New Tab** for quick multi-project tabbing).
2. **Given** the user selects **This Window**, **When** `set_project_root` runs, **Then** outgoing project state is saved, active debug/sandbox sessions and terminals are stopped, transient state (`active_file_path`, `closed_tab_history`, `dirty_files`, `buffer_revisions`, LSP statuses, decorations, filters) is cleared, `WorkspaceModel` is reset to `studio_default_layout()` with plugin panels re-attached, and only the new project's saved open files are restored.
3. **Given** the user selects **New Window**, **When** a new session opens, **Then** a dedicated `StudioRootView` window opens directly on the new project root and is registered in `StudioAppRegistry`, so global menu actions and `QuitApp` target the active window (or save/shut down all projects on quit).
4. **Given** two or more project windows are open, **When** the user runs `Window -> Merge All Project Windows`, **Then** all project sessions move into the target window with a top project tab bar (`ide-project-tabs`) showing each project name, active indicator, detach-to-window button, close-tab button, and `+` button, and emptied windows are deferred-closed cleanly.

---

### Edge Cases

- Dropping a tab onto a stack that has BOTH `disableSplit: true` AND `disableTabDrop: true`: returns `None` (no center fallback).
- Same-stack single-tab self-drop stays rejected even if `disableTabDrop: false`.
- Legacy JSON/TOML theme manifests containing `retro_bevel_light` / `retro_bevel_dark` still deserialize cleanly because `serde` ignores unknown keys by default.
- `TextareaState::enter()` always emits `InputEvent::PressEnter` even when inserting a newline; host must gate `UiEvent::InputSubmit` using `(submit_on_enter, secondary, shift)`.
- Opening the exact same already-canonicalized project folder in `request_open_project` reports `"Already open: ..."` without prompting.
- Closing the last project tab in a window defers `window.remove_window()` via `cx.spawn`, never synchronously inside `render()`.
- When `Merge All Project Windows` transfers sessions between windows, `mounted_views` and `bounds_cache` are cleared so views remount cleanly on the target window without losing `LayoutEngine` state or `StudioState`.
- `transferred_on_merge == true` prevents the closing source window's `on_window_should_close` handler from saving/shutting down the transferred project sessions.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: `tul-core` MUST define `SplitDirection` (`Top`, `Bottom`, `Left`, `Right`) and add backward-compatible `disableSplit`, `disabledSplitDirections`, and `disableTabDrop` fields to `ItemConfig` and `StackData`, omitting defaults during serialization.
- **FR-002**: `LayoutEngine::execute_drop`, `WorkspaceModel::split_tab`, `WorkspaceModel::compute_drop_preview_for_window`, and tab context menu split actions MUST enforce stack split and tab-drop policies.
- **FR-003**: `tul-studio` left and right sidebar stacks MUST set `disable_split: true`; `tul-paint` headless tools sidebar stack MUST set `disable_tab_drop: true`.
- **FR-004**: `tul-gpui` `render_tab` MUST render both horizontal (`0°`) and vertical (`±90°`) tab titles through a single unified `1:1` physical-pixel pipeline (`crates/tul-gpui/src/views/tab_text.rs`): CoreText + CoreGraphics `RenderImage` on macOS (with font-smoothing dilation disabled, device-pixel-snapped origin/baseline, `[b, g, r, 0]` transparent pixels, `400` inactive / `600` active weights, San Francisco system fallback, and `cx.drop_image` eviction) and `SvgSize::ExactSize` `1:1` fallback elsewhere (see [research.md](./research.md)).
- **FR-005**: `tul-gpui` vertical tab strips MUST use `theme.tab_gap`, and vertical tabs MUST share horizontal tabs' axis padding (`10.0` leading, `5.0` trailing if closeable else `10.0`) and `4.0` gap.
- **FR-006**: Unused 3D retro bevel fields (`retro_bevel_light`, `retro_bevel_dark`, `retro_bevel_enabled`) and UI controls MUST be removed from `tul-gpui`, `tul-plugin-abi`, `tul-studio`, and `plugins/theme-designer-rs`.
- **FR-007**: `tul-plugin-abi` MUST add `UiNode::TextArea` (preserving `UiNode::TextInput` compatibility) with `min_rows`, `max_rows`, and `submit_on_enter`, rendered by `PluginPanelView` via `TextareaState` with safe Enter/Shift+Enter/Cmd+Enter submit gating.
- **FR-008**: `plugins/tul-plan-rs` (`quick-add-task`, `quick-add-note`), `plugins/feedback-steer-rs` (`feedback-title`, `feedback-details`), and `plugins/acp-chat-go` (`chat-input`) MUST adopt `UiNode::TextArea` and rebuild their `.wasm` artifacts.
- **FR-009**: `tul-studio` MUST manage project windows and sessions via `StudioAppRegistry` and route global menu actions, quit shutdown, and agent commands dynamically to the active/all project studios.
- **FR-010**: Opening another project folder MUST prompt Same Window / New Window / New Tab / Cancel via an overlay-invariant modal (`modal_backdrop` + `modal_shell`).
- **FR-011**: Switching projects in the same window (`set_project_root`) MUST save the outgoing project, stop debug/sandbox/terminal sessions, clear transient state, reset `WorkspaceModel` to `studio_default_layout()` with plugin panels re-attached, and restore only the new project's files.
- **FR-012**: `StudioRootView` MUST support multiple `ProjectTab`s with an IntelliJ-style top bar (`ide-project-tabs`, shown when `projects.len() > 1`), detach/close/add controls, `MergeAllProjectWindows`, `NextProjectTab`, and `PrevProjectTab` commands.

### Key Entities

- **`SplitDirection`**: Enum (`Top`, `Bottom`, `Left`, `Right`) representing splittable edges on a stack.
- **`StackData` policy fields**: `disable_split`, `disabled_split_directions`, `disable_tab_drop`.
- **`UiNode::TextArea`**: Multi-line auto-growing plugin input node with row bounds and Enter submit policy.
- **`ProjectSession` / `ProjectTab` / `StudioAppRegistry`**: Multi-project session ownership, window registration, and merging primitives in `tul-studio`.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 100% of `tul-core` tests (including new split/drop policy and JSON roundtrip tests) pass with zero failures.
- **SC-002**: Zero references to `retro_bevel_light`, `retro_bevel_dark`, or `retro_bevel_enabled` remain in `crates/` or `plugins/`.
- **SC-003**: Horizontal and vertical tab titles share one `1:1` Retina `RenderImage` pipeline with exact `(logical * scale_factor).round()` pixel dimensions, zero LCD dilation bloom, verified Left/Right rotation orientation, distinct `400`/`600` weights, `[b, g, r, 0]` transparent pixels, and `.test_text(title)` exposure.
- **SC-004**: All 4 modified plugins (`theme-designer-rs`, `tul-plan-rs`, `feedback-steer-rs`, `acp-chat-go`) pass their unit tests and have freshly rebuilt `.wasm` binaries.
- **SC-005**: `tul-studio` compiles cleanly, passes `cargo test --workspace --lib` and `locator_and_script_tests`, and passes `cargo run -p tul-lint -- --strict` with zero violations.
- **SC-006**: `tul-plan spec check P-37` exits `0` with zero drift after `tul-plan spec sync P-37`.

## Assumptions

- `serde` default deserialization ignores unknown fields, so dropping `retro_bevel_*` will not break pre-existing theme files.
- `gpui_kit::component::input::TextareaState` supports `.soft_wrap(true)`, `.auto_grow(min, max)`, and `.submit_on_enter(bool)` as verified in `gpui-base-1.0.0`.
- Single-project windows hide `ide-project-tabs` so there is zero vertical chrome regression when working on a single project.
- All macOS Cargo builds run sequentially with `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer`.
