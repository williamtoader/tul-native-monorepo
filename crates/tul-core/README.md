# `tul-core`

Pure Rust, GUI-free deterministic docking and layout engine backing [`tul-gpui`](../tul-gpui/README.md), [`tul-studio`](../tul-studio/README.md), [`tul-paint`](../tul-paint/README.md), and `tul-demo`.

## Key Features

- **Arena Layout Tree (`LayoutEngine`)**: Nested `row`, `column`, `stack`, and `component` nodes with flex weights, fixed `px`, or `%` sizing and `minWidth`/`minHeight` constraints.
- **JSON Serialization**: Full round-trip serialization with `#[serde(default)]` backward compatibility for persisted workspace layouts.
- **Declarative Stack Policies**: Per-stack `SplitDirection` (`Top`, `Bottom`, `Left`, `Right`), `disableSplit`, `disabledSplitDirections`, and `disableTabDrop` flags enforced uniformly during drag-and-drop and programmatic splits.
- **Tab & Popout Lifecycle**: Tab reordering, center docking, 4-quadrant splitting, minimize/maximize mutual exclusion, `preventEmptyClosure`, `closeable: false`, and popout detach/restore paths.
- **Geometry & Focus**: Hit-testing for horizontal/vertical tab strips, splitter clamping, double-click 50/50 reset, and spatial focus navigation.

## Testing & Fuzzing

```bash
cargo test -p tul-core
```

Includes `coverage_tests`, `engine_tests`, `resize_regression_tests`, `invariant_fuzz_tests`, and `layout_fuzz` (with shrinking).

## Back

See the root [README.md](../../README.md).
