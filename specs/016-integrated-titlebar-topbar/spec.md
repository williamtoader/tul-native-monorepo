# Feature Specification: Integrated Native Titlebar & IDE Top Bar

**Feature Branch**: `016-integrated-titlebar-topbar`

**Created**: 2026-12-24

**Status**: Completed

**Input**: User request: "draft a spec merging the normal title bar with the ide top bar"

## Multi-Perspective Design Summary

- **Business Analyst**: Reclaims ~28px of vertical screen real estate on every TulStudio main window, giving editors, terminals, and preview canvases more room without removing any command or project-switching control. Modernizes desktop ergonomics to match Zed, VS Code, and IntelliJ IDEA while keeping OS window metadata intact for Mission Control, the macOS Window menu, Dock previews, and Accessibility tooling.
- **UX Designer**: Unifies the native window chrome and `ide-topbar` (`34px`) into a single cohesive header band at `y = 0`. Traffic lights sit vertically centered on the left (`x = 12px`, `y = 11px`), and the leading inset (`78px`) collapses cleanly to `12px` in fullscreen so controls never float beside an empty gap. In multi-project merged windows (`projects.len() > 1`), `ide-project-tabs` (`34px`) promotes to `y = 0` to host traffic lights while `ide-topbar` sits directly below with standard `10px` padding. Interactive controls never trigger accidental window drags or double-click zooms, and clicking buttons has zero AppKit drag-recognition delay.
- **Senior Engineer**: Uses a lightweight, theme-token integrated titlebar wrapper inside `crates/tul-studio/src/studio/root.rs` driven by `TitlebarOptions { title: None, appears_transparent: true, traffic_light_position: Some(point(px(12.0), px(11.0))) }` and `app_owns_titlebar_drag: true` in `crates/tul-studio/src/studio/window_manager.rs`. Avoids fighting `gpui_component::TitleBar`'s theme gradient and macOS fullscreen-padding quirk (it adds an inset instead of collapsing `80px -> 12px`), while preserving `TitleBar` window controls on Windows/Linux and keeping all `tul-ctl` element IDs stable. Popout windows remain out of scope with standard native titlebars.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Unified Single-Project Titlebar & IDE Top Bar (Priority: P1)

A user launching or working in a single-project TulStudio window sees a single `34px` integrated header bar at `y = 0` combining macOS window controls (traffic lights) and `ide-topbar` (TulStudio brand, project pill, command palette button, run configuration selector, Run/Debug/Stop, Settings) with full native drag and double-click zoom behavior.

**Why this priority**: Core value of the feature — eliminates the redundant ~28px native OS titlebar strip and delivers the primary UX benefit as a standalone MVP.

**Independent Test**: Launch a single-project window on macOS; verify `ide-topbar` sits at `y = 0` with `34px` height, traffic lights are centered inside it, empty space drags the window immediately and double-click zooms/unzooms, button clicks fire without delay, and fullscreen collapses left inset from `78px` to `12px`.

**Acceptance Scenarios**:

1. **Given** a single-project window is open in windowed mode on macOS, **When** rendered, **Then** `WindowOptions` configures `titlebar: Some(TitlebarOptions { title: None, appears_transparent: true, traffic_light_position: Some(point(px(12.0), px(11.0))) })` with `app_owns_titlebar_drag: true`, `ide-topbar` occupies `y = 0` at `34px` height with `78px` left padding, and no separate OS titlebar strip appears above it.
2. **Given** the user presses and drags on empty background space of `ide-topbar`, **When** moving the pointer, **Then** `window.start_window_move()` moves the window smoothly; **When** double-clicking empty space, **Then** `window.titlebar_double_click()` performs the standard macOS zoom/minimize action.
3. **Given** the user clicks or double-clicks any interactive control (`ide-topbar-palette`, `ide-topbar-run-config-selector`, `ide-topbar-run`, `ide-topbar-debug`, `ide-topbar-stop`, `ide-topbar-settings`), **When** the event fires, **Then** the control responds immediately with zero AppKit drag-delay and does NOT move or zoom the window.
4. **Given** the user toggles macOS fullscreen, **When** entering fullscreen, **Then** the leading inset collapses from `78px` to `12px`; **When** exiting fullscreen, **Then** the `78px` inset and traffic lights are restored cleanly.

---

### User Story 2 - Seamless Multi-Project Tab Bar Integration (Priority: P1)

When two or more projects are merged into one window (`projects.len() > 1`), the IntelliJ-style project tab bar (`ide-project-tabs`) promotes to `y = 0` to share the row with the macOS traffic lights while `ide-topbar` sits cleanly beneath it without redundant traffic-light padding.

**Why this priority**: Multi-project merged windows already exist (`P-37` / Spec 015); without explicit top-row promotion, traffic lights would collide with project tabs or leave a misaligned gap inside `ide-topbar`.

**Independent Test**: Merge two project windows via `Window -> Merge All Project Windows`; verify `ide-project-tabs` (`34px`) sits at `y = 0` with `78px` left padding (`12px` in fullscreen), `ide-topbar` sits directly underneath with `10px` left padding, empty space in `ide-project-tabs` drags/zooms the window, and closing/detaching back to one project seamlessly promotes `ide-topbar` back to `y = 0`.

**Acceptance Scenarios**:

1. **Given** `projects.len() > 1`, **When** rendered on macOS, **Then** `ide-project-tabs` is `34px` tall at `y = 0` with `78px` left padding (`12px` in fullscreen), hosts window drag and double-click zoom on empty space, and `ide-topbar` sits directly below it with standard `10px` left padding.
2. **Given** a multi-project window loses tabs until `projects.len() == 1`, **When** re-rendered, **Then** `ide-project-tabs` hides and `ide-topbar` immediately resumes `y = 0` with the traffic-light left inset (`78px` windowed / `12px` fullscreen).
3. **Given** the user clicks, closes, detaches, or adds a project tab (`project-tab-*`, `project-tab-detach-*`, `project-tab-close-*`, `project-tab-add`), **When** interacting with those controls, **Then** events stop propagation and never drag or zoom the window.

---

### User Story 3 - OS Metadata, Cross-Platform Controls & Inspectability Parity (Priority: P2)

Window titles remain accurately published to the OS for Window menu, Mission Control, Dock, and accessibility; Windows/Linux builds keep native/GPUI window controls (`TitleBar` / `WindowControlArea`); and all existing `tul-ctl` element IDs remain unchanged.

**Why this priority**: Ensures no regression in OS integration, automated UI testing, or non-macOS builds.

**Independent Test**: Inspect `window.set_window_title` synchronization in unit/live checks, run `tul-ctl snapshot` against a running window confirming all `ide-topbar*` and `ide-project-tabs*` IDs remain present and clickable, and verify non-macOS conditional compilation preserves window controls.

**Acceptance Scenarios**:

1. **Given** a project is loaded or switched, **When** `StudioRootView` renders, **Then** `window.set_window_title("TulStudio — <project>")` is still called whenever the active project changes even though `TitlebarOptions.title` is `None`.
2. **Given** an automated test or agent uses `tul-ctl` / `libdevtuls`, **When** inspecting the header, **Then** `ide-topbar`, `ide-topbar-palette`, `ide-topbar-run-config-selector`, `ide-topbar-run`, `ide-topbar-debug`, `ide-topbar-stop`, `ide-topbar-settings`, `ide-project-tabs`, `project-tab-*`, `project-tab-detach-*`, `project-tab-close-*`, and `project-tab-add` all remain present with accurate bounds.
3. **Given** a non-macOS build (Windows/Linux), **When** the top row renders, **Then** `WindowControlArea::Drag` and standard `TitleBar` window control buttons are rendered on the trailing edge without macOS traffic-light padding.

---

### Edge Cases

- **Fullscreen transition & traffic-light restore**: `patches/gpui_platform_macos/src/window.rs` (`lines 739-743`) automatically calls `restore_traffic_light()` when entering fullscreen and re-positions them on exit; our view must rely on `window.is_fullscreen()` every render so left padding switches accurately between `78px` and `12px` without caching stale state.
- **Narrow windows (`< 900px`)**: `ide-topbar` center command-palette button (`min_w(px(180.0))`) and right action buttons must not overlap traffic lights or push controls off-screen; brand badge or palette button should shrink gracefully with `min_w_0` / `overflow_hidden` inside the flex row.
- **Accidental drag / zoom on interactive controls**: Mouse-down and double-click handlers on the top-row drag region must check `!window.default_prevented()` (and interactive controls/tabs must call `cx.stop_propagation()`) so clicking Run/Debug/Settings or double-clicking a project tab never moves or zooms the window.
- **`WorkspaceModel::content_origin` under `FullSizeContentView`**: `crates/tul-gpui/src/model.rs:1044-1075` computes `(bounds.size.height - viewport.height).max(0.0)`, which becomes `0.0` when `appears_transparent: true` eliminates the separate titlebar height. Cross-window drag coordinates between main windows (`titlebar_h == 0`) and popout windows (`titlebar_h > 0`) MUST be verified so drop indicators align properly.
- **Modal, overlay & popover positioning**: The run-configuration dropdown menu (`run_config_btn_bounds`), command palette, settings overlay, and Open Project modal sit in full-window coordinates starting at `y = 0` under `FullSizeContentView`; verify top offsets and backdrops occlude the integrated titlebar cleanly (Article V).
- **Popout windows out of scope**: Floating popout windows opened via `WorkspaceModel::open_popout` keep standard native titlebars and are NOT modified by this spec.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: `open_project_window` in `crates/tul-studio/src/studio/window_manager.rs` MUST configure `TitlebarOptions { title: None, appears_transparent: true, traffic_light_position: Some(point(px(12.0), px(11.0))) }` and `app_owns_titlebar_drag: true` on `WindowOptions`.
- **FR-002**: On macOS, the active top-row bar (`y = 0`) MUST have height `34px`, apply `78px` leading padding in windowed mode and `12px` leading padding when `window.is_fullscreen()` is `true`, and expose pure theme-token styling (`tul_gpui::Theme`) rather than hardcoded `gpui_component::Theme` gradients.
- **FR-003**: When `projects.len() == 1`, `ide-topbar` MUST occupy `y = 0` with the dynamic macOS leading inset.
- **FR-004**: When `projects.len() > 1`, `ide-project-tabs` MUST be `34px` tall at `y = 0` with the dynamic macOS leading inset, and `ide-topbar` MUST render directly beneath it with normal `10px` leading padding.
- **FR-005**: Empty non-interactive areas of the active `y = 0` bar MUST invoke `window.start_window_move()` on primary mouse-down drag and `window.titlebar_double_click()` on double-click (and mark `WindowControlArea::Drag` where appropriate), without firing when an interactive child handles the event.
- **FR-006**: `StudioRootView` MUST continue calling `window.set_window_title(&format_project_window_title(&project_root_path))` whenever the active project changes so macOS Window menu, Mission Control, Dock, and Accessibility titles remain accurate.
- **FR-007**: All existing `tul-ctl` / `libdevtuls` element IDs (`ide-topbar`, `ide-topbar-*`, `ide-project-tabs`, `project-tab-*`) MUST remain unchanged, and popovers/modals MUST continue satisfying Article V (`.occlude()`, scroll propagation stop, and accurate anchor bounds under `FullSizeContentView`).
- **FR-008**: Non-macOS targets MUST preserve trailing window controls (via `gpui_kit::component::TitleBar` controls / `WindowControlArea`) without macOS traffic-light padding; floating popout windows (`WorkspaceModel::open_popout`) remain out of scope with standard native titlebars.

### Key Entities

- **IntegratedTitlebarConfig**: Pure helper/constants defining `TOP_BAR_HEIGHT = 34.0`, `MACOS_TRAFFIC_LIGHT_POS = (12.0, 11.0)`, `MACOS_LEFT_INSET_WINDOWED = 78.0`, and `MACOS_LEFT_INSET_FULLSCREEN = 12.0`.
- **Active Top Row**: Either `ide-topbar` (when `projects.len() == 1`) or `ide-project-tabs` (when `projects.len() > 1`); owns the `y = 0` position, dynamic fullscreen inset, and window drag/double-click handlers.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: Single-project windows reclaim ~28px of vertical workspace height (total top chrome height is exactly `34px` instead of ~`62px`).
- **SC-002**: Multi-project merged windows show `ide-project-tabs` (`34px`) at `y = 0` directly beside the traffic lights and `ide-topbar` (`34px`) immediately below with zero traffic-light overlap or redundant inset.
- **SC-003**: 100% of top-bar and project-tab button clicks trigger immediately with zero AppKit drag delay and zero unintended window moves or zooms on single/double-click.
- **SC-004**: Toggling fullscreen cleanly transitions the top-row leading inset between `78px` and `12px` with traffic lights reliably restored on exit.
- **SC-005**: `cargo test -p tul-studio --lib`, `cargo run -p tul-lint -- --strict`, and live macOS `tul-ctl snapshot` checks pass across windowed, fullscreen, and multi-project merged modes, and `WorkspaceModel::content_origin` drag alignment is verified with popout windows.

## Assumptions

- Target primary UX validation platform is macOS (`FullSizeContentView` via `patches/gpui_platform_macos`), with compile-safe cross-platform handling for Windows/Linux.
- `TitlebarOptions` and `WindowOptions.app_owns_titlebar_drag` are available in the workspace's pinned GPUI version (already used by `gpui_kit::component::TitleBar`).
- Floating popout windows retain native titlebars until a separate follow-up spec requests custom chrome for them.
- `tul-studio` remains theme-agnostic (Article V / UI invariants): no theme-specific layout or padding branches (e.g., no `if theme.is_orbit`).
