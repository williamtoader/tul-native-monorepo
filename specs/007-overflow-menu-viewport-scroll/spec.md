# Feature Specification: Viewport-Constrained Scrollable Overflow Menu in `tul-gpui`

**Feature Branch**: `007-overflow-menu-viewport-scroll`  
**Created**: 2026-12-16  
**Status**: Draft  
**Linked Plan / Tasks**: `P-32` / `T-127`, `T-128`  
**Input**: User request: "in tul-gpui make overflow menu size constrained by viewport and scrollable if viewport is not big enough, also add a small margin to the bottom of the overflow menu so that it does not touch the screen bottom,create a spec for this impl"

---

## User Scenarios & Testing *(mandatory)*

### User Story 1 — Viewport-Constrained & Scrollable Overflow Menu (Priority: P1)

As a user working in a stack with many open tabs or inside a short/compact window, I want the tab overflow dropdown menu (`#overflow-dropdown-menu`) to constrain its height and width to the active viewport and scroll smoothly vertically when items exceed the available space, so every tab remains reachable regardless of window height.

**Why this priority**: Currently `#overflow-dropdown-menu` has no `max_h(...)`, `max_w(...)`, or scrollable inner container—when many tabs are open or the viewport is short, items clip or extend past the bottom edge of the screen.

**Independent Test**: Open 40+ tabs in a stack inside a compact `800×400` window, click the stack overflow trigger (`overflow-<stack_id>`), verify `#overflow-dropdown-menu` stays within the viewport height, and scroll `#overflow-dropdown-scroll` vertically to select the last tab.

**Acceptance Scenarios**:

1. **Given** a stack with 30+ tabs in a `1440×900` or `800×400` viewport, **When** I open the tab overflow menu, **Then** `#overflow-dropdown-menu` constrains its `max_h` to the available viewport budget and its inner list (`#overflow-dropdown-scroll`) scrolls vertically without collapsing item heights.
2. **Given** a narrow viewport (e.g., `240×180`), **When** I open the tab overflow menu, **Then** `left`, `min_width`, and `max_width` clamp cleanly within the `8px` horizontal viewport margins and long tab titles truncate cleanly without horizontal overflow.
3. **Given** a popout window displaying a single stack, **When** I open the tab overflow menu inside the popout window, **Then** layout clamping uses the popout window's viewport dimensions.

---

### User Story 2 — Bottom Screen Margin & Smart Above/Below Placement (Priority: P1)

As a user opening the overflow menu near the bottom of the window (for example, a bottom-docked panel stack or a short window), I want the overflow menu to preserve a dedicated bottom viewport margin (`12px`) and flip above the anchor when more space exists above, so the dropdown never touches or clips against the screen bottom.

**Why this priority**: Directly ensures visual breathing room above the bottom window edge and prevents bottom-edge clipping on bottom-docked stacks.

**Independent Test**: Place an overflow anchor near the bottom of a `1280×720` viewport (or short `600×240` viewport) and verify `top + max_height <= vp_h - 12.0` and `top >= 8.0` in all cases.

**Acceptance Scenarios**:

1. **Given** a stack whose overflow button sits near the top of the viewport and the menu fits below, **When** the overflow menu opens below the anchor, **Then** `top + max_height <= vp_h - 12.0` (maintaining at least `12px` clearance from the screen bottom).
2. **Given** a bottom-docked stack whose anchor sits near the bottom of the viewport (`avail_below < est_h` and `avail_above > avail_below`), **When** the overflow menu opens, **Then** it flips above the anchor (`top >= 8.0`) and clamps `max_height` within available space above without overlapping the anchor.
3. **Given** an extremely short viewport where neither above nor below fits the full list, **When** the overflow menu opens on the side with more space, **Then** `max_height` caps strictly inside `[8px .. vp_h - 12px]` and the inner list scrolls.

---

### User Story 3 — GPUI Overlay & Scroll Isolation (Priority: P2)

As a user scrolling inside the overflow menu, I want mouse-wheel scroll events and clicks on the backdrop/menu to stay isolated from underlying editor or workspace scroll areas, so scrolling the tab list never scrolls code editors underneath.

**Why this priority**: Matches TulStudio/GPUI overlay invariants (`AGENTS.md` & Constitution Article V).

**Independent Test**: Scroll over `#overflow-dropdown-menu` and `#overflow-backdrop`; confirm underlying editor scroll offsets remain unchanged, and clicking `#overflow-backdrop` dismisses the menu.

**Acceptance Scenarios**:

1. **Given** `#overflow-dropdown-menu` is open over a scrollable editor, **When** I scroll inside `#overflow-dropdown-scroll` or over `#overflow-backdrop`, **Then** scroll events are stopped via `.occlude()` and `.on_scroll(|_, _, cx| cx.stop_propagation())` and do not bleed through.

---

### Edge Cases

- **Zero or 1–2 tabs in a tiny viewport**: `max_height` and `min_width`/`max_width` clamp gracefully without negative or zero-size bounds.
- **50+ tabs**: Inner items use `.flex_none()` inside `.overflow_y_scroll().flex_col()` so Taffy never collapses rows to `0px`.
- **Long tab titles**: Menu item labels use `.min_w_0().overflow_hidden().whitespace_nowrap().truncate()` so long filenames do not push the menu wider than `max_width`.
- **Popout windows**: Both `WorkspaceView` and `PopoutWorkspaceView` share `render_overflow_overlay`, inheriting identical viewport constraints and bottom margin.

---

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001 (Pure Geometry Helper)**: `crates/tul-gpui/src/views/workspace.rs` MUST compute overflow menu placement and size limits via `compute_overflow_menu_layout(anchor, viewport, item_count) -> OverflowMenuLayout`, returning `{ left, top, min_width, max_width, max_height }`.
- **FR-002 (Bottom & Edge Margins)**: `compute_overflow_menu_layout` MUST enforce `OVERFLOW_EDGE_MARGIN` (`8.0px`) on left/right/top edges and `OVERFLOW_BOTTOM_MARGIN` (`12.0px`) at the bottom of the viewport so `top + max_height <= viewport_height - 12.0` (for all viewports tall enough to accommodate the margins).
- **FR-003 (Viewport-Constrained Sizing)**: `#overflow-dropdown-menu` MUST apply `.min_w(px(layout.min_width))`, `.max_w(px(layout.max_width))`, `.max_h(px(layout.max_height))`, `.overflow_hidden()`, `.flex()`, and `.flex_col()`.
- **FR-004 (Scrollable Item List)**: `#overflow-dropdown-menu` MUST host an inner `#overflow-dropdown-scroll` container with `.flex_1().w_full().min_h_0().overflow_y_scroll().overflow_x_hidden().flex().flex_col()`, and every tab item (`ov-item-<stack_id>-<idx>`) MUST use `.flex_none().w_full().min_w_0().overflow_hidden().whitespace_nowrap().truncate()`.
- **FR-005 (Overlay & Scroll Isolation)**: Both `#overflow-backdrop` and `#overflow-dropdown-menu` MUST call `.occlude()` and `.on_scroll(|_, _, cx| cx.stop_propagation())` (and `#overflow-dropdown-menu` items keep `.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())`).

### Non-Functional Requirements

- **NFR-001 (GPUI Scroll & Layout Invariants)**: Adheres strictly to Constitution Article V (`flex_1 + min_h_0 + overflow_hidden` wrapper, `.flex_none()` children inside `.overflow_y_scroll().flex_col()`, `.occlude()` + scroll propagation stopping).
- **NFR-002 (Testability)**: Geometry calculations are pure and unit-tested across normal, tall-list, bottom-anchored, and narrow/short viewport scenarios.
- **NFR-003 (Workspace Compatibility)**: Full workspace library test suite (`cargo test --workspace --lib`) and `cargo run -p tul-lint -- --strict` pass with zero new errors or warnings.

### Key Entities

- **`OverflowMenuLayout`**: Pure struct `{ left: f32, top: f32, min_width: f32, max_width: f32, max_height: f32 }` computed by `compute_overflow_menu_layout`.

---

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: In all tested viewport sizes (`1440×900`, `800×400`, `240×180`) and anchor positions (top stack, bottom stack), `top >= 8.0` and `top + max_height <= vp_h - 12.0`.
- **SC-002**: Overflow menus with 40+ items stay bounded inside `max_height` and expose a scrollable `#overflow-dropdown-scroll` region without collapsing item heights.
- **SC-003**: 100% of unit tests in `tul_gpui::views::workspace::tests` and workspace library tests pass.
