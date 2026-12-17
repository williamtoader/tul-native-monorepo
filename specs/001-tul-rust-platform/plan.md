# Technical Plan: tul-rust Platform & TulStudio IDE (Brown-Field Baseline)

**Branch**: `main` | **Date**: 2026-12-16 | **Spec**: [spec.md](file:///Users/madnerd/tul-rust/specs/001-tul-rust-platform/spec.md)

---

## Technical Context

- **Language / Edition**: Rust 2024 (`Cargo.toml` workspace)
- **UI Framework**: `gpui-kit 0.12.0` (`gpui-component`, `gpui-base`, `gpui-pre`, `tree-sitter-languages`)
- **Plugin Runtime**: `wasmi` (fuel-metered WASM32), `wit/tul-plugin.wit`, `tul-plugin-abi`, `tul-plugin-host`, `tul-plugin-sdk`
- **Intelligence & Debugging**: `lsp-types 0.97`, `tree-sitter`, `lldb-dap` / `dlv dap` (`tul-dap`)
- **Automation & Planning**: `libdevtuls`, `tul-ctl`, `tul-mcp`, `tul-lint`, `tul-plan`
- **Target Platform**: macOS (`DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer`), Linux/Windows roadmap (`T-51`)

---

## Constitution Check

| Article | Gate | Status |
|---|---|---|
| **I. 120fps Main-Thread Sanctity** | `PluginManager` uses shared `wasmi::Engine` + per-plugin `Arc<Mutex<WasmPluginInstance>>`; UI uses `try_lock()` + `cx.background_executor()` | PASS |
| **II. Capability-Sandboxed Extensibility** | `PluginManifest` permission gates, `is_secret_path` denylist, `McpEnvVar` stripping, gesture-gated `WorkspaceEdit` | PASS |
| **III. Inspectable & Testable** | `libdevtuls` broker + `tul-ctl` zero-GUI CLI + `tul-lint --strict` in CI | PASS |
| **IV. Spec-First & Unified Tracking** | `.specify/` + `specs/001-tul-rust-platform/` synchronized with `tul-plan` | PASS |
| **V. GPUI UI & Resource Invariants** | `.occlude()` + scroll stop-propagation on overlays, `.flex_none()` in scroll columns, paired `did_open`/`did_close` | PASS |
| **VI. Verification Before Completion** | `tul-plugin-host` (11/11), `tul-studio --lib` (44/44), `--offline` WASM builds | PASS |

---

## Workspace Architecture

### Core & UI Crates (`crates/`)
- `tul-core`, `tul-style`, `tul-store`, `tul-gpui`, `tul-ui`, `tul-paint`, `tul-demo`
- `tul-studio`: Main IDE workbench (`studio/state/`, `studio/panels/`, `studio/lsp/`, `studio/diff_engine.rs`, `studio/search.rs`, `studio/terminal.rs`, `studio/run_configs.rs`)
- `tul-dap`: Native DAP client (`lldb-dap`, `dlv dap`)
- `libdevtuls`, `tul-ctl`, `tul-mcp`, `tul-lint`, `tul-plan`
- `tul-plugin-abi`, `tul-plugin-host`, `tul-plugin-sdk`

### Out-of-Workspace WASM Plugins (`plugins/`)
- `acp-chat-go`: ACP AI Chat panel (Go WASM)
- `go-lang-rs`: Headless Go LSP + DAP plugin (Rust WASM)
- `theme-pack-rs`: Aurora 6-theme pack (Rust WASM)
- `tul-plan-rs`: Live `tul-plan` notebook panel (Rust WASM)
- `git-studio-rs`: Git Studio panel + gutter/blame/conflict UX (Rust WASM)

### Persistence
- `.tulstudio/`: `workspace.json`, `run-configs.json`, `plugins/<id>/kv.json`
- `.tul-plan/notebook.json`: Unified plans, tasks, problems, and notes
