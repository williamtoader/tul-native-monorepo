# Tasks: Decouple Tul Framework-Specific Tooling into a Separate IDE Plugin

**Input**: Design documents from `/specs/011-decouple-tul-framework-plugin/`  
**Prerequisites**: [spec.md](./spec.md), [plan.md](./plan.md)  
**Origin Ticket**: `tul-plan` **P-26 / T-162** (this task list is ready to sync into a dedicated `tul-plan` epic when execution is scheduled)

---

## Phase 1: Plugin Host ABI v3 Primitives

- [ ] **D-01** Add `permissions.surface_host`, `permissions.loopback_ipc`, `MenuGroupContribution`, `RunConfigTemplate`, `StatusBarItemContribution`, `PanelDockDefault`, and `PanelContribution.aliases` in `crates/tul-plugin-abi/src/lib.rs`.
- [ ] **D-02** Add `UiNode::ImageCanvas { id, surface_handle, fit, interactive, tooltip }` + pointer/wheel/key `UiEvent` variants in `crates/tul-plugin-abi/src/lib.rs`.
- [ ] **D-03** Implement `HostSurfaceRegistry` (latest-frame-wins double-buffered `RenderImage`, explicit `cx.drop_image()`, automatic cleanup on plugin unload) in `crates/tul-plugin-host/src/`.
- [ ] **D-04** Implement scoped loopback-only IPC host imports (`host_ipc_connect`, `host_ipc_rpc`, `host_ipc_close`) enforcing `IpAddr::is_loopback()` allowlist in `crates/tul-plugin-host/src/`.
- [ ] **D-05** Expose ABI v3 surface, IPC, and `ImageCanvas` builder helpers in `crates/tul-plugin-sdk/src/lib.rs`.
- [ ] **D-06** Render `UiNode::ImageCanvas` and forward normalized input events inside `crates/tul-studio/src/studio/panels/plugin_panel.rs`.
- [ ] **D-07** Add unit tests covering loopback rejection, surface cleanup, and manifest v3 validation/deserialization.

## Phase 2: State, Alias Migration & `libdevtuls` Boundary

- [ ] **D-08** Add `ComponentAliasRegistry` and graceful missing-panel skip (with non-blocking notice) to `crates/tul-gpui/src/model.rs` and `workspace.rs`.
- [ ] **D-09** Mount plugin `[[menu_groups]]` dynamically in `crates/tul-studio/src/studio/menus.rs` (deferred `cx.set_menus()` via `cx.spawn`).
- [ ] **D-10** Mount plugin `[[run_config_templates]]` into `crates/tul-studio/src/studio/run_configs.rs` and Run Configuration Wizard (`settings.rs`); safely degrade `active_run_config_id` when template is absent.
- [ ] **D-11** Mount plugin `[[status_bar_items]]` and `[[panel_dock_defaults]]` in `crates/tul-studio/src/studio/root.rs` and `layout.rs`.
- [ ] **D-12** Separate `libdevtuls` self-inspection hook (`attach_if_env` for `tul-ctl`/`tul-mcp`) from target-app DevTools client logic; relocate `tul_demo` test fixture paths out of `crates/tul-studio/src/studio/state/debug_ops.rs`.

## Phase 3: Build `plugins/tul-devtools-rs/` (Side-by-Side Parity)

- [ ] **D-13** Scaffold `plugins/tul-devtools-rs/{Cargo.toml, plugin.toml, src/lib.rs}` declaring `Sandbox`/`Test`/`Performance` menu groups, 7 aliased panels, dock defaults, and `tul-lint`/`tul-demo` run config templates.
- [ ] **D-14** Port Sandbox Launcher (`launcher.rs` → plugin) using `host::tools::spawn` and KV-persisted profiles.
- [ ] **D-15** Port Live Preview (`preview.rs` → plugin) using `UiNode::ImageCanvas` + `host_surface_set_frame_from_ipc` + pointer/key forwarding.
- [ ] **D-16** Port UI Inspector (`inspector.rs` → plugin) and App State Inspector (`state_inspector.rs` → plugin) over scoped loopback IPC.
- [ ] **D-17** Port Codegen (`codegen.rs` → plugin), Trace Viewer (`trace.rs` → plugin), and Performance Profiler (`perf.rs` + `perf_ops.rs` → plugin).
- [ ] **D-18** Replace specialized `script_editor.rs` with `*.tul.ts` actions/decorations layered onto generic `FileEditorPanel` via Editor Plugin API v2.
- [ ] **D-19** Support forwarding plugin-scoped CLI args (`--target`, `--suite`, `--launch`) when `tul-devtools-rs` is enabled, with a clear message when disabled.

## Phase 4: Flip Defaults & Remove Legacy Core Coupling

- [ ] **D-20** Switch `studio_default_layout()` (`crates/tul-studio/src/studio/layout.rs`) to framework-agnostic defaults (`Project`, `Search`, `Welcome`/Editor, `Terminal`), letting `tul-devtools-rs` contribute its dock defaults declaratively.
- [ ] **D-21** Remove legacy panels (`launcher.rs`, `preview.rs`, `inspector.rs`, `state_inspector.rs`, `codegen.rs`, `script_editor.rs`, `trace.rs`, `perf.rs`) and ops modules (`devtools_ops.rs`, `perf_ops.rs`, `runner_ops.rs`) from `crates/tul-studio/`.
- [ ] **D-22** Remove hardcoded `Sandbox`/`Test`/`Performance` menus, `tul-lint` default run configs, `pub use libdevtuls::*;` (`crates/tul-studio/src/lib.rs`), and move `src/bin/demo_app.rs` out of core IDE crate if unused by generic IDE tests.

## Phase 5: Verification & Sign-Off

- [ ] **D-23** Verify clean boot & full core IDE workflows with `tul-devtools-rs` **disabled** (zero Tul menus/panels/errors, `tul-ctl` self-inspection intact).
- [ ] **D-24** Run full parity E2E checklist with `tul-devtools-rs` **enabled** (launch, 60fps preview, inspect, state inspect, codegen, `*.tul.ts` run, trace, perf, legacy `workspace.json` migration).
- [ ] **D-25** Pass `tul-lint --strict`, `cargo test --workspace --lib`, and `--offline --target wasm32-unknown-unknown --release` for `plugins/tul-devtools-rs/`; mark `specs/011-decouple-tul-framework-plugin/` Implemented.
