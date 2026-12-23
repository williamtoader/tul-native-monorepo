# Feature Specification: Decouple Tul Framework-Specific Tooling into a Separate IDE Plugin

**Feature Branch**: `011-decouple-tul-framework-plugin`  
**Created**: 2026-12-23  
**Status**: Draft  
**Plan Tracking**: `tul-plan` **P-26 / T-162**  
**Companion Spec**: [`specs/010-p26-p1-ide-wave/`](../010-p26-p1-ide-wave/spec.md)  
**Input**: `T-162`: *"write a spec detailing a plan to decouple tul framework specific tooling into a separate ide plugin"*

---

## Problem Statement & Multi-Perspective Framing

`crates/tul-studio` currently bundles **~6,698 LOC** of Tul-framework-specific DevTools, Sandbox launching, UI element inspection, E2E TypeScript test running, trace/perf profiling, default `tul-lint`/`tul-demo` run configs, `Sandbox`/`Test`/`Performance` top-level menus, and a direct `libdevtuls` re-export directly inside the IDE core. As `TulStudio` evolves into a general-purpose multi-language IDE (Go, Rust, TypeScript, Git, ACP Chat, Markdown), keeping Tul-specific tooling hardcoded inside the core creates unnecessary binary coupling, menu clutter for non-Tul projects, and architectural friction against the plugin-first model.

Extracting Tul-framework tooling into a first-party, toggleable plugin (`plugins/tul-devtools-rs`) makes `TulStudio` a clean, framework-agnostic IDE while preserving **100% of Tul DevTools capabilities** when the plugin is enabled.

### Coupling Audit (Current State in `crates/tul-studio`)

| File / Surface | LOC | Responsibility | Coupling Type |
|----------------|----:|----------------|---------------|
| `crates/tul-studio/src/studio/panels/launcher.rs` | 773 | Sandbox launcher, binary/app profiles, launch args | Tul-specific UI panel |
| `crates/tul-studio/src/studio/panels/preview.rs` | 952 | Live 60fps target-app preview canvas, viewport/zoom/screenshot | Tul-specific UI + frame stream |
| `crates/tul-studio/src/studio/panels/inspector.rs` | 1,166 | Live element tree, props, highlight overlay, locator copy | Tul-specific UI + `libdevtuls` IPC |
| `crates/tul-studio/src/studio/panels/state_inspector.rs` | 250 | Target app registered state slice viewer | Tul-specific UI + `libdevtuls` IPC |
| `crates/tul-studio/src/studio/panels/codegen.rs` | 236 | Rust/TS E2E test locator & step code generator | Tul-specific UI panel |
| `crates/tul-studio/src/studio/panels/script_editor.rs` | 1,131 | Specialized E2E `*.tul.ts` script editor & runner actions | Tul-specific UI (overlaps generic `FileEditorPanel`) |
| `crates/tul-studio/src/studio/panels/trace.rs` | 525 | Agent/event trace viewer | Tul-specific UI panel |
| `crates/tul-studio/src/studio/panels/perf.rs` | 494 | Frame/layout performance benchmark & profiler panel | Tul-specific UI panel |
| `crates/tul-studio/src/studio/state/devtools_ops.rs` | 448 | Live target connection, REPL, element selection sync | Host state + `libdevtuls` |
| `crates/tul-studio/src/studio/state/perf_ops.rs` | 263 | Performance benchmark execution & export ops | Host state + `libdevtuls` |
| `crates/tul-studio/src/studio/state/runner_ops.rs` | 460 | E2E test suite discovery, `tul_demo_*` built-in scripts | Host state + `tul-demo` refs |
| `crates/tul-studio/src/lib.rs` | — | Re-exports `pub use libdevtuls::*;` | Public crate coupling |
| `crates/tul-studio/src/bin/demo_app.rs` | — | `tul-studio-demo-app` binary target | Demo/fixture coupling |
| `crates/tul-studio/src/studio/menus.rs` | — | Hardcoded `Sandbox`, `Test`, `Performance` top-level menus | Menu chrome coupling |
| `crates/tul-studio/src/studio/layout.rs` | — | Default dock tabs `launcher`, `inspector`, `state_inspector` | Layout coupling |
| `crates/tul-studio/src/studio/run_configs.rs` | — | Hardcoded `tul-lint`, `cargo-check`, `cargo-test-core` defaults | Run config coupling |
| `crates/tul-studio/src/studio/project_state.rs` | — | Default `active_run_config_id: Some("tul-lint")` | Project default coupling |
| `crates/tul-studio/src/studio/state/debug_ops.rs` | — | `tul_demo` fixture paths inside unit tests | Test fixture coupling |
| **Total dedicated DevTools/E2E/Perf files** | **6,698** | **8 panels + 3 state ops modules** | **Extractable to plugin** |

*(Note: `tul-studio`'s own internal `libdevtuls` agent attachment in `main.rs` via `tul_studio::agent::attach_if_env(cx)` — used by `tul-ctl` and `tul-mcp` to inspect `tul-studio` itself — remains a separate host self-inspection concern governed by Constitution Article III.)*

### Multi-Perspective Summary

- **Business Analyst**: Turns `TulStudio` into a clean general-purpose IDE usable for Go, Rust, TS, and polyglot projects without Tul framework noise, while offering `Tul DevTools` as a flagship first-party plugin that demonstrates the platform's extensibility.
- **UX Designer**: Non-Tul users see a focused IDE (`Project`, `Search`, `Editor`, `Terminal`, `References`, `Local History`, `Git Studio`, `ACP Chat`); Tul framework developers keep the exact same Launcher, 60fps Preview, Inspector, App State, E2E runner, Trace, and Perf workflows via a single toggle in Settings → Plugins.
- **Senior Engineer**: Forces clean Plugin Host ABI v3 abstractions (zero-copy `ImageCanvas` texture handle, scoped loopback IPC, manifest-declared menu groups/run-config templates/status-bar items/dock defaults, and component alias migration), eliminating the 6,698-LOC coupling inside `tul-studio` without sacrificing 120fps performance or sandbox security.

---

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Framework-Agnostic `tul-studio` Core (Priority: P0)

As a developer using `TulStudio` for a non-Tul project (e.g., Go, Rust CLI, or web app), I want to disable or uninstall `tul-devtools-rs` and run a clean IDE with zero Tul-specific menus, panels, `libdevtuls` DevTools assumptions, or `tul-demo` run configs.

**Why this priority**: P0 — Core architectural goal of decoupling.

**Independent Test**: Disable `tul-devtools-rs` in Settings → Plugins (per `T-156`), restart `tul-studio`, and verify: (a) `Sandbox`, `Test`, and `Performance` menus are absent; (b) default layout opens cleanly with `Project`, `Search`, `Welcome`/Editor, `Terminal` (zero missing-panel errors); (c) LSP, DAP, Git Studio, Local History, References, Search, and ACP Chat all work normally; (d) `crates/tul-studio/Cargo.toml` compiles without pulling `libdevtuls` DevTools panels (or only retains minimal self-inspection `attach_if_env` if separated into a small trait/feature).

**Acceptance Scenarios**:

1. **Given** `tul-devtools-rs` is disabled or absent, **When** `TulStudio` launches, **Then** no `Sandbox`, `Test`, or `Performance` top-level menus appear, no `launcher`/`inspector`/`preview` tabs fail to load, and no `tul-lint`/`tul-demo` default run configs are injected.
2. **Given** a user opens `*.rs`, `*.go`, `*.ts`, or `*.md` files with `tul-devtools-rs` disabled, **When** editing, saving, debugging via generic DAP, viewing Git diffs, or searching, **Then** all core IDE features operate identically.
3. **Given** `tul-ctl` / `tul-mcp` self-inspection is run against `tul-studio`, **When** `tul-devtools-rs` is disabled, **Then** `tul-studio` remains inspectable under Constitution Article III (self-inspection agent hook is decoupled from target-app DevTools).

---

### User Story 2 - Plugin Host ABI v3 Capabilities for Rich DevTools Plugins (Priority: P0)

As a plugin author (including `tul-devtools-rs`), I need Plugin Host ABI v3 primitives for zero-copy live image/texture rendering (`UiNode::ImageCanvas`), scoped loopback IPC to a launched target app, and manifest declarations for top-level menu groups, run config templates, status bar items, and default dock placements so complex interactive tooling can run safely inside the plugin sandbox at 60–120fps.

**Why this priority**: P0 — Hard prerequisite for extracting `preview.rs`, `inspector.rs`, `state_inspector.rs`, `menus.rs`, `layout.rs`, and `run_configs.rs` without regressing performance or security.

**Independent Test**: Build a minimal test plugin exercising `UiNode::ImageCanvas` (backed by a host-owned texture handle + forwarded pointer/key events), a scoped loopback IPC host call (rejected when `permissions.loopback_ipc` is empty/unmatched), and manifest `[[menu_groups]]`, `[[run_config_templates]]`, `[[status_bar_items]]`, and `[[panel_dock_defaults]]`.

**Acceptance Scenarios**:

1. **Given** a plugin with `permissions.surface_host = true`, **When** it emits `UiNode::ImageCanvas { id, surface_handle, fit, interactive }`, **Then** the host renders the GPU texture directly on the UI thread without serializing raw RGBA frames through WASM linear memory, and forwards normalized pointer/wheel/key events back to the plugin as `UiEvent`.
2. **Given** a plugin declares `permissions.loopback_ipc = ["127.0.0.1:*"]`, **When** it calls `host_ipc_connect`/`host_ipc_rpc` against a non-loopback host (e.g., `example.com` or `10.0.0.5`), **Then** the host rejects the call with `PERMISSION_DENIED`.
3. **Given** a plugin declares `[[menu_groups]]`, `[[run_config_templates]]`, `[[status_bar_items]]`, and `[[panel_dock_defaults]]` in `plugin.toml`, **When** the plugin is enabled, **Then** `TulStudio` mounts those contributions declaratively and cleanly removes them when the plugin is disabled.
4. **Given** a plugin wants to annotate `*.tul.ts` scripts opened in the generic `FileEditorPanel`, **When** it uses existing Editor Plugin API v2 layers (`Gutter`, `LineHighlight`, `InlineText`, `VirtualBlock`) and toolbar/menu actions, **Then** `*.tul.ts` files do not need a duplicate `script_editor.rs` panel.

---

### User Story 3 - Extracted `plugins/tul-devtools-rs` Plugin Parity (Priority: P1)

As a Tul framework developer, I want enabling `plugins/tul-devtools-rs` to provide the complete DevTools suite—Launcher, Live Preview, UI Inspector, App State Inspector, Codegen, E2E Test Suite runner, Trace Viewer, and Performance Profiler—with zero loss of workflow compared to today's built-in panels.

**Why this priority**: P1 — Preserves existing developer productivity while completing the extraction.

**Independent Test**: Enable `tul-devtools-rs`, launch `tul-demo` via Sandbox Launcher, inspect an element in UI Inspector, capture a live frame in Preview, inspect a slice in App State, generate a locator in Codegen, run an E2E `*.tul.ts` script, view the Trace timeline, and run a Perf benchmark.

**Acceptance Scenarios**:

1. **Given** `tul-devtools-rs` is enabled, **When** inspecting the native menu bar, **Then** `Sandbox`, `Test`, and `Performance` menus appear from `[[menu_groups]]` and dispatch every action cleanly.
2. **Given** a target Tul app is launched from Launcher, **When** Preview streams frames, **Then** rendering sustains smooth interactive updates via host-owned `ImageCanvas` texture handle and forwards clicks/scrolls/keys to the target app.
3. **Given** a user opens a `*.tul.ts` file, **When** it opens in generic `FileEditorPanel`, **Then** `tul-devtools-rs` supplies run/debug/step actions and live status annotations via Editor Plugin API v2.
4. **Given** `tul-devtools-rs` provides `[[run_config_templates]]`, **When** creating a run configuration in Settings → Debugger, **Then** `tul-lint` and `tul-demo` templates appear in the wizard without being hardcoded in `tul-studio/src/studio/run_configs.rs`.

---

### User Story 4 - Zero-Regression Workspace Layout & Settings Migration (Priority: P2)

As an existing `TulStudio` user upgrading after the extraction, I want my saved `.tul-studio/workspace.json` referencing legacy component IDs (`"launcher"`, `"preview"`, `"inspector"`, `"state_inspector"`, `"codegen"`, `"script_editor"`, `"trace"`, `"perf"`) to seamlessly remap to `plugin:tul-devtools-rs:*` when the plugin is enabled—or silently prune/skip with a non-blocking toast when disabled.

**Why this priority**: P2 — Protects existing workspaces from broken tabs or blank layouts during migration.

**Independent Test**: Load a legacy `workspace.json` containing all 8 old component IDs: (a) with `tul-devtools-rs` enabled → all panels open under their plugin IDs; (b) with `tul-devtools-rs` disabled → workspace opens cleanly with a single informational toast offering to enable `tul-devtools-rs`.

**Acceptance Scenarios**:

1. **Given** a plugin manifest declares `aliases = ["launcher"]` on a `[[panels]]` entry, **When** `WorkspaceModel` deserializes a layout containing `"launcher"`, **Then** it transparently resolves to `"plugin:tul-devtools-rs:launcher"`.
2. **Given** a legacy component ID has no loaded alias (plugin disabled), **When** deserializing `workspace.json`, **Then** the tab is skipped cleanly without panicking, and `StudioState` emits one concise informational notice.
3. **Given** `StudioState` previously defaulted `active_run_config_id` to `Some("tul-lint")`, **When** loading a project with no `"tul-lint"` run config present, **Then** `active_run_config_id` safely degrades to `None` or the first available config.

---

## Edge Cases

- **Self-inspection vs target-app inspection**: `tul-studio` still needs `attach_if_env` so `tul-ctl` and `tul-mcp` can test the IDE itself (Constitution Article III). Decouple `libdevtuls` into a host self-inspection feature (`self-inspect`) or minimal `tul-inspect-agent` crate so DevTools client logic (`repl.rs`, `sandbox`, `preview`) is completely out of `tul-studio`.
- **Frame-stream backpressure**: Target app sending frames faster than display refresh must drop stale frames inside the host surface buffer (latest-frame-wins), never queuing unbounded memory or blocking the WASM plugin mailbox.
- **Disabling `tul-devtools-rs` while target app is running**: Host must gracefully close owned surface handles and loopback IPC sockets, and prompt or terminate spawned target child processes tracked by the plugin's `tool_runners`.
- **CLI flags (`--target`, `--suite`, `--launch`)**: `tul-studio` CLI should forward plugin-scoped flags (or delegate via plugin command dispatch when `tul-devtools-rs` is enabled) and emit a clear message if invoked while `tul-devtools-rs` is disabled.
- **Existing E2E tests referencing `tul_demo_workspace_script`**: Move fixture scripts into `plugins/tul-devtools-rs/fixtures/` or `crates/tul-demo/`; remove `tul_demo` source paths from `tul-studio` unit tests.

---

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: `tul-studio` core MUST boot and provide full general-purpose IDE capabilities (file editing, project tree, search/replace, command palette, terminal, LSP, DAP, local history, references, plugins, themes) with zero dependency on `tul-devtools-rs`.
- **FR-002**: Plugin Host ABI v3 MUST define `UiNode::ImageCanvas` backed by a host-managed texture/surface handle (`surface_handle: u64`) with pointer/wheel/key event forwarding and zero per-frame RGBA copying through WASM memory.
- **FR-003**: Plugin Host ABI v3 MUST define scoped loopback-only IPC host imports (`permissions.loopback_ipc`) strictly rejecting non-loopback addresses.
- **FR-004**: `PluginManifest` MUST support `[[menu_groups]]`, `[[run_config_templates]]`, `[[status_bar_items]]`, `[[panel_dock_defaults]]`, and `aliases` on `[[panels]]`.
- **FR-005**: `plugins/tul-devtools-rs/` MUST implement all 7 distinct DevTools surfaces (Launcher, Preview, Inspector, App State Inspector, Codegen, Trace Viewer, Perf Profiler) plus `*.tul.ts` actions via generic `FileEditorPanel` + Editor Plugin API v2.
- **FR-006**: `Sandbox`, `Test`, and `Performance` menus and `tul-lint`/`tul-demo` run-config templates MUST move out of `tul-studio` core into `plugins/tul-devtools-rs/plugin.toml`.
- **FR-007**: `WorkspaceModel` deserialization MUST resolve legacy component `aliases` when present and gracefully skip unresolved plugin tabs with an informational notice.
- **FR-008**: `crates/tul-studio/src/lib.rs` MUST remove the blanket `pub use libdevtuls::*;` re-export once `tul-devtools-rs` reaches parity.

### Non-Functional Requirements

- **NFR-001 (60–120fps Preview)**: `ImageCanvas` updates MUST maintain latest-frame-wins double-buffering on the host side without stalling GPUI's UI thread or copying pixels across the WASM boundary.
- **NFR-002 (Sandbox Security)**: Loopback IPC enforces `127.0.0.1`/`::1`/`localhost` allowlist; `tool_runners` stays explicitly scoped; no ambient filesystem or network access is granted to `tul-devtools-rs`.
- **NFR-003 (Zero Regressions)**: Existing `tul-ctl`, `tul-mcp`, and `tul-studio` E2E workflows continue to pass after migration.
- **NFR-004 (Incremental Deliverability)**: Migration proceeds across 5 reversible phases with feature-flagged side-by-side validation before deleting legacy panels.

### Key Entities

- **`SurfaceHandle` / `HostSurfaceRegistry`** (`tul-plugin-host` + `tul-studio`): Host-owned map of live target-app frame textures keyed by `u64`, with latest-frame-wins upload and explicit release on plugin disable.
- **`MenuGroupContribution`, `RunConfigTemplate`, `StatusBarItemContribution`, `PanelDockDefault`** (`tul-plugin-abi`): Declarative manifest extensions enabling plugins to populate top-level menus, wizard templates, status bar pills, and default dock placements.
- **`ComponentAliasRegistry`** (`tul-gpui` / `tul-studio`): Maps legacy component names (`"launcher"`, `"inspector"`, etc.) to `plugin:<id>:<panel>` during workspace deserialization.

---

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `crates/tul-studio` shrinks by **~6,700 LOC** (removing 8 panel files + 3 state ops files + hardcoded Tul menus/layouts/run configs).
- **SC-002**: With `tul-devtools-rs` disabled, zero Tul-framework menus, panels, or run configs appear, and `cargo test --workspace --lib` passes.
- **SC-003**: With `tul-devtools-rs` enabled, all DevTools workflows (launch, live preview, inspect, state inspect, codegen, E2E run, trace, perf) pass parity checklist against the pre-extraction baseline.
- **SC-004**: Preview `ImageCanvas` achieves smooth 60fps updates with zero RGBA pixel serialization through WASM linear memory.
- **SC-005**: Legacy `workspace.json` files migrate seamlessly via `aliases` with zero crashes or blank docks.

---

## Assumptions

- `tul-studio` retains its own minimal `tul-ctl` / `tul-mcp` self-inspection endpoint (`attach_if_env`) per Constitution Article III; alternatively `libdevtuls` may be split into `libdevtuls-agent` (self-inspection server) and `libdevtuls-client` (DevTools host client used by the plugin bridge).
- `plugins/tul-devtools-rs` is built as a sandboxed Rust WASM plugin (`--offline --target wasm32-unknown-unknown --release`), consistent with `git-studio-rs`, `tul-plan-rs`, `go-lang-rs`, `rust-lang-rs`, and `theme-designer-rs`.
- Executing this decoupling is a separate multi-phase follow-up epic; `T-162` itself only covers authoring this specification, plan, and task breakdown.
