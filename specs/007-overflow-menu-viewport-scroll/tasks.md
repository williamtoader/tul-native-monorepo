# Tasks: Viewport-Constrained Scrollable Overflow Menu in `tul-gpui`

**Spec**: [spec.md](file:///Users/madnerd/tul-rust/specs/007-overflow-menu-viewport-scroll/spec.md) | **Plan**: [plan.md](file:///Users/madnerd/tul-rust/specs/007-overflow-menu-viewport-scroll/plan.md) | **Plan ID**: `P-32`

---

## Phase 1 — Spec & Pure Layout Geometry (`T-127`, Priority: P1)

- [x] **T-127**: Author `specs/007-overflow-menu-viewport-scroll/{spec.md, plan.md, tasks.md}` and implement `OverflowMenuLayout` + `compute_overflow_menu_layout` + unit tests in `crates/tul-gpui/src/views/workspace.rs`:
  - Define viewport edge/bottom margin constants (`OVERFLOW_EDGE_MARGIN = 8.0`, `OVERFLOW_BOTTOM_MARGIN = 12.0`)
  - Compute horizontal (`left`, `min_width`, `max_width`) and vertical (`top`, `max_height`) bounds with smart above/below flipping
  - Unit tests covering normal placement, tall tab lists in constrained viewports, bottom-anchored flipping, and tiny viewports
  - **Verify**: `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test --workspace --lib -- views::workspace::tests`

## Phase 2 — Scrollable Overlay & Verification (`T-128`, Priority: P1)

- [x] **T-128**: Update `render_overflow_overlay` in `crates/tul-gpui/src/views/workspace.rs` and verify workspace tests & lint:
  - Apply `min_w`, `max_w`, `max_h`, `.overflow_hidden()`, `.occlude()`, and `.on_scroll` propagation guard on `#overflow-dropdown-menu` and `#overflow-backdrop`
  - Add `#overflow-dropdown-scroll` with `.flex_1().w_full().min_h_0().overflow_y_scroll().overflow_x_hidden().flex().flex_col()` and `.flex_none().w_full().min_w_0().overflow_hidden().whitespace_nowrap().truncate()` on tab items
  - **Verify**: `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test --workspace --lib` and `cargo run -p tul-lint -- --strict` pass with 0 errors
