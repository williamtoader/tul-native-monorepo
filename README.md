# tul-native

[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/rust-edition%202024-orange.svg)](Cargo.toml)
[![GPUI Kit](https://img.shields.io/badge/gpui--kit-1.0.0-brightgreen.svg)](Cargo.toml)

A GPU-accelerated native desktop application platform in Rust and [GPUI](https://www.gpui.dev/) (`gpui-kit 1.0.0`, built on `gpui 0.3.0`) — combining a deterministic docking layout engine, a capability-sandboxed WASM plugin runtime, built-in DevTools and E2E automation, and **TulStudio**, a full native IDE.

## Highlights

- **TulStudio IDE (`tul-studio`)**: Multi-file Tree-sitter code editor, multi-LSP intelligence (`rust-analyzer`, `typescript-language-server`, `gopls`, plugin LSPs), Unified/Split diff viewer with Git Blame, Markdown + Mermaid preview, integrated PTY terminal, native DAP debugger, Local History, Find References, multi-project tabs, and transparent integrated macOS titlebars.
- **Deterministic Docking & Themes (`tul-core` + `tul-gpui`)**: Arena-based `row`/`column`/`stack`/`component` layout tree with JSON serialization, declarative split/tab-drop policies, popout windows, 6 built-in themes, and unified `1:1` physical-pixel Retina CoreText tab titles.
- **Capability-Sandboxed WASM Plugins (`wasmi`)**: Fuel-metered extensions written in Rust or Go (`wasip1/wasm`) with explicit `plugin.toml` permissions, secret-path denylisting, gesture-gated `WorkspaceEdit` proposals, and live hot-reload without restarting the IDE.
- **Inspectable by Construction (`libdevtuls`, `tul-ctl`, `tul-mcp`)**: Zero-GUI CLI and MCP server for live widget/layout inspection, WCAG contrast and nesting audits, PNG/layout diffs, deterministic V8 TypeScript E2E testing, and DAP trace replay.
- **Spec-Driven & Unified Planning (`tul-plan`)**: Zero-runtime-dependency CLI and local web UI synchronizing `.tul-plan/notebook.json` with Spec Kit specifications under [`specs/`](specs/README.md).

## Architecture

```mermaid
flowchart TB
    subgraph Apps["Desktop Applications"]
        Studio["tul-studio (Native IDE)"]
        Paint["tul-paint (Paint Studio)"]
        Demo["tul-demo (Shell Demo)"]
    end

    subgraph UI["UI, Styling & Layout"]
        TulUI["tul-ui (Design System)"]
        TulGpui["tul-gpui (Docking Views & Themes)"]
        TulCore["tul-core (Arena Layout Engine)"]
        StyleStore["tul-style / tul-store"]
    end

    subgraph Runtime["Runtime Subsystems"]
        Plugins["tul-plugin-host (wasmi) / abi / sdk"]
        DAP["tul-dap (lldb-dap / dlv dap)"]
        DevTools["libdevtuls (Agent, Audits & V8 E2E)"]
    end

    subgraph Headless["Headless CLI, MCP & Quality Gates"]
        Ctl["tul-ctl"]
        Mcp["tul-mcp"]
        Lint["tul-lint"]
        Plan["tul-plan"]
    end

    Apps --> TulUI
    Apps --> TulGpui
    TulUI --> TulGpui
    TulGpui --> TulCore
    TulUI --> StyleStore
    Studio --> Plugins
    Studio --> DAP
    Apps --> DevTools
    Ctl --> DevTools
    Mcp --> Ctl
    Ctl --> DAP
```

## Workspace Crates

All 17 workspace crates are MIT-licensed:

| Crate | Layer | Summary |
| --- | --- | --- |
| [`tul-core`](crates/tul-core/README.md) | Layout | Pure Rust arena layout tree, JSON schema, split/tab-drop policies, popout state, and fuzz tests. |
| [`tul-gpui`](crates/tul-gpui/README.md) | Shell | GPUI docking views, splitters, popout windows, overflow menus, 6 themes, and CoreText tab renderer. |
| [`tul-ui`](crates/tul-ui/README.md) | Design System | Shared accessible primitives (`context_menu`, overlays, toolbars, density/contrast tokens). |
| [`tul-style`](crates/tul-style) | Design System | Cascading style engine and theme variable support. |
| [`tul-store`](crates/tul-store) | State | Reactive store primitives backing shared UI components. |
| [`tul-studio`](crates/tul-studio/README.md) | App | Full native Rust & GPUI IDE with LSP, DAP, PTY terminal, WASM plugins, and DevTools. |
| [`tul-paint`](crates/tul-paint/README.md) | App | Multi-layer GPU-accelerated desktop paint studio built on `tul-core` and `tul-gpui`. |
| [`tul-demo`](crates/tul-demo) | App | Interactive desktop workbench demo exercising presets, tabs, themes, and docking. |
| [`tul-plugin-abi`](crates/tul-plugin-abi) | Plugins | Shared guest/host manifest, permission, `UiNode`, theme, and editor decoration ABI types. |
| [`tul-plugin-host`](crates/tul-plugin-host) | Plugins | Fuel-metered `wasmi` plugin runtime, chunked tool runner, KV storage, and hot-reload manager. |
| [`tul-plugin-sdk`](crates/tul-plugin-sdk/README.md) | Plugins | Safe Rust SDK and `export_plugin!` macro for building WASM plugins with zero `unsafe`. |
| [`libdevtuls`](crates/libdevtuls/README.md) | DevTools | Embedded GPUI agent, NDJSON IPC, layout/contrast audits, PNG capture, and V8 E2E engine. |
| [`tul-ctl`](crates/tul-ctl/README.md) | CLI | Zero-GUI automation, audit, screenshot, diff, REPL, `dap-probe`, and plugin hot-reload CLI. |
| [`tul-mcp`](crates/tul-mcp/README.md) | MCP | Stdio Model Context Protocol server exposing `tul-ctl` tools with RAII session cleanup. |
| [`tul-dap`](crates/tul-dap/README.md) | Debug | Native Debug Adapter Protocol client (`lldb-dap`, `dlv dap`) and NDJSON fault-injection replay. |
| [`tul-plan`](crates/tul-plan/README.md) | Tooling | Zero-runtime-dependency planning notebook CLI, Spec Kit sync/check, and local web UI. |
| [`tul-lint`](crates/tul-lint/README.md) | Tooling | Static architecture/GPUI invariant linter (`E001`–`E003`, `W001`–`W003`) and `xcheck` tool. |

## Bundled WASM Plugins

See [`plugins/README.md`](plugins/README.md) for building, debugging, and hot-reloading all 8 first-party plugins:

- **`git-studio-rs`** (Rust WASM) — Staging, diffs, commits, branches, stashes, blame, and conflict resolution.
- **`rust-lang-rs`** (Rust WASM, headless) — `rust-analyzer`, `lldb-dap`, and Cargo toolchain integration.
- **`go-lang-rs`** (Rust WASM, headless) — `gopls`, Delve DAP, and Go toolchain integration.
- **`theme-pack-rs`** (Rust WASM, headless) — 10 curated developer themes (`Tokyo Night Storm`, `Catppuccin Mocha`, `Gruvbox Dark Hard`, `Nord Aurora`, `Rosé Pine Moon`, `Synthwave '84`, `Spectrum Pro`, `Solarized Dark`, `Solarized Light`, `Obsidian Violet`).
- **`theme-designer-rs`** (Rust WASM) — Interactive theme editor with live preview, color pickers, and JSON/TOML/Rust export.
- **`tul-plan-rs`** (Rust WASM) — Embedded `tul-plan` notebook panel with quick-add `TextArea` inputs and target plan selection.
- **`feedback-steer-rs`** (Rust WASM) — One-shortcut (`Cmd+Shift+.`) feedback capture with context snapshots and agent handoff.
- **`acp-chat-go`** (Go 1.25 `wasip1/wasm`) — Agent Client Protocol (ACP) AI chat panel with streaming responses and tool permissions.

## Quick Start

### Prerequisites

- **Rust** stable toolchain (Edition 2024)
- **macOS**: Xcode Command Line Tools (prefix Cargo commands with `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer`)
- **Optional**: `wasm32-unknown-unknown` target (Rust plugins) and Go 1.25+ (`acp-chat-go`)

### Build & Run

```bash
# Optional on macOS to select full Xcode toolchain
export DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer

# Build the workspace
cargo build --workspace

# Launch TulStudio IDE
cargo run -p tul-studio --bin tul-studio

# Launch TulPaint or the interactive docking demo
cargo run -p tul-paint
cargo run -p tul-demo
```

### Test & Lint

```bash
# Run workspace library tests (do not run standalone `cargo test -p tul-gpui` without features)
cargo test --workspace --lib

# Run targeted fast suites
cargo test -p tul-core -p tul-dap -p tul-ctl -p tul-plan -p tul-lint -p tul-plugin-host
cargo test -p tul-studio --lib

# Enforce static architecture and GPUI invariants
cargo run -p tul-lint -- --strict
```

### Hot-Reload a WASM Plugin

```bash
cargo build --offline --manifest-path plugins/tul-plan-rs/Cargo.toml --target wasm32-unknown-unknown --release
cp plugins/tul-plan-rs/target/wasm32-unknown-unknown/release/tul_plan_rs.wasm plugins/tul-plan-rs/plugin.wasm
./target/debug/tul-ctl reload-plugin --name <session> tul-plan-rs
```

## Documentation & Governance

- [MANIFESTO.md](MANIFESTO.md) — Architectural principles for the `tul` desktop platform
- [CHANGELOG.md](CHANGELOG.md) — Release history (Keep a Changelog 1.1.0, SemVer 2.0.0)
- [.specify/memory/constitution.md](.specify/memory/constitution.md) — 8-article SDD Constitution (`v1.2.0`)
- [specs/README.md](specs/README.md) — Spec Kit index and Tier 0/1/2 workflow
- [AGENTS.md](AGENTS.md) — Contributor & agent rules (unified planning, Conventional Commits 1.0.0, UI invariants)
- [`docs/index.html`](docs/index.html) — Extended HTML architecture and developer guides

## License

First-party crates, plugins, documentation, and scripts in `tul-native` are licensed under the **MIT License** (`Copyright (c) 2026 Wiliam-Ioan Toader`) — see [LICENSE](LICENSE).

Patched upstream components (`patches/gpui_platform_macos`) remain under their original **Apache-2.0** license — see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
