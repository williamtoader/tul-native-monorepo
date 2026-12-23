# Implementation Plan: Decouple Tul Framework-Specific Tooling into a Separate IDE Plugin

**Branch**: `011-decouple-tul-framework-plugin` | **Date**: 2026-12-23 | **Spec**: [spec.md](./spec.md)  
**Plan Tracking**: `tul-plan` **P-26 / T-162**

---

## Summary

Extract ~6,698 LOC of Tul-framework-specific tooling from `crates/tul-studio` into a first-party, toggleable WASM plugin (`plugins/tul-devtools-rs/`). Introduce minimal Plugin Host ABI v3 capabilities—zero-copy `UiNode::ImageCanvas`, scoped loopback IPC, and declarative manifest extensions (`[[menu_groups]]`, `[[run_config_templates]]`, `[[status_bar_items]]`, `[[panel_dock_defaults]]`, panel `aliases`)—and execute the migration across 5 reversible phases with side-by-side parity validation.

---

## Technical Context

**Language/Version**: Rust (workspace edition `2024`, WASM `wasm32-unknown-unknown`)  
**Primary Dependencies**: `gpui-kit` `1.0.0`, `tul-core`, `tul-gpui`, `tul-ui`, `tul-plugin-abi` (v3), `tul-plugin-host`, `tul-plugin-sdk`, `libdevtuls` (split into server agent vs client bridge)  
**Storage**: Plugin KV storage + `.tul-studio/workspace.json` (with alias migration)  
**Testing**: `cargo test --workspace --lib`, `cargo run -p tul-lint -- --strict`, offline WASM build, E2E parity suite via `tul-ctl`  
**Target Platform**: macOS Desktop (`TulStudio` native host + `wasmi` plugin sandbox)  
**Project Type**: Multi-crate Rust workspace architectural refactor + new out-of-workspace WASM plugin  
**Performance Goals**: 60–120fps live preview via host-owned GPU texture handles; zero main-thread blocking  
**Constraints**: Preserve Constitution Articles I–VI; strictly loopback-scoped IPC; offline WASM buildability; reversible phased rollout  
**Scale/Scope**: 4 host crates (`tul-plugin-abi`, `tul-plugin-host`, `tul-plugin-sdk`, `tul-studio`), `tul-gpui` (alias registry), `libdevtuls` (optional split), 1 new plugin (`plugins/tul-devtools-rs/`)

---

## Constitution Check

*GATE: Checked against `.specify/memory/constitution.md`.*

| Article | Gate Requirement | Design Compliance & Status |
|---------|------------------|----------------------------|
| **Article I — 120fps Main-Thread Sanctity** | No blocking FS, subprocess, IPC, or large payload copies on UI thread | **PASS** — `ImageCanvas` passes only a `u64` texture handle through the UI tree; host decodes/uploads frames on background threads using latest-frame-wins double buffering. Loopback IPC executes asynchronously. |
| **Article II — Capability-Sandboxed Extensibility** | Explicit `plugin.toml` permissions; least privilege; no ambient network | **PASS** — `permissions.surface_host`, `permissions.loopback_ipc = ["127.0.0.1:*", "[::1]:*"]`, and scoped `tool_runners` enforce strict sandboxing; non-loopback targets are denied host-side. |
| **Article III — Inspectable & Testable by Construction** | `tul-ctl` / `tul-mcp` self-inspection, `.id(...).test_support()`, `tul-lint --strict` | **PASS** — `tul-studio`'s self-inspection hook (`attach_if_env`) stays intact regardless of whether `tul-devtools-rs` is enabled. All migrated plugin UI controls carry deterministic IDs and labels. |
| **Article IV — Spec-First & Unified Tracking** | Spec Kit docs linked to `tul-plan` | **PASS** — Spec/plan/tasks authored under `specs/011-decouple-tul-framework-plugin/` for `T-162` before any decoupling code is written. |
| **Article V — GPUI UI & Resource Invariants** | Overlay/flex invariants, deferred `cx.set_menus()`, proper handle cleanup | **PASS** — Disabling `tul-devtools-rs` releases all `SurfaceHandle`s, drops images via `cx.drop_image()`, closes IPC sockets, and defers `cx.set_menus()` via `cx.spawn`. |
| **Article VI — Verification Before Completion** | `DEVELOPER_DIR` prefix, sequential `cargo`, `--offline` WASM, E2E parity | **PASS** — Phase 5 enforces full parity checklist, `tul-lint --strict`, `cargo test --workspace --lib`, and offline WASM build before deleting legacy core panels. |

---

## Architecture Decision & Alternatives

### Recommended Approach: Capability-Bridged WASM Plugin (`plugins/tul-devtools-rs`)
- Keep all plugin logic inside the existing `wasmi` sandbox with fuel metering and explicit permissions.
- Keep heavy data paths (60fps RGBA frame buffers, loopback TCP socket I/O, child process streams) in generic, reusable host services addressed by opaque handles (`surface_handle: u64`, `ipc_handle: u64`, `tool_handle: u64`).
- **Pros**: Preserves Article II sandbox security, zero ABI fragmentation, cross-platform/hot-reloadable, dogfoods TulStudio's own Plugin API v3 for future third-party framework plugins (Bevy, Iced, SwiftUI, Flutter, etc.).
- **Cons**: Requires designing ABI v3 surface + loopback IPC + manifest extension primitives up front.

### Rejected Alternative 1: Dynamic Rust `cdylib` / `dylib` Host Plugin
- **Why rejected**: Rust has no stable ABI across compiler versions; crashes/UB in a plugin crash the entire IDE; bypasses `wasmi` capability sandboxing (violates Article II); breaks hot-reload and cross-platform packaging.

### Rejected Alternative 2: Compile-Time Cargo Feature Flag Only (`--features tul-devtools`)
- **Why rejected**: Still compiles Tul-specific panels inside `tul-studio` instead of making it a genuine plugin; users cannot toggle it at runtime in Settings → Plugins or install/update it independently.

---

## ABI v3 & Manifest Contract Sketches

### 1. `UiNode::ImageCanvas` (`crates/tul-plugin-abi/src/lib.rs`)
```rust
UiNode::ImageCanvas {
    id: String,
    surface_handle: u64,
    #[serde(default)]
    fit: ImageFit, // Contain | Cover | Actual
    #[serde(default)]
    interactive: bool, // Forward pointer/wheel/key events as UiEvent
    #[serde(default)]
    tooltip: Option<String>,
}
```
Host API (`tul_host`):
- `host_surface_create() -> u64`
- `host_surface_set_frame_from_ipc(surface_handle: u64, ipc_handle: u64) -> i32` (host pulls PNG/BGRA directly from IPC stream into GPU `RenderImage` with latest-frame-wins swap + `cx.drop_image()` on previous frame)
- `host_surface_close(surface_handle: u64) -> i32`

### 2. Scoped Loopback IPC (`crates/tul-plugin-abi/src/lib.rs`)
```toml
[permissions]
loopback_ipc = ["127.0.0.1:*", "[::1]:*"]
surface_host = true
```
Host rejects any target address that does not resolve strictly to loopback (`IpAddr::is_loopback()`) and enforces per-plugin active handle caps and request timeouts.

### 3. Declarative Manifest Extensions (`plugins/tul-devtools-rs/plugin.toml`)
```toml
id = "tul-devtools-rs"
name = "Tul Framework DevTools"
version = "0.1.0"
wasm_path = "plugin.wasm"

[permissions]
menus = true
panels = true
settings = true
storage = true
editor_decorate = true
surface_host = true
loopback_ipc = ["127.0.0.1:*", "[::1]:*"]
tool_runners = ["cargo", "tul-demo", "tul-lint"]

[[menu_groups]]
name = "Sandbox"
order = 50

[[menu_groups]]
name = "Test"
order = 55

[[menu_groups]]
name = "Performance"
order = 60

[[panels]]
id = "launcher"
title = "Sandbox"
default_stack = "left"
aliases = ["launcher"]

[[panels]]
id = "preview"
title = "Preview"
default_stack = "center"
aliases = ["preview"]

[[panels]]
id = "inspector"
title = "Inspector"
default_stack = "right"
aliases = ["inspector"]

[[panels]]
id = "state_inspector"
title = "App State"
default_stack = "right"
aliases = ["state_inspector"]

[[panels]]
id = "codegen"
title = "Codegen"
default_stack = "bottom"
aliases = ["codegen"]

[[panels]]
id = "trace"
title = "Trace"
default_stack = "bottom"
aliases = ["trace"]

[[panels]]
id = "perf"
title = "Performance"
default_stack = "bottom"
aliases = ["perf"]

[[panel_dock_defaults]]
panel_id = "inspector"
stack = "right"
minimized = true

[[run_config_templates]]
id = "tul-lint"
name = "Workspace Lint (tul-lint)"
kind = "command"
program = "cargo"
args = ["run", "-p", "tul-lint"]

[[status_bar_items]]
id = "sandbox-status"
label = "Sandbox"
command = "tul_devtools.toggle_launcher"
```

---

## 5-Phase Incremental Migration Plan

| Phase | Goal | Key Deliverables | Exit Criteria |
|-------|------|------------------|---------------|
| **Phase 1: ABI v3 Primitives** | Add generic host capabilities | `UiNode::ImageCanvas`, `HostSurfaceRegistry`, loopback IPC host calls, manifest `menu_groups` / `run_config_templates` / `status_bar_items` / `panel_dock_defaults` / `aliases` | Unit tests + minimal echo/canvas test plugin passing `--offline` |
| **Phase 2: State & Alias Decoupling** | Prepare `tul-studio` core | `ComponentAliasRegistry` in `tul-gpui`, graceful missing-panel skip on deserialization, split/feature-gate `libdevtuls` self-inspection vs client bridge, move `tul_demo` test fixtures out of `debug_ops.rs` | Legacy `workspace.json` loads cleanly with/without aliases |
| **Phase 3: Build `plugins/tul-devtools-rs`** | Feature-parity WASM plugin alongside legacy panels | Migrate Launcher, Preview, Inspector, State Inspector, Codegen, Trace, Perf, `Sandbox`/`Test`/`Performance` menus, `tul-lint`/`tul-demo` templates, `*.tul.ts` Editor Plugin API v2 actions | Both legacy and plugin panels runnable behind Settings toggle with full parity |
| **Phase 4: Flip Defaults & Delete Legacy Core Code** | Make `tul-studio` framework-agnostic | Switch default layout/menus/run-configs to plugin-driven, remove 8 legacy panel files + 3 ops files + `pub use libdevtuls::*;`, clean `Cargo.toml` | `tul-studio` boots cleanly with `tul-devtools-rs` disabled; ~6,700 LOC removed |
| **Phase 5: Verification & Cleanup** | Lock in parity and hygiene | Full E2E suite, `tul-ctl` smoke tests with plugin ON and OFF, `tul-lint --strict`, `cargo test --workspace --lib`, offline WASM build, docs update | Zero regressions; `specs/011-*` marked Implemented |

---

## Complexity Tracking

| Decision | Why Needed | Simpler Alternative Rejected Because |
|----------|------------|-------------------------------------|
| Opaque `HostSurfaceRegistry` (`u64` handle) | Guarantees 60–120fps preview without copying MB-sized frames through WASM memory | Serializing base64/RGBA frames over JSON/postcard kills 120fps main-thread sanctity |
| `ComponentAliasRegistry` on `WorkspaceModel` | Prevents breaking users' existing `.tul-studio/workspace.json` files on upgrade | Forcing users to reset workspace layouts harms upgrade UX |
| Optional `libdevtuls` split (agent vs client) | Preserves Constitution Article III (`tul-ctl`/`tul-mcp` self-inspection) while removing DevTools client coupling | Removing `libdevtuls` entirely would break `tul-ctl` automation of `tul-studio` |
