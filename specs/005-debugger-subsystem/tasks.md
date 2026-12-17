# Tasks: TulStudio Debugger Subsystem (`tul-dap` & `DebuggerPanel`)

**Spec**: [spec.md](file:///Users/madnerd/tul-rust/specs/005-debugger-subsystem/spec.md) | **Plan**: [plan.md](file:///Users/madnerd/tul-rust/specs/005-debugger-subsystem/plan.md)

---

## Delivered Baseline

- [x] **P-5**: Ship `crates/tul-dap` (`DapClient`, `DebugSession`, `cargo_targets`, `replay`) and `tul-ctl dap-probe` / `replay` + `tul-mcp replay_trace`, including bounded DAP header/body guards (`8 KiB` line, `32` headers, `16 MiB` body).
- [x] **P-10 (`M1`–`M3`)**: Build `DebuggerPanel` (`Debugger`, `Console`, `Breakpoints`, `Plugin` sub-tabs), breakpoints/conditions/mute, call stack/scopes/variables/watches/REPL, and deterministic mock state (`debug_load_mock_state`).
- [x] **P-19**: Add TCP DAP adapter support (`DapClient::spawn_tcp_client_addr`) and `go-lang-rs` (`dlv dap`) integration.
- [x] **P-25**: Ship Option 1 Plugin Debugging: Tier 1 WASM trace/record/replay + Tier 2 native Rust/Go DAP builds and isolated Sandbox IDE host debugging.
- [x] **P-26 (`T-97`, `T-106`)**: Render automatic EOL `InlineText` debug values in `FileEditorPanel` when paused (`refresh_inline_debug_decorations`).

---

## Follow-Up Backlog (Verified Brown-Field Gaps)

- [ ] **T-47 (`P-11`, P2)**: Add Python (`debugpy`) & JS/TS DAP plugins and custom variable visualizers.
- [ ] **Gap-1 (Advanced Breakpoints)**: Support hit-count breakpoints, logpoints (`logMessage`), and exception breakpoints (`setExceptionBreakpoints`) in `tul-dap` and `DebuggerPanel`.
- [ ] **Gap-2 (Inline Variable Mutation)**: Support DAP `setVariable` editing from the Variables tree inside `DebugSubTab::Debugger`.
- [ ] **Gap-3 (Low-Level Inspection)**: Add disassembly view, raw memory inspection (`readMemory`), and data/hardware watchpoints (`setDataBreakpoints`).
- [ ] **Gap-4 (Module Refactor)**: Extract pure debugger state/helpers out of `state/debug_ops.rs` (2,579 LOC) and `panels/debugger.rs` (1,999 LOC) into `crates/tul-studio/src/studio/debugger/`.
