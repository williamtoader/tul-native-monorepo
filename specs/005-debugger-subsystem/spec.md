# Feature Specification: TulStudio Debugger Subsystem (`tul-dap` & `DebuggerPanel`)

**Feature Branch**: `main` (Brown-Field Baseline)  
**Created**: 2026-12-16  
**Status**: Active Baseline  
**Linked Plans**: `P-5`, `P-10`, `P-19`, `P-25`, `P-26` (remaining extension delta: `T-47` in `P-11`)  
**Input**: User request: "write a spec for the debugger subsystem"

---

## Overview

The TulStudio Debugger Subsystem provides native Debug Adapter Protocol (DAP) debugging, inline editor variable annotations, two-tier WASM plugin debugging, and deterministic DAP trace replay/probing. It spans `crates/tul-dap` (protocol client, session lifecycle, Cargo target discovery/build, and NDJSON replay/fault injection), `crates/tul-studio` (`state/debug_ops.rs`, `panels/debugger.rs`, `FileEditorPanel`), and headless CLI/MCP tooling (`tul-ctl dap-probe`, `tul-ctl replay`, `tul-mcp replay_trace`).

---

## User Scenarios & Testing *(mandatory)*

### User Story 1 — Native Rust & Multi-Language DAP Debugging (`lldb-dap` & Plugin DAP / `dlv dap`) (Priority: P0)

As a systems or application developer, I want to discover Cargo or plugin-backed debug targets, build with debug symbols, launch or attach a DAP session (`lldb-dap` / `dlv dap`), and control execution (`Resume`, `Pause`, `Stop`, `Restart`, `Step Over`, `Step Into`, `Step Out`, `Run to Cursor`, `Stop on Entry`).

**Why this priority**: Core debugging loop for daily Rust, Go, and native-plugin development.

**Independent Test**: Open a Cargo project or Go workspace, select a target (`refresh_debug_targets` / `select_next_debug_target`), click `dbg-btn-start`, pause at a breakpoint or `Stop on Entry`, and step through frames via `dbg-btn-step-over` / `dbg-btn-step-into` / `dbg-btn-step-out` / `dbg-btn-resume` / `dbg-btn-stop`.

**Acceptance Scenarios**:

1. **Given** a Cargo workspace, **When** `discover_cargo_targets` runs, **Then** `Bin`, `Example`, and `Test` targets are enumerated; starting debug runs `build_cargo_target` off the UI thread, resolves the executable via `parse_cargo_artifact_executable`, discovers `lldb-dap` / `lldb-vscode` / `codelldb`, and launches `DebugSession::launch`.
2. **Given** an active `.go` file or Go run configuration with `go-lang-rs` loaded, **When** `discover_plugin_dap("go")` resolves `dlv dap` (or `start_go_debug_session`), **Then** `DapClient::spawn_tcp_client_addr` connects over TCP (`DebugSession::launch_with_adapter`) and supports full launch/stepping/inspection.
3. **Given** an active session is `Running`, **When** the user clicks `Pause` (`dbg-btn-pause`), `Stop` (`dbg-btn-stop`), or `Restart` (`debug_restart` / `rerun_last_debug_binary`), **Then** `DebugSession` transitions cleanly between `Running`, `Paused { reason, thread_id }`, and `Terminated(exit_code)`.

---

### User Story 2 — Breakpoints & Conditional Execution (`DebugSubTab::Breakpoints`) (Priority: P0)

As a developer, I want to toggle source breakpoints directly from the editor or debugger, enable/disable or mute all breakpoints, attach conditional expressions, and see adapter verification feedback.

**Why this priority**: Breakpoints are the primary mechanism for deterministic program inspection.

**Independent Test**: Toggle a breakpoint in `FileEditorPanel` (`toggle_breakpoint`), open `DebugSubTab::Breakpoints`, disable (`bp-en-*`), add a condition (`bp-cond-*`), mute all (`dbg-btn-mute`), or clear all (`dbg-bps-clear-btn`), and verify `set_breakpoints_for_file` syncs to the active `DebugSession`.

**Acceptance Scenarios**:

1. **Given** source files open in `FileEditorPanel`, **When** a breakpoint is toggled at `(path, line)`, **Then** `Breakpoint` records track `id`, `enabled`, `condition`, `verified`, and `message`, syncing with `DebugSession::set_breakpoints_for_file`.
2. **Given** `dbg-btn-mute` is toggled on, **When** breakpoints are synced to the adapter, **Then** breakpoints are temporarily suppressed without losing user definitions or conditions.
3. **Given** the adapter emits `DebugEvent::BreakpointVerified`, **When** `apply_debug_events` processes it, **Then** each matching breakpoint displays verified/unverified status and diagnostic reason.

---

### User Story 3 — Call Stack, Variables, Watches, REPL & Inline Debug Values (`DebugSubTab::Debugger` & `Console`) (Priority: P1)

As a developer paused at a breakpoint, I want to inspect threads, call stack frames, expandable scopes/variables, persistent watch expressions, an expression evaluator, a DAP REPL console, and inline EOL variable values inside the code editor.

**Why this priority**: Paused inspection turns breakpoints into actionable root-cause analysis.

**Independent Test**: Pause at a breakpoint (or load deterministic mock state via `debug_load_mock_state`), switch threads/frames (`debug_select_thread`, `debug_select_frame`), expand a nested variable (`debug_toggle_expand_variable`), evaluate an expression (`dbg-eval-btn`), add a watch (`dbg-add-watch-btn`), send a REPL command (`dbg-repl-send-btn`), and confirm `InlineText` values appear in `FileEditorPanel`.

**Acceptance Scenarios**:

1. **Given** `DebugSessionStatus::Paused`, **When** `threads`, `stack_trace`, `scopes`, and `variables` resolve, **Then** `DebuggerPanel` displays threads, stack frames (highlighting user frames and dimming `is_library` frames), and expandable variable trees keyed by `variables_reference`.
2. **Given** the paused file is open in `FileEditorPanel`, **When** `refresh_inline_debug_decorations` runs, **Then** scalar variable values are published as non-wrapping EOL `EditorDecoration::InlineText` annotations alongside the active execution line (`active_debug_location`).
3. **Given** the `Console` sub-tab (`DebugSubTab::Console`) is open, **When** stdout/stderr/console/error events arrive or a user submits a REPL expression (`dbg-repl-send-btn`), **Then** output renders color-coded by `DebugConsoleCategory` and `evaluate` results appear inline.

---

### User Story 4 — Two-Tier WASM Plugin Debugging & Sandbox IDE Host (`DebugSubTab::Plugin`, `P-25`) (Priority: P1)

As a plugin author, I want both lightweight WASM trace/replay debugging (Tier 1) and 1-click native Rust/Go DAP debugging inside an isolated Sandbox IDE host (Tier 2), so I can debug plugins safely without destabilizing my main IDE window.

**Why this priority**: Essential developer workflow for `tul-native`'s out-of-workspace WASM plugin ecosystem.

**Independent Test**: Switch to `DebugSubTab::Plugin`, pick a loaded plugin (`dbg-plg-pick-*`), toggle Tier 1 tracing/recording (`dbg-plugin-trace-toggle`, `dbg-plugin-record-toggle`) and replay (`dbg-plugin-replay-btn`), or launch Tier 2 `dbg-plugin-native-sandbox-btn` (`build_and_debug_native_plugin_in_sandbox`).

**Acceptance Scenarios**:

1. **Given** `DebugSubTab::Plugin` is active, **When** a plugin is selected (`dbg-plg-pick-*`), **Then** the user can toggle Tier 1 host-call/event tracing, record & replay traces, and hot-reload the plugin (`dbg-plugin-reload-btn`).
2. **Given** a Rust or Go plugin source crate, **When** the user clicks `dbg-plugin-native-btn` or `dbg-plugin-native-sandbox-btn` (or `dbg-plugin-sandbox-btn`), **Then** TulStudio builds the native debug target (`native-debug`), launches an isolated Sandbox IDE host (distinguished by a red bottom status bar), and attaches `lldb-dap` / `dlv dap` to the plugin.

---

### User Story 5 — Deterministic Trace Replay, Fault Injection & Zero-GUI Probing (Priority: P1)

As a QA engineer or AI agent, I want bounded DAP wire tracing, NDJSON trace replay with fault injection, headless `tul-ctl dap-probe`, and mock UI state loaders so debugger correctness and resilience can be verified in CI without a live GUI.

**Why this priority**: Ensures protocol safety and UI regression coverage without flaky interactive runs.

**Independent Test**: Run `cargo test -p tul-dap` and `tul-ctl replay --trace <file.ndjson> --fault oversized-frame`, or run `tul-ctl dap-probe <binary> --bp main.rs:10`.

**Acceptance Scenarios**:

1. **Given** an active `DapClient`, **When** DAP requests/responses/events flow, **Then** a bounded 200-entry ring buffer (`MAX_DAP_TRACE = 200`) records `DapTraceEntry` frames accessible via `dap_trace()`.
2. **Given** an NDJSON trace file, **When** `replay_frames_with_fault` (or `tul-ctl replay` / `tul-mcp replay_trace`) runs with `FaultMode::{None, OversizedFrame, Eof, CorruptHeader}`, **Then** malformed/oversized frames are cleanly rejected and summarized in `ReplayReport`.

---

## Security, Protocol Limits & Edge Cases

- **Bounded DAP Wire Parsing**: `read_dap_message` enforces `MAX_DAP_HEADER_LINE_BYTES = 8 KiB`, `MAX_DAP_HEADERS = 32`, and `MAX_DAP_CONTENT_LENGTH = 16 MiB`, rejecting malformed or unbounded payloads with `InvalidData` rather than exhausting memory.
- **Adapter Subprocess Lifecycle**: Every `DapClient` request carries an explicit `Duration` timeout; `DebugSession::disconnect` and `DapClient::kill` ensure child debuggers and target processes are reaped on stop/drop/error.
- **Missing Adapters**: When `discover_lldb_dap` or `dlv` is absent, `DebugSessionStatus::Error` surfaces a clear diagnostic in `DebuggerPanel` and `DebugConsoleLine` without panicking.
- **Main-Thread Protection**: Cargo discovery/compilation (`build_cargo_target`), DAP socket/stdio I/O, and variable expansion run off the GPUI UI thread, pushing batched `DebugEvent`s back to `StudioState`.
- **Unverified / Orphaned Breakpoints**: Breakpoints set in files not yet loaded by the target remain `verified: false` until `BreakpointVerified` arrives or the target loads symbols.

---

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001 (DAP Transport & Framing)**: `crates/tul-dap` MUST implement `Content-Length` framed DAP client transport over both child-process stdio (`DapClient::spawn` / `spawn_with_args`) and TCP (`DapClient::spawn_tcp_client_addr`) with bounded header/body limits (`8 KiB` line, `32` headers, `16 MiB` body).
- **FR-002 (Target Discovery & Build)**: `cargo_targets.rs` MUST discover `Bin`, `Example`, and `Test` targets in Cargo workspaces and build debug binaries (`build_cargo_target`) returning the resolved executable path.
- **FR-003 (Session Lifecycle & Stepping)**: `DebugSession` MUST support `launch`, `launch_with_adapter`, `attach`, `continue_exec`, `pause`, `step_over`, `step_into`, `step_out`, `threads`, `stack_trace`, `scopes`, `variables`, `evaluate`, `set_breakpoints_for_file`, and `disconnect`.
- **FR-004 (Breakpoint Management)**: `StudioState` MUST manage per-file breakpoints (toggle, enable/disable, conditional expression, clear, mute all) and synchronize verified state from `DebugEvent::BreakpointVerified`.
- **FR-005 (Debugger UI & Inline Values)**: `DebuggerPanel` MUST expose `Debugger`, `Console`, `Breakpoints`, and `Plugin` sub-tabs (`DebugSubTab`) with inspectable `dbg-*` / `bp-*` button IDs, and publish paused EOL `InlineText` variable values to `FileEditorPanel`.
- **FR-006 (Plugin Debugging)**: `StudioState` and `DebuggerPanel` MUST support Tier 1 WASM trace/record/replay/hot-reload and Tier 2 native plugin builds (`native-debug`) + isolated Sandbox IDE host debugging.
- **FR-007 (Trace Replay & Fault Injection)**: `crates/tul-dap/src/replay.rs` MUST parse NDJSON trace frames and validate fault-handling modes (`None`, `OversizedFrame`, `Eof`, `CorruptHeader`), wired to `tul-ctl replay` and `tul-mcp replay_trace`.
- **FR-008 (Headless Probing & Mock State)**: `tul-ctl dap-probe` MUST probe DAP sessions headlessly, and `debug_load_mock_state` / `debug_clear_mock_state` MUST support deterministic UI verification.

### Non-Functional Requirements

- **NFR-001 (120fps Main-Thread Sanctity)**: All Cargo builds, DAP handshakes, and variable/stack RPCs MUST run off the GPUI UI thread.
- **NFR-002 (Bounded Memory)**: `dap_trace` MUST stay capped at `MAX_DAP_TRACE = 200` entries; console buffers and UI lists MUST remain bounded.
- **NFR-003 (Inspectability)**: Every interactive button in `DebuggerPanel` MUST carry stable `.id(...)` (`dbg-*`, `bp-*`), `.label(...)`, and `.min_w(px(22.0))` per `tul-lint --strict` and `tul-ctl audit`.
- **NFR-004 (Cross-Crate Cleanliness)**: `cargo test -p tul-dap`, `cargo test -p tul-studio --lib`, and `cargo run -p tul-lint -- --strict` MUST pass with zero errors.

---

## Key Entities

- **`DapClient` / `DapTraceEntry`**: Framed DAP stdio/TCP client with sequence-matched request/response channels, background reader loop, and 200-entry wire trace ring buffer.
- **`DebugSession`**: High-level session facade managing adapter initialization (`initialize`, `launch`/`attach`, `configurationDone`), event draining (`DebugEvent`), stepping, breakpoints, stack/scope/variable queries, and `evaluate`.
- **`CargoDebugTarget` / `DebugTargetKind`**: Discovered Cargo executable metadata (`Bin`, `Example`, `Test`).
- **`Breakpoint`**: Source breakpoint `{ id, path, line, enabled, condition, verified, message }`.
- **`DebugSessionStatus`**: `{ Idle, Building(String), Running, Paused { reason, thread_id }, Terminated(Option<i64>), Error(String) }`.
- **`DebugThread` / `DebugStackFrame` / `DebugScope` / `DebugVariable` / `WatchItem`**: Paused execution inspection model.
- **`TraceFrame` / `FaultMode` / `ReplayReport`**: Deterministic NDJSON DAP replay and fault-injection primitives.

---

## Known Brown-Field Gaps (Verified from Inspection)

1. **Additional Language DAP Adapters (`T-47` in `P-11`)**: Python (`debugpy`) and JS/TS DAP plugins + custom variable visualizers are not yet shipped (currently `lldb-dap` for Rust/native and `go-lang-rs` / `dlv dap` for Go).
2. **Advanced Breakpoint Types**: Hit-count breakpoints, logpoints (`logMessage`), and exception breakpoints (`setExceptionBreakpoints`) are not yet exposed in `Breakpoint` or `DebuggerPanel`.
3. **Variable Mutation (`setVariable`)**: Variables tree supports expansion and `evaluate` in the evaluator/REPL, but lacks inline `setVariable` editing on locals/fields.
4. **Low-Level Inspection Views**: Disassembly view, raw memory view, and data/hardware watchpoints are not yet implemented.
5. **Studio Debugger Module Organization**: `crates/tul-studio/src/studio/debugger/mod.rs` is currently a 1-line stub while `state/debug_ops.rs` (2,579 LOC) and `panels/debugger.rs` (1,999 LOC) hold all debugger orchestration and rendering.
