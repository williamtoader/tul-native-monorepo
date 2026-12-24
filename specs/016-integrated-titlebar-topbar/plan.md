# Implementation Plan: Integrated Native Titlebar & IDE Top Bar

**Branch**: `016-integrated-titlebar-topbar` | **Date**: 2026-12-24 | **Spec**: [spec.md](./spec.md)

## Summary

Merge the macOS native titlebar with TulStudio's `ide-topbar` (and promoted `ide-project-tabs` in multi-project merged windows) by enabling transparent `FullSizeContentView` titlebars with centered traffic lights and `app_owns_titlebar_drag: true` in `crates/tul-studio/src/studio/window_manager.rs`, and rendering a custom theme-token integrated header row (`34px`, dynamic `78px`/`12px` fullscreen inset, drag & double-click zoom) in `crates/tul-studio/src/studio/root.rs`.

## Technical Context

**Language/Version**: Rust (workspace edition)

**Primary Dependencies**: `gpui`, `gpui_kit` (`TitlebarOptions`, `WindowOptions`, `WindowControlArea`, `component::TitleBar` on non-macOS), `tul-gpui` (`Theme`, `WorkspaceModel`)

**Storage**: N/A (pure window chrome & layout geometry)

**Testing**: `cargo test -p tul-studio --lib`, `cargo run -p tul-lint -- --strict`, live macOS GUI + `tul-ctl snapshot` inspection (windowed, fullscreen, multi-project merged, popout cross-window drag)

**Target Platform**: macOS primary (`FullSizeContentView` + traffic lights via `patches/gpui_platform_macos/src/window.rs`), Windows/Linux fallback (`TitleBar` trailing window controls)

**Project Type**: Desktop IDE (`tul-studio`)

**Performance Goals**: Zero frame drops during window resize, drag, or fullscreen transition; zero AppKit click-delay on top-bar controls

**Constraints**: Preserve all `tul-ctl` element IDs; keep `window.set_window_title(...)` OS metadata updated; preserve Article V overlay/modal occlusion; keep `WorkspaceModel::open_popout` untouched; do not introduce theme-specific layout branches

**Scale/Scope**: Single crate edit scope (`crates/tul-studio`), plus verification read/test of `crates/tul-gpui/src/model.rs` (`content_origin`) if cross-window drag alignment reveals any discrepancy

## Constitution Check

| Article | Status | Notes |
|---------|--------|-------|
| **Article I — 120fps Main-Thread Sanctity** | PASS | Pure layout/event-handler logic; no I/O, subprocesses, or plugin locks on the UI thread. |
| **Article II — Capability-Sandboxed Extensibility** | PASS | No plugin ABI or permission changes. |
| **Article III — Inspectable & Testable by Construction** | PASS | Preserves all `ide-topbar*` and `ide-project-tabs*` IDs with `.test_support()` chained after `.id(...)` and existing `.label(...)`/`.min_w(px(22.0))`; verified via `tul-lint --strict` and `tul-ctl`. |
| **Article IV — Spec-First & Unified Tracking** | PASS | Spec Kit directory `specs/016-integrated-titlebar-topbar/` linked to a `draft` `tul-plan` plan with imported tasks. |
| **Article V — GPUI UI & Resource Invariants** | PASS | Popovers/modals keep `.occlude()`, scroll propagation stops, and accurate full-window anchor coordinates; no theme-specific layout branches; no `remove_window()` in `render()`. |
| **Article VI — Verification Before Completion** | PASS | Plan requires `DEVELOPER_DIR=... cargo test -p tul-studio --lib`, `cargo run -p tul-lint -- --strict`, and live macOS inspection before closing tasks. |

## Architecture & Alternatives Considered

### Recommended Approach — Custom Theme-Token Integrated Header Wrapper

Configure `WindowOptions` with `appears_transparent: true`, `title: None`, `traffic_light_position: Some(point(px(12.0), px(11.0)))`, and `app_owns_titlebar_drag: true` in `open_project_window`. Add small pure helpers in `crates/tul-studio/src/studio/root.rs` (or `window_manager.rs`) computing the leading macOS inset (`78.0` windowed, `12.0` fullscreen) and deciding whether `ide-project-tabs` (`projects.len() > 1`) or `ide-topbar` (`projects.len() == 1`) owns the `y = 0` row. Attach `WindowControlArea::Drag`, primary mouse-down `window.start_window_move()`, and double-click `window.titlebar_double_click()` guarded by `!window.default_prevented()`. Use `tul_gpui::Theme` tokens exclusively. On non-macOS, keep trailing window controls via `TitleBar` / `WindowControlArea`.

- **Why chosen**: Matches `tul-gpui` themes exactly, collapses the macOS fullscreen traffic-light gap cleanly (`78px -> 12px`), eliminates AppKit click delay, handles both single- and multi-project top rows uniformly, and keeps the diff tightly scoped to `crates/tul-studio`.

### Alternative 1 — Wrap Directly in `gpui_kit::component::TitleBar::new()`

- **Trade-offs**: Less custom drag boilerplate, *but* `gpui_component::TitleBar` defaults to `gpui_component::Theme` gradient background rather than `tul_gpui::Theme`, and on macOS it *adds* a fullscreen inset to its left padding (`80px`) instead of collapsing the traffic-light gap in fullscreen. Fighting its internal styling and padding creates more fragility than writing the ~30-line wrapper directly.

### Alternative 2 — Transparent Titlebar with `app_owns_titlebar_drag: false`

- **Trade-offs**: Lets AppKit handle dragging automatically, *but* introduces noticeable AppKit click delay on buttons positioned in the titlebar region and can double-trigger window zoom on double-clicks. Rejected for poor UX responsiveness.

## Project Structure

### Documentation (this feature)

```text
specs/016-integrated-titlebar-topbar/
├── spec.md              # Feature specification & acceptance criteria
├── plan.md              # This technical plan
└── tasks.md             # Implementation checklist imported into tul-plan
```

### Source Code Scope

```text
crates/tul-studio/src/studio/
├── window_manager.rs    # open_project_window(): transparent TitlebarOptions + app_owns_titlebar_drag: true
├── root.rs              # Integrated y=0 header wrapper, dynamic fullscreen inset, ide-project-tabs promotion (34px), drag/double-click guards
└── panels/settings.rs   # Verify existing StudioRootView::new(...) test compatibility (no signature break)

crates/tul-gpui/src/
└── model.rs             # Verification only: confirm content_origin() cross-window drag math under FullSizeContentView (main 0px vs popout >0px)
```

**Structure Decision**: Keep changes localized to `crates/tul-studio/src/studio/{window_manager.rs, root.rs}` with pure helper functions for titlebar options, fullscreen inset calculation, and top-row ownership so behavior is unit-testable without spawning an AppKit window.

## Verification Strategy

1. **Unit tests**:
   - Titlebar options helper returns `title: None`, `appears_transparent: true`, `traffic_light_position: Some(point(px(12.0), px(11.0)))`, and `app_owns_titlebar_drag: true`.
   - Leading inset helper returns `78.0` windowed and `12.0` fullscreen on macOS (`10.0` non-macOS).
   - Top-row ownership helper assigns `y = 0` inset to `ide-topbar` when `projects.len() == 1`, and to `ide-project-tabs` (`34px`) when `projects.len() > 1` (leaving `ide-topbar` at `10.0` padding).
2. **Automated checks** (sandboxed, sequential):
   - `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test -p tul-studio --lib`
   - `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo run -p tul-lint -- --strict`
3. **Live macOS verification**:
   - Launch `tul-studio` and inspect via `tul-ctl snapshot` in single-project windowed mode, fullscreen mode, and multi-project merged mode (`ide-project-tabs` promoted to `y = 0`).
   - Manually/script-verify drag, double-click zoom, zero click delay on top-bar buttons, run-config popover alignment, and cross-window drag with a popout window (`content_origin`).

## Complexity Tracking

No Constitution violations or cross-crate ABI changes required.
