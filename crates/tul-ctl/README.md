# `tul-ctl`

Zero-GUI command-line client for inspecting, auditing, automating, screenshotting, diffing, debugging, and hot-reloading live GPUI applications instrumented with [`libdevtuls`](../libdevtuls/README.md).

Dependency-guarded in CI to carry **zero** `gpui` or `tree-sitter` dependencies.

## Command Groups

| Group | Subcommands |
| --- | --- |
| **Sessions & Health** | `start`, `targets`, `attach`, `stop`, `list`, `doctor` |
| **Inspection & Audits** | `layout`, `audit`, `nesting`, `matrix`, `state`, `focus`, `paint-flash`, `highlight` |
| **Screenshots & Diffs** | `shot`, `diff`, `layout-diff` |
| **Interaction** | `click`, `hover`, `fill`, `press`, `scroll`, `resize` |
| **Commands & Plugins** | `cmd`, `reload-plugin` (`--reset-state`) |
| **Scripting & Debugging** | `eval`, `repl`, `run-suite`, `dap-probe`, `replay` |

## Common Examples

```bash
# Check environment tooling (lldb-dap, rust-analyzer, DEVELOPER_DIR)
./target/debug/tul-ctl doctor

# Start an instrumented app and audit layout + WCAG contrast as SARIF
./target/debug/tul-ctl start ./target/debug/tul-paint --name paint --viewport 1280x800
./target/debug/tul-ctl audit --name paint --contrast --format sarif

# Capture an annotated screenshot of a specific element
./target/debug/tul-ctl shot --name paint --id toolbar --pad 8 --annotate --out toolbar.png

# Hot-reload a rebuilt WASM plugin in a running TulStudio session
./target/debug/tul-ctl reload-plugin --name studio tul-plan-rs

# Stop the session
./target/debug/tul-ctl stop --name paint
```

## Testing

```bash
cargo test -p tul-ctl
```

## Back

See the root [README.md](../../README.md).
