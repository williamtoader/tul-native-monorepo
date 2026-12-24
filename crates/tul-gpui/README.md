# `tul-gpui`

GPUI rendering shell, multi-window popout manager, and theming layer built on [`tul-core`](../tul-core/README.md) and `gpui-kit 1.0.0`.

## Key Components

- **Docking Views (`WorkspaceModel`, `WorkspaceView`)**: Renders nested rows, columns, draggable splitters, stacks (`top`, `bottom`, `left`, `right`, `headless`), drag previews, drop zones, and toast notifications.
- **Declarative Policy Enforcement**: Enforces `tul-core` `disableSplit`, `disabledSplitDirections`, and `disableTabDrop` policies across drag previews, context menus, and split actions.
- **6 Built-In Themes (`Theme`, `ThemeId`)**: Orbit Workstation, Executive Workstation, Industrial Graphite, Phosphor Terminal, Pro Light, and 90's Workstation — exposed via semantic tokens (no theme-identity layout branching).
- **Unified Tab Typography (`src/views/tab_text.rs`)**: Renders horizontal and vertical tab titles through a single `1:1` physical-pixel CoreText + CoreGraphics `RenderImage` pipeline on macOS (exact `1:1` SVG fallback elsewhere) with font-smoothing dilation disabled, `.test_text(...)` DevTools exposure, and `cx.drop_image()` cache eviction.
- **Viewport-Constrained Overflow Menus**: Scrollable tab-overflow dropdowns clamped inside the window viewport with bottom margin.

## Testing

Do **not** run bare `cargo test -p tul-gpui` (it disables `gpui-kit` default features). Use one of:

```bash
# Recommended workspace library test run
DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test --workspace --lib

# Or enable the backend feature explicitly
DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test -p tul-gpui --features gpui-kit/gpui-pre
```

## Back

See the root [README.md](../../README.md).
