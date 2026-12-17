# Technical Plan: Viewport-Constrained Scrollable Overflow Menu in `tul-gpui`

**Spec**: [spec.md](file:///Users/madnerd/tul-rust/specs/007-overflow-menu-viewport-scroll/spec.md) | **Tasks**: [tasks.md](file:///Users/madnerd/tul-rust/specs/007-overflow-menu-viewport-scroll/tasks.md) | **Plan ID**: `P-32` (`T-127`, `T-128`)

---

## Constitution Check

| Article | Gate | Status |
|---|---|---|
| **I. 120fps Main-Thread Sanctity** | Pure O(1) arithmetic layout computation; zero I/O or allocations beyond existing menu render | PASS |
| **II. Capability-Sandboxed Extensibility** | Pure `tul-gpui` UI component change; no capability or sandbox changes | PASS |
| **III. Inspectable & Testable** | Stable IDs `#overflow-backdrop`, `#overflow-dropdown-menu`, `#overflow-dropdown-scroll`, `ov-item-<stack_id>-<idx>`; pure geometry unit tests in `views::workspace::tests` | PASS |
| **IV. Spec-First & Unified Tracking** | `specs/007-overflow-menu-viewport-scroll/{spec.md, plan.md, tasks.md}` synced with `tul-plan` Plan `P-32` and Tasks `T-127`–`T-128` | PASS |
| **V. GPUI UI & Resource Invariants** | `#overflow-backdrop` & `#overflow-dropdown-menu` call `.occlude()` and `.on_scroll(|_, _, cx| cx.stop_propagation())`; scroll list uses `.flex_1().min_h_0().overflow_y_scroll()` with `.flex_none()` items | PASS |
| **VI. Verification Before Completion** | Verified via `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test --workspace --lib` (never standalone `cargo test -p tul-gpui`) and `cargo run -p tul-lint -- --strict` | PASS |

---

## Technical Context & Architecture

1. **Viewport & Margin Constants (`crates/tul-gpui/src/views/workspace.rs`)**:
   - `OVERFLOW_EDGE_MARGIN = 8.0` (left, right, and top screen clearance)
   - `OVERFLOW_BOTTOM_MARGIN = 12.0` (dedicated bottom screen margin so menu never touches bottom edge)
   - `OVERFLOW_ANCHOR_GAP = 4.0`
   - `OVERFLOW_MIN_WIDTH = 160.0`, `OVERFLOW_MAX_WIDTH = 320.0`, `OVERFLOW_PREFERRED_WIDTH = 200.0`
   - `OVERFLOW_MIN_HEIGHT = 40.0`, `OVERFLOW_ITEM_HEIGHT = 30.0`, `OVERFLOW_VERTICAL_CHROME = 12.0`

2. **Pure Layout Solver (`compute_overflow_menu_layout`)**:
   - Computes `usable_w = (vp_w - 2 * OVERFLOW_EDGE_MARGIN).max(1.0)`, `min_width`, `preferred_w`, `left` clamped within `[OVERFLOW_EDGE_MARGIN, vp_w - OVERFLOW_EDGE_MARGIN - preferred_w]`, and `max_width` clamped to available right edge space up to `OVERFLOW_MAX_WIDTH`.
   - Computes `avail_below = (vp_h - OVERFLOW_BOTTOM_MARGIN - (anchor.bottom() + OVERFLOW_ANCHOR_GAP)).max(0.0)` and `avail_above = (anchor.y - OVERFLOW_ANCHOR_GAP - OVERFLOW_EDGE_MARGIN).max(0.0)`.
   - Places below if `est_h <= avail_below`; otherwise chooses whichever side (`above` vs `below`) has strictly more vertical budget and clamps `max_height` so `top >= OVERFLOW_EDGE_MARGIN` and `top + max_height <= vp_h - OVERFLOW_BOTTOM_MARGIN`.

3. **GPUI Scroll & Overlay Structure (`render_overflow_overlay`)**:
   - Outer `#overflow-dropdown-menu`: `.absolute().left(px(layout.left)).top(px(layout.top)).min_w(px(layout.min_width)).max_w(px(layout.max_width)).max_h(px(layout.max_height)).overflow_hidden().occlude()` + `.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())` + `.on_scroll(|_, _, cx| cx.stop_propagation())` + `.flex().flex_col()`.
   - Inner `#overflow-dropdown-scroll`: `.id("overflow-dropdown-scroll").flex_1().w_full().min_h_0().overflow_y_scroll().overflow_x_hidden().p(px(4.0)).flex().flex_col().gap(px(2.0))`.
   - Items (`ov-item-<stack_id>-<idx>`): `.flex_none().w_full().min_w_0().overflow_hidden().whitespace_nowrap().truncate()`.
   - Backdrop (`#overflow-backdrop`): `.occlude().on_scroll(|_, _, cx| cx.stop_propagation())`.

---

## Exact File Scope

- `crates/tul-gpui/src/views/workspace.rs` — `OverflowMenuLayout`, `compute_overflow_menu_layout`, `render_overflow_overlay` updates, and `#[cfg(test)] mod tests`.
- `specs/007-overflow-menu-viewport-scroll/{spec.md, plan.md, tasks.md}` — Feature specification, technical plan, and task list.

---

## Verification Strategy

1. **Workspace Library Tests**: `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test --workspace --lib -- --skip sample_process_stats_reads_current_process --skip delve_dap_debugs_go_add_program_and_inspects_variables` (runs `tul_gpui::views::workspace::tests` alongside all workspace unit tests).
2. **Static Lint**: `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo run -p tul-lint -- --strict`.
