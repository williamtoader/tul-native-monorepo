# `tul-dap`

Headless Debug Adapter Protocol (DAP) client, Cargo debug-target builder, and NDJSON trace/fault-injection replay library used by [`tul-studio`](../tul-studio/README.md) and [`tul-ctl`](../tul-ctl/README.md).

## Key APIs

- **Cargo Discovery (`cargo_targets`)**: `discover_cargo_targets`, `build_cargo_target`, and `parse_cargo_artifact_executable` (`Bin`, `Example`, `Test`).
- **DAP Client (`dap`, `session`)**: `discover_lldb_dap` (supports `lldb-dap`, `lldb-vscode`, `codelldb`), `DebugSession`, `Breakpoint`, `DebugSessionStatus`, and `DapTraceEntry` with stepping, call stacks, scopes, watches, and expression evaluation.
- **Deterministic Replay (`replay`)**: `parse_ndjson_trace`, `format_ndjson_trace`, and `replay_frames_with_fault` (`none`, `oversized-frame`, `eof`, `corrupt-header`).

## Safety Guarantees

- Bounded protocol framing (`16 MiB` max `Content-Length`, `8 KiB` max header line, `32` max headers) prevents OOM aborts on malformed adapter output.
- Transport mutexes avoid `.lock().unwrap()` (`tul-lint W002`) so poisoned locks degrade safely.

## Testing

```bash
cargo test -p tul-dap
```

*(Note: tests that bind loopback sockets for `dlv dap` require loopback network access.)*

## Back

See the root [README.md](../../README.md).
