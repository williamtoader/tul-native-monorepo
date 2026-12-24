# Implementation Plan: Development Steering Feedback Plugin (`feedback-steer-rs`)

**Branch**: `014-feedback-steer-plugin` | **Date**: 2026-12-23 | **Spec**: [spec.md](./spec.md)

## Summary

Deliver `P-38` by extending the plugin ABI/host/SDK with additive `ActiveContext` metadata, `host_capture_snapshot` (`devtools_read`), and `host_agent_handoff` (`clipboard`); exposing non-blocking snapshot/PNG capture helpers in `libdevtuls`; wiring plugin menu shortcut bindings, dock un-minimizing, pre-activation context freeze, atomic snapshot persistence, and ACP Chat handoff in `tul-studio`; and implementing the first-party `plugins/feedback-steer-rs` WASM plugin.

## Technical Context

**Language/Version**: Rust 2024 edition (host crates + WASM guest plugin)

**Primary Dependencies**: `wasmi`, `serde`, `serde_json`, `gpui-kit`, `image`, `tul-plugin-abi`, `tul-plugin-host`, `tul-plugin-sdk`, `libdevtuls`

**Storage**: Plugin KV store (`selected_plan_id`, `recent_captures`, attachment toggles); atomic JSON/PNG files under `<project_root>/.tul-plan/snapshots/`; `.tul-plan/notebook.json` via `tul-plan` CLI

**Testing**: `cargo test -p tul-plugin-abi -p tul-plugin-host -p tul-plugin-sdk -p tul-studio --lib`, `cargo test --manifest-path plugins/feedback-steer-rs/Cargo.toml --offline`, `cargo test --workspace --lib`, `cargo run -p tul-lint -- --strict`

**Target Platform**: macOS / desktop (`tul-studio`) + `wasm32-unknown-unknown` (`plugins/feedback-steer-rs`)

**Performance Goals**: Zero UI-thread blocking for disk writes, PNG encoding, or WASM plugin calls; zero string allocation when editor selection is empty; no WASM re-render on cursor movement alone

**Constraints**: Offline `--offline` WASM build; strict backward compatibility for `ActiveContext` JSON; zero secret leakage

**Scale/Scope**: 5 host crates (`tul-plugin-abi`, `tul-plugin-host`, `tul-plugin-sdk`, `libdevtuls`, `tul-studio`) + 1 new out-of-workspace plugin (`plugins/feedback-steer-rs`)

## Constitution Check

| Article | Compliance | Notes |
|---------|------------|-------|
| **Article I — 120fps Main-Thread Sanctity** | PASS | Snapshot JSON writes, PNG encoding, and `tul-plan` CLI runs execute on `cx.background_executor()`. `capture_current_frame_snapshot` reads current frame state without calling `window.draw()`. `cursor_line`/`cursor_col` are excluded from `PluginPanelView`'s re-render key. |
| **Article II — Capability-Sandboxed Extensibility** | PASS | `host_capture_snapshot` requires `permissions.devtools_read`; `host_agent_handoff` requires `permissions.clipboard`; `tool_runners` restricts guest to `["tul-plan"]`; `host_get_active_context` redacts `selection_snippet` for `is_secret_path` files; snapshot JSON omits `selection_snippet` and `mcp_servers`. |
| **Article III — Inspectable & Testable by Construction** | PASS | Plugin renders via standard `PluginPanelView` `UiNode` tree with tooltips and labels; pure helpers and host integration tests cover all contracts; `tul-lint --strict` verifies static invariants. |
| **Article IV — Spec-First & Unified Tracking** | PASS | `specs/014-feedback-steer-plugin/{spec.md, plan.md, tasks.md}` linked to active `P-38`; task IDs `[T-177]`–`[T-180]` match 1-to-1 with `tul-plan spec sync` / `spec check`. |
| **Article V — GPUI UI & Resource Invariants** | PASS | No new overlays/modals in host; plugin uses `UiNode` primitives rendered by `PluginPanelView`. `open_or_activate_panel` un-minimizes stacks cleanly. |
| **Article VI — Verification Before Completion** | PASS | Sequential `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer` cargo commands, offline WASM build, full test + lint verification, and `spec check` before closing `P-38`. |

## Contracts

### 1. `tul-plugin-abi`
- `ActiveContext` adds optional `#[serde(default)]` fields: `cursor_line: Option<u32>`, `cursor_col: Option<u32>`, `selection_snippet: Option<String>`, `active_panel: Option<String>`, `active_theme: Option<String>`, `latest_layout_snapshot: Option<String>`, `latest_screenshot: Option<String>`.
- `AgentHandoffRequest { prompt: String, #[serde(default)] open_agent_panel: bool }`.

### 2. `tul_host` WASM Imports & `tul-plugin-sdk`
- `host_capture_snapshot(include_screenshot: i32) -> i32`: requires `permissions.devtools_read`; merges pending flag via logical OR.
- `host_agent_handoff(ptr: i32, len: i32) -> i32`: requires `permissions.clipboard`; rejects empty/whitespace prompts with `INVALID_ARGUMENT`.
- SDK wrappers:
  - `host::workspace::capture_snapshot(include_screenshot: bool) -> Result<(), HostError>`
  - `host::agent::handoff(prompt: impl Into<String>, open_agent_panel: bool) -> Result<(), HostError>`

### 3. Layout Snapshot Schema (`.tul-plan/snapshots/layout-<ts>.json`)
```json
{
  "schema_version": 1,
  "captured_at_ms": 1766520000000,
  "context": {
    "workspace_root": "...",
    "active_file": "...",
    "cursor_line": 42,
    "cursor_col": 9,
    "active_panel": "Code View (file_editor)",
    "active_theme": "Orbit (orbit)"
  },
  "workspace_layout": { "...": "tul_core::LayoutConfig" },
  "ui_snapshot": { "...": "libdevtuls::UiSnapshot" }
}
```

## Project Structure

```text
specs/014-feedback-steer-plugin/
├── spec.md
├── plan.md
└── tasks.md

crates/tul-plugin-abi/src/lib.rs
crates/tul-plugin-host/src/lib.rs
crates/tul-plugin-host/src/debug.rs
crates/tul-plugin-sdk/src/lib.rs
crates/libdevtuls/src/agent/input.rs
crates/libdevtuls/src/agent/mod.rs
crates/tul-studio/src/studio/commands.rs
crates/tul-studio/src/studio/state/project_ops.rs
crates/tul-studio/src/studio/state/mod.rs
crates/tul-studio/src/studio/panels/file_editor/mod.rs
crates/tul-studio/src/studio/panels/plugin_panel.rs

plugins/feedback-steer-rs/
├── Cargo.toml
├── Cargo.lock
├── plugin.toml
├── plugin.wasm
└── src/lib.rs
```

## Complexity Tracking

No Constitution violations. All additions are minimal, backward-compatible extensions following existing `tul-plugin-*` and `plugins/tul-plan-rs` conventions.
