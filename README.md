# TulRUST — GPUI Windowing Toolkit

A native Rust & [GPUI](https://www.gpui.dev/) (`gpui-kit 0.11.0`, built on `gpui-pre 0.3.14` with `gpui-component` UI widgets and runtime Metal shaders on macOS) reimplementation of **TulWEB**'s tiling, stacking, drag-and-drop, splitter resizing, popout windows, theming, and JSON layout serialization engine.

## Workspace Architecture

```text
tul-rust/
├── Cargo.toml
└── crates/
    ├── tul-core/   # Pure Rust layout tree, JSON schema, splitter & drop-zone geometry, event bus
    ├── tul-gpui/   # GPUI views, 6 themes, drag/drop overlays, popout windows, context menu, toasts
    ├── tul-demo/   # Full desktop demo mirroring TulWEB's demo/app.js
    ├── tul-paint/  # Multi-layer desktop paint studio built with TulRUST + GPUI Kit
    └── tul-studio/ # GPUI sandbox runner, Playwright-style Rust API, live recorder & test studio
```

## Build, Test & Run

```bash
# Run all unit & integration tests
cargo test --workspace

# Build all crates and binaries
cargo build --workspace

# Run Clippy checks
cargo clippy --workspace --all-targets

# Launch the interactive desktop demo
cargo run -p tul-demo

# Launch the TulPaint studio app
cargo run -p tul-paint

# Launch TulStudio (GPUI Playwright sandbox & test runner)
cargo run -p tul-studio --bin tul-studio
```

See [crates/tul-studio/README.md](crates/tul-studio/README.md) for full documentation on instrumenting GPUI apps, writing Rust Playwright tests (`Page` / `Locator` / `expect`), recording scripts, and the NDJSON IPC protocol.

## TulWEB Parity Highlights

- **Arena-based Layout Tree (`tul-core`)**: Nested `row`, `column`, `stack`, and `component` nodes compatible with TulWEB's JSON config format (`size` in flex weights, `px`, or `%`; `minWidth`/`minHeight`).
- **Configurable Tab Positions**: `top`, `bottom`, `left`, `right`, and `headless` per stack, plus tab overflow `‹›` dropdown.
- **Interactive Splitters**: Drag resize with minimum-size clamping, double-click 50/50 reset, keyboard resize (`Arrow` / `Shift+Arrow`), and automatic lock when adjacent to a minimized stack.
- **Drag & Drop**: Tab reordering (`tab_insert`), center-25% stacking, 4-quadrant splitting (`top`/`bottom`/`left`/`right`), empty-root drops, and external sidebar drag sources.
- **Stack Controls & Popout Windows**: Minimize/maximize mutual exclusion, `preventEmptyClosure`, `closeable: false`, and native multi-window popouts with re-integration on close.
- **6 Themes**: Orbit Workstation, Executive Workstation, Industrial Graphite, Phosphor Terminal, Pro Light, and 90's Workstation.
- **Keyboard Shortcuts**: `Cmd/Ctrl+S` (save request), `Cmd/Ctrl+W` (close active tab), `Alt+Arrow` (spatial focus navigation).

