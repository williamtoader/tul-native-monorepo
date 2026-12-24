# `tul-mcp`

Stdio **Model Context Protocol (MCP)** server bridging AI agents to [`tul-ctl`](../tul-ctl/README.md) with automatic RAII `SessionGuard` teardown when the server exits.

## Exposed Tools

| Tool | Description |
| --- | --- |
| `doctor` | Check `tul-native` environment health (`lldb-dap`, `rust-analyzer`, `DEVELOPER_DIR`). |
| `list_sessions` | List active `tul-ctl` broker sessions. |
| `launch_target` | Launch a `tul-gpui` target binary under a tracked session with RAII teardown. |
| `stop_session` | Stop a running `tul-ctl` session. |
| `audit_and_annotate` | Run `tul-ctl audit` (optional `contrast`, `format`: `sarif`/`json`). |
| `eval_js` | Evaluate JavaScript in the target's DevTools V8 REPL. |
| `replay_trace` | Replay an NDJSON DAP trace with optional fault injection. |
| `reload_plugin` | Hot-reload one or all WASM plugins in a running TulStudio session (`reset_state` optional). |

## Build & Run

```bash
# Build both tul-ctl (sibling binary) and tul-mcp
cargo build -p tul-ctl -p tul-mcp

# Start MCP stdio server
./target/debug/tul-mcp
```

`tul-mcp` resolves `tul-ctl` from the same directory as its own executable (falling back to `PATH`).

## Back

See the root [README.md](../../README.md).
