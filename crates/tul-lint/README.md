# `tul-lint`

Fast static linter enforcing `tul-native` architecture, security, and GPUI invariants across `crates/`, plus cross-platform `#[cfg(...)]` diff reporting (`xcheck`).

## Active Rules

| Code | Severity | Rule |
| --- | --- | --- |
| `E001` | error | Synchronous `window.remove_window()` inside `render()` without `window.defer(...)`. |
| `E002` | error | Shelling out to `stty` inside `tul-ctl` (must use native `termios` / cooked fallback). |
| `E003` | error | `.test_support()` chained without a preceding `.id(...)` (causes non-unwinding prepaint panic). |
| `W001` | warning | `std::thread::sleep` inside `background_executor().spawn` (use `executor.timer(...).await`). |
| `W002` | warning | `.lock().unwrap()` inside DAP/LSP transport clients (recover poisoned locks cleanly). |
| `W003` | warning | Blocking `std::fs::{read, read_to_string, write, read_dir}` calls inside `render()`. |

## Usage

```bash
# Scan workspace (fail on errors and warnings)
cargo run -p tul-lint -- --strict

# Compare two source trees and report added/removed/modified files and #[cfg(...)] deltas
cargo run -p tul-lint -- xcheck --baseline <dir_a> --candidate <dir_b> [--out report.md]
```

## Testing

```bash
cargo test -p tul-lint
```

## Back

See [`.specify/memory/constitution.md`](../../.specify/memory/constitution.md) and the root [README.md](../../README.md).
