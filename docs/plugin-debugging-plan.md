# Plan: WASM Plugin Debugging in TulStudio

> Status: **Implemented (Option 1: Tier 1 WASM Trace/Replay + Tier 2 Native DAP Proxy + Sandbox IDE Host)**

## 1. Requirement Summary
Enable TulStudio developers to debug WASM plugins (written in Rust via `tul-plugin-sdk`, Go, or any WASM language) with an IDE-native experience — covering live host/guest observability, state/KV/UI inspection, deterministic event replay, and source-level stepping where supported.

---

## 2. Multi-Perspective Design Analysis

### Business Analyst
- **Goal:** Cut plugin authoring and bug-fix cycles from minutes (blind `log` + rebuild + guess) to seconds (live host call trace, state/KV inspector, trap diagnostics, and source-level debugging).
- **Success Criteria:**
  1. A plugin developer can see **why** a plugin failed (traps, fuel exhaustion, permission denials, malformed UI JSON) without leaving TulStudio.
  2. A developer can inspect and edit a plugin's live KV store, settings, rendered `UiNode` tree, and `tul_host::*` call trace in real time.
  3. A developer can set source breakpoints and step through plugin logic (Rust or Go) using the native **Debugger** panel.

### UX Designer
- **Zero Clutter:** Do not add another permanent sidebar tab. Integrate plugin debugging into existing native surfaces:
  1. **Run Configurations (`Debug Plugin (<id>)`):** Select a plugin in the topbar Run Config dropdown and click **Debug** — opens the native **Debugger** panel and attaches a plugin debug session.
  2. **Debugger Panel (`Plugin Trace` / `Host Calls` / `KV & State` sub-tabs):** When debugging a plugin, show:
     - **Host Call Timeline:** Chronological stream of `plugin_init`, `plugin_render`, `plugin_on_event`, `plugin_poll_tick`, and every `tul_host::*` import call with arguments, return code (`HostError`), fuel consumed, and duration (μs).
     - **KV & Settings Inspector:** Live key/value view with inline edit/reset and snapshot export.
     - **UI Tree & Event Replay:** Rendered `UiNode` tree diff + "Replay Last Event" / "Inject Event" buttons.
     - **Trap / Error Banner:** Clear stack/export name, fuel remaining, and link to hot-reload after fixing.
  3. **Source-Level Stepping:** For Rust/Go plugin logic, allow stepping in the native **Debugger** panel with gutter breakpoints, locals, and call stack.

### Senior Engineer
- **Core Technical Constraint:** `tul-plugin-host` executes plugins inside **`wasmi 0.40`** (a portable WASM interpreter). `wasmi` excels at sandboxing, fuel metering, and host-call interception, but it does **not** emit native machine code with JIT DWARF symbols for `lldb-dap`.
- **Therefore, Plugin Debugging splits cleanly into two complementary layers:**
  1. **Layer A — Live WASM Host-Boundary Debugger (works for *every* WASM language in `wasmi`):**
     - Host-call tracing ring buffer, fuel profiling, KV/settings/UI-tree live inspection, trap diagnostics, "pause before/after `plugin_on_event`" virtual breakpoints, and deterministic event recording/replay.
  2. **Layer B — Source-Level Breakpoint & Stepping Debugger (Rust + Go):**
     - Because `tul-plugin-sdk` already compiles on native targets (`#[cfg(not(target_arch = "wasm32"))]`), a **Native Debug Harness** lets developers step through the exact same `Plugin` Rust/Go code line-by-line in `lldb-dap` / `dlv dap` with real host calls proxied over IPC.

---

## 3. Architecture: Recommended Approach & Alternatives

### Recommended Approach: Two-Tier Plugin Debugger (Layer A in `wasmi` + Layer B Native/DAP Harness)

#### Tier 1 — Live WASM Inspector & Host-Call Debugger (`tul-plugin-host` + `tul-studio`)
- `crates/tul-plugin-host/src/lib.rs`:
  - Add `PluginDebugTrace` ring buffer (`VecDeque<HostCallTrace>`, cap ~500 entries) on `HostState`, recording: `seq`, `timestamp_ms`, `kind` (`ExportCall` | `HostImport` | `Trap`), `name` (e.g. `host_kv_set`, `plugin_on_event`), `summary` (sanitized args/key), `result_code`, `fuel_used`, `duration_us`.
  - Add `DebugHooks` on `WasmPluginInstance`:
    - `break_on_event: bool` / `break_on_host_error: bool` (pauses event dispatch or captures a frozen state snapshot when a host import returns `< 0` like `PERMISSION_DENIED` or `QUOTA_EXCEEDED`).
    - `inspect_snapshot() -> PluginDebugSnapshot` (manifest, `kv`, `settings`, `logs`, `last_ui_tree`, `last_error`, `fuel_stats`, `recent_traces`).
    - `record_events: bool` + `replay_events(&mut self, events: &[UiEvent])` for deterministic bug reproduction.
- `crates/tul-studio/src/main.rs` & `crates/tul-ctl`:
  - Expose DevTools commands: `plugins.trace`, `plugins.inspect`, `plugins.replay_event` so both humans and AI agents (`tul-mcp`) can debug plugins programmatically.
- `crates/tul-studio/src/studio/panels/debugger.rs`:
  - When a `PluginDebug` session is active, render the **Host Call Trace**, **KV & Settings**, **Rendered UI Tree**, and **Fuel/Trap Summary** right inside the native Debugger panel, with a **Hot-Reload & Re-run** button.

#### Tier 2 — Source-Level Line Stepping (`lldb-dap` / `dlv dap` via Native Host-Proxy Harness)
- `crates/tul-plugin-sdk/src/lib.rs`:
  - Add an optional `native-debug` feature where `#[cfg(not(target_arch = "wasm32"))]` host calls (`host::kv`, `host::tools`, `host::context`, `host::log`) proxy over a local Unix socket / TCP channel to `tul-studio`'s live `PluginManager` instead of returning stubs.
- `crates/tul-studio/src/studio/run_configs.rs` & `debug_ops.rs`:
  - Add `RunConfigKind::DebugPlugin { plugin_id: String, mode: "wasm_trace" | "native_dap" }`.
  - In `native_dap` mode, `tul-studio` builds the plugin's native debug harness binary and launches it under `lldb-dap` (Rust) or `dlv dap` (Go) in the existing Debugger panel — giving real gutter breakpoints, variable inspection, watch expressions, and step-over/into/out while interacting with the live IDE UI.

### Alternative 1: Swap `wasmi` for `wasmtime` with DWARF/LLDB JIT Debugging
- **Pros:** Single execution engine; works for any language emitting DWARF in `.wasm`.
- **Cons:** Heavy dependency/compile-time increase; attaching `lldb-dap` to `tul-studio` pauses the entire IDE UI on breakpoints; macOS LLDB JIT-DWARF support for Wasmtime is fragile.

### Alternative 2: Out-of-Process Plugin Host + Custom WASM DAP Server
- **Pros:** True in-WASM stepping without freezing the IDE; language-agnostic; exact parity with production WASM execution.
- **Cons:** Significant engineering effort (custom DWARF line/variable evaluator in `gimli` + custom WASM DAP server + IPC plugin host split). Best suited as a Horizon 3 upgrade once plugins move out-of-process.

---

## 4. Data Flow

```text
[Plugin Author clicks Debug on Plugin]
       │
       ├──► Tier 1 (WASM Trace / Inspector — always available)
       │      tul-studio ──► WasmPluginInstance (wasmi 0.40)
       │                         ├─ records ExportCall / HostImport / Fuel / Trap
       │                         ├─ snapshots KV, Settings, UiNode tree
       │                         └─ streams to native Debugger panel + tul-ctl
       │
       └──► Tier 2 (Source-Level Stepping — Rust / Go)
              tul-studio ──► lldb-dap / dlv dap ──► Plugin Native Debug Harness
                                                         │ (IPC host proxy)
                                                         ▼
                                                 tul-studio HostState
                                            (live KV, UI panel, tools, context)
```

---

## 5. Edge Cases & Risks
- **Overhead of tracing:** Only record `poll_tick` entries when `poll_tick` returns `true` (dirty) or invokes a host import; keep tracing behind an opt-in `debug_enabled: bool` flag on `HostState`.
- **Sensitive data in trace logs:** Redact `SettingKind::Secret` values and truncate large KV payloads (>256 bytes) in trace summaries.
- **Hot-reload during active debug session:** Preserve `debug_enabled` across reload and append a `"plugin_reloaded"` marker to the trace timeline.
- **Tier 2 parity drift:** Keep Tier 1 (`wasmi` live trace + trap/fuel diagnostics) as the source of truth for WASM-specific issues (memory limits, fuel traps, ABI serialization).

---

## 6. Implementation Phases
1. **Phase 1 (Tier 1 — Live WASM Debugger in `tul-plugin-host` & `tul-studio`):** `HostCallTrace` ring buffer, `PluginDebugSnapshot`, break-on-host-error / trap capture, `plugins.trace` & `plugins.inspect` DevTools commands, and a Plugin Debugger view inside the native Debugger panel + `tul-ctl`.
2. **Phase 2 (Event Recording & Deterministic Replay):** Record `UiEvent` sequences from live panel interaction, save/replay them on demand, and diff rendered `UiNode` trees.
3. **Phase 3 (Tier 2 — Native Source-Level Stepping Harness):** Add `native-debug` IPC proxy mode to `tul-plugin-sdk` + `DebugPlugin` run configuration wired to `lldb-dap` / `dlv dap`.
