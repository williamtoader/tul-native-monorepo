# Technical Plan: TulStudio Debugger Subsystem (`tul-dap` & `DebuggerPanel`)

**Spec**: [spec.md](file:///Users/madnerd/tul-rust/specs/005-debugger-subsystem/spec.md) | **Tasks**: [tasks.md](file:///Users/madnerd/tul-rust/specs/005-debugger-subsystem/tasks.md) | **Linked Plans**: `P-5`, `P-10`, `P-19`, `P-25`, `P-26` (`T-47` in `P-11`)

---

## Constitution Check

| Article | Gate | Status |
|---|---|---|
| **I. 120fps Main-Thread Sanctity** | Cargo builds (`build_cargo_target`), `DapClient` background reader thread, and variable/stack/evaluate RPCs run off the GPUI UI thread | PASS |
| **II. Capability-Sandboxed Extensibility** | Plugin DAP discovery (`discover_plugin_dap`) respects `plugin.toml` `dap` capability; Sandbox IDE host isolates native plugin debugging | PASS |
| **III. Inspectable & Testable** | Stable `dbg-*` / `bp-*` button IDs, `debug_load_mock_state` / `debug_clear_mock_state`, headless `tul-ctl dap-probe` & `tul-ctl replay`, unit tests in `tul-dap` & `tul-studio` | PASS |
| **IV. Spec-First & Unified Tracking** | Brown-field subsystem spec at `specs/005-debugger-subsystem/` linked to `P-10`, `P-25`, `P-26`, and `P-11` (`T-47`) | PASS |
| **V. GPUI UI & Resource Invariants** | `DebuggerPanel` sub-tab scroll lists, modals/inputs, and `FileEditorPanel` EOL `InlineText` decorations adhere to GPUI scroll and theme-agnostic invariants | PASS |
| **VI. Verification Before Completion** | `cargo test -p tul-dap`, `cargo test -p tul-studio --lib`, `cargo run -p tul-lint -- --strict` | PASS |

---

## Architecture & Component Map

```
+-----------------------------------------------------------------------+
|  crates/tul-studio (GPUI UI & State)                                  |
|   ├── panels/debugger.rs (1,999 LOC)                                  |
|   │     ├── DebugSubTab::Debugger (Threads, Call Stack, Scopes/Vars,  |
|   │     │                          Evaluator, Watches)                |
|   │     ├── DebugSubTab::Console  (Categorized Output + DAP REPL)     |
|   │     ├── DebugSubTab::Breakpoints (Enable, Condition, Mute, Clear) |
|   │     └── DebugSubTab::Plugin   (Tier 1 WASM Trace/Replay/Reload +  |
|   │                                Tier 2 Native DAP / Sandbox IDE)   |
|   ├── panels/file_editor.rs       (Gutter breakpoints + EOL InlineText|
|   │                                debug values + active line focus)  |
|   └── state/debug_ops.rs (2,579 LOC)                                  |
|         └── Orchestrates builds, sessions, events, watches, mock state|
+-----------------------------------+-----------------------------------+
                                    |
                                    v
+-----------------------------------------------------------------------+
|  crates/tul-dap (1,859 LOC)                                           |
|   ├── lib.rs           (180 LOC): Domain types, Breakpoint, DebugEvent|
|   ├── dap.rs           (537 LOC): Bounded Content-Length stdio/TCP    |
|   │                               DapClient, discover_lldb_dap, trace |
|   ├── session.rs       (751 LOC): DebugSession lifecycle, stepping,   |
|   │                               breakpoints, stack/scopes/vars/eval |
|   ├── cargo_targets.rs (213 LOC): Target discovery + debug builds     |
|   └── replay.rs        (178 LOC): NDJSON TraceFrame & FaultMode replay|
+-----------------------------------+-----------------------------------+
                                    |
          +-------------------------+-------------------------+
          v                         v                         v
+-------------------+   +-----------------------+   +-------------------+
| lldb-dap /        |   | Plugin DAP (TCP)      |   | Headless Tooling  |
| lldb-vscode /     |   | e.g., go-lang-rs ->   |   | tul-ctl dap-probe |
| codelldb (stdio)  |   | dlv dap               |   | tul-ctl replay    |
+-------------------+   +-----------------------+   | tul-mcp           |
                                                    +-------------------+
```

---

## Exact Crate & File Scope

- **`crates/tul-dap/src/lib.rs`** (180 LOC): Shared types (`DebugTargetKind`, `CargoDebugTarget`, `Breakpoint`, `DebugSessionStatus`, `DebugThread`, `DebugStackFrame`, `DebugScope`, `DebugVariable`, `WatchItem`, `DebugConsoleCategory`, `DebugConsoleLine`, `DebugSubTab`, `DebugEvent`).
- **`crates/tul-dap/src/dap.rs`** (537 LOC): `DapClient` stdio/TCP transport, `read_dap_message` / `write_dap_message`, `MAX_DAP_HEADER_LINE_BYTES` / `MAX_DAP_HEADERS` / `MAX_DAP_CONTENT_LENGTH`, `discover_lldb_dap`, `DapTraceEntry` ring buffer.
- **`crates/tul-dap/src/session.rs`** (751 LOC): `DebugSession` (`launch`, `launch_with_adapter`, `attach`, stepping, breakpoints, `threads`, `stack_trace`, `scopes`, `variables`, `evaluate`, `disconnect`, `drain_events`, `dap_trace`).
- **`crates/tul-dap/src/cargo_targets.rs`** (213 LOC): `discover_cargo_targets`, `parse_cargo_artifact_executable`, `build_cargo_target`.
- **`crates/tul-dap/src/replay.rs`** (178 LOC): `TraceFrame`, `FaultMode`, `ReplayReport`, `parse_ndjson_trace`, `format_ndjson_trace`, `replay_frames_with_fault`.
- **`crates/tul-studio/src/studio/state/debug_ops.rs`** (2,579 LOC): `StudioState` breakpoint/session/watch/inline-decoration/plugin-debug/sandbox orchestration.
- **`crates/tul-studio/src/studio/panels/debugger.rs`** (1,999 LOC): `DebuggerPanel` GPUI UI across all 4 `DebugSubTab` views.
- **`crates/tul-studio/src/studio/debugger/mod.rs`** (1 LOC): Module placeholder for future extraction from `debug_ops.rs` / `panels/debugger.rs`.
- **`crates/tul-ctl/` & `crates/tul-mcp/`**: CLI `dap-probe` & `replay`, MCP `replay_trace`.

---

## Verification Commands

- **DAP Crate Tests**:
  ```sh
  DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test -p tul-dap
  ```
- **Studio Library Tests** (includes `resolve_var_mut_handles_nested_paths_and_oob`):
  ```sh
  DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test -p tul-studio --lib
  ```
- **Static Lint**:
  ```sh
  DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo run -p tul-lint -- --strict
  ```
- **Headless CLI Verification**:
  - `./target/debug/tul-ctl replay --trace <trace.ndjson> --fault oversized-frame`
  - `./target/debug/tul-ctl dap-probe <binary> --bp <file:line> --stop-on-entry`
