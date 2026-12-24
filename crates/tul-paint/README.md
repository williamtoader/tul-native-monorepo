# `tul-paint`

Multi-layer GPU-accelerated desktop paint studio built on [`tul-core`](../tul-core/README.md), [`tul-gpui`](../tul-gpui/README.md), [`tul-ui`](../tul-ui/README.md), and `gpui-kit 1.0.0`.

## Highlights

- Dockable studio layout with a headless tools sidebar stack configured with `disable_tab_drop: true` so external tabs cannot pollute the tool palette.
- Full theme switching via `tul-gpui`'s 6 built-in themes and semantic tokens.
- Instrumented with [`libdevtuls`](../libdevtuls/README.md) for live inspection, WCAG contrast auditing, and TypeScript E2E layout box-model tests under `e2e/`.

## Build, Run & Test

```bash
# Launch TulPaint (macOS: prefix with DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer)
cargo run -p tul-paint

# Run E2E suites
cargo test -p tul-paint
```

## Back

See the root [README.md](../../README.md).
