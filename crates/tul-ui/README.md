# `tul-ui`

Shared GPUI design-system primitives, semantic tokens, and accessibility/overlay invariants used by [`tul-studio`](../tul-studio/README.md), [`tul-paint`](../tul-paint/README.md), and `tul-demo`.

## Modules

- **`context_menu`**: Viewport-clamped, single-slot reusable context menu (`ContextMenuState`, `ContextMenuItem`, `render_context_menu`).
- **`controls`**: `icon_button`, `badge_pill`, `empty_state`, `kbd_shortcut`, `segmented_track`, `segmented_item`.
- **`layout`**: `panel_toolbar`, `status_bar`, `section`, `section_heading`, `inspector_row`, `h_divider`, `v_divider`.
- **`lists`**: `selectable_row`, `swatch_tile`.
- **`overlay`**: `modal_backdrop`, `modal_shell`, `palette_shell`.
- **`tokens` & `style` & `theme_sync`**: Spacing/radius/font/density tokens (`Density`), `MIN_HIT_TARGET_PX`, `PRIMARY_HIT_TARGET_PX`, CSS-like theme variables (`theme_vars`), and WCAG contrast helpers (`contrast_check_color`, `contrast_text_color`).
- **`store`**: Reactive `StoreEntity` helper bridging `tul-store`.

## UI Invariants

- Every `absolute()` backdrop, modal, or popover calls `.occlude()` and `.on_scroll(|_, _, cx| cx.stop_propagation())`; cards also stop left `mouse_down` propagation.
- Always chain `.id(...)` before `.test_support()`.
- Icon-only buttons and switches provide `.label(...)` and keep width `>= 22px`.
- Direct children of `.overflow_y_scroll().flex_col()` use `.flex_none()`.

## Testing

```bash
DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test --workspace --lib
```

## Back

See the root [README.md](../../README.md).
