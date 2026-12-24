# TulStudio — Native Rust & GPUI IDE

**TulStudio** (`tul-studio`) is a GPU-accelerated, full-featured Integrated Development Environment (IDE) written in Rust on top of [GPUI](https://www.gpui.dev/) (`gpui-kit 1.0.0`), `tul-core`, `tul-gpui`, `tul-ui`, `tul-dap`, `tul-plugin-host`, and `libdevtuls`.

It pairs a fast native editing, LSP, terminal, search, and debugging workbench with a capability-gated WASM plugin host and an integrated out-of-process GPUI DevTools / declarative E2E automation engine.

---

## Architecture Overview

### 1. High-Level IDE & Workspace Crate Architecture

```mermaid
flowchart TB
    subgraph UI["TulStudio Workbench (StudioRootView + tul-gpui)"]
        Shell["Docking Workspace Shell (tul-core arena + tul-gpui stacks & popouts)"]
        Palette["Command Palette & Search Everywhere (Cmd+Shift+P)"]
        Menus["Native macOS / App Menu Bar & Context Menus"]
        StatusBar["Global Topbar, Run Config Selector & Bottom LSP Status Bar"]
    end

    subgraph State["Reactive Domain Stores (StudioState)"]
        Chrome["chrome_domain"]
        EditorDom["editor_domain"]
        ProjectDom["project_domain"]
        DebugDom["debug_domain"]
        DevDom["devtools_domain"]
    end

    subgraph CoreIDE["Core IDE Subsystems"]
        Editor["FileEditorPanel (Tree-sitter, Markdown + Mermaid, Diff + Git Blame)"]
        LSP["LspManager (rust-analyzer, TS/JS, gopls, Plugin LSPs)"]
        Search["Workspace Indexer (SearchIndex, Fuzzy & Exact Ranking, Replace)"]
        Term["TerminalManager (PTY Sessions & ANSI Grid)"]
        RunCfg["RunConfigStore (.tulstudio/run-configs.json + Wizard)"]
    end

    subgraph Debug["Debugging (tul-dap)"]
        NativeDAP["Native DAP Client (lldb-dap / dlv dap)"]
        PluginDbg["Plugin Debugger (Tier 1 WASM Trace + Tier 2 Proxy)"]
    end

    subgraph Plugins["WASM Plugin Host (tul-plugin-host / tul-plugin-abi)"]
        Host["PluginManager (wasmi + Virtual UI Tree + KV Store)"]
        Bundled["Bundled Plugins (git-studio-rs, rust-lang-rs, go-lang-rs, theme-pack-rs, theme-designer-rs, tul-plan-rs, feedback-steer-rs, acp-chat-go)"]
    end

    subgraph DevTools["Built-In GPUI DevTools & E2E (libdevtuls + denoshim)"]
        Sandbox["SandboxSession (NDJSON Loopback IPC + Auth Token)"]
        V8["V8 TypeScript E2E Engine (denoshim)"]
        Tools["tul-ctl CLI & tul-mcp Server"]
    end

    UI --> State
    State --> CoreIDE
    State --> Debug
    State --> Plugins
    State --> DevTools
    Editor --> LSP
    Palette --> Search
    Palette --> RunCfg
    Host --> Bundled
```

### 2. Editor, LSP & Workspace Search Data Flow

```mermaid
flowchart LR
    Files["Workspace Files & .gitignore"] --> Indexer["Background SearchIndex (Files & Symbols)"]
    Files --> Editor["FileEditorPanel"]
    Editor -->|"didOpen / didChange / didSave"| LspMgr["LspManager"]
    LspMgr -->|"JSON-RPC stdio"| Servers["rust-analyzer / TS LSP / gopls / Plugin LSP"]
    Servers -->|"Diagnostics, Hover, Completions, Defs, Refs, Rename, Code Actions"| Editor
    LspMgr -->|"Server Status"| Status["Bottom Status Bar (ide-status-lsp)"]
    Editor -->|"Git Diff & Blame"| Diff["DiffEngine (Unified & Split + Syntax Highlighting)"]
    Indexer --> Palette["Search Everywhere (Exact > Prefix > Substring > Fuzzy)"]
    Files --> SR["Search & Replace Panel (Preview Diff + Disk Apply)"]
```

### 3. WASM Plugin Host & Dual-Tier Sandbox / Debugging Lifecycle

```mermaid
sequenceDiagram
    participant User as Developer
    participant Studio as TulStudio Host (StudioState)
    participant Plugin as WASM Plugin (wasmi)
    participant Target as Target Process (lldb-dap / Sandbox)

    User->>Studio: Open Plugin Panel or Trigger Command
    Studio->>Plugin: render_panel / handle_event (JSON ABI)
    Plugin-->>Studio: UiNode Virtual Tree + Toasts + Theme/Menu Updates
    Studio->>Studio: Render Native GPUI Widgets via PluginPanelView

    Note over User,Target: Optional Sandbox or Native Debug Session
    User->>Studio: Launch Run Configuration (Debug or Sandbox)
    Studio->>Target: Spawn Child Process (TUL_STUDIO_ADDR or DAP stdio)
    Target-->>Studio: NDJSON Hello + Snapshots or DAP Stopped/Frames/Vars
    Studio->>Plugin: Optional hot-reload via tul-ctl reload-plugin
```

---

## Core IDE Features

- **Tiling & Docking Shell (`tul-core` + `tul-gpui`)**: Split rows/columns, draggable tabs, `top`/`bottom`/`left`/`right` tab strips, stack minimize/maximize, multi-window popouts, and persisted per-project workspace layouts.
- **Code Editor & Tree-sitter (`FileEditorPanel`)**: Multi-file tabs, syntax highlighting, line numbers, folding, indent guides, auto-close brackets, inline find/replace, breakpoint gutter toggles, and dirty-state tracking.
- **Language Server Protocol (`LspManager`)**: Built-in support for `rust-analyzer`, `typescript-language-server`, `gopls`, and plugin-contributed LSPs. Provides diagnostics, hover popovers, completions (merged with buffer-word fallback), Go to Definition, Find References (`Shift+F12`), Rename Symbol (`F2`), Code Actions (`Cmd+.`), document outline, and live status + retry/install controls in the bottom status bar.
- **Markdown & Mermaid Preview**: Source / Split / Preview modes with YAML frontmatter parsing, anchor/file link navigation, and native SVG/raster rendering for flowcharts, sequence diagrams, state diagrams, class diagrams, ER diagrams, and XY charts (plus optional `mmdc` CLI fallback and lightbox zoom).
- **Diff Viewer & Git Blame (`DiffEngine`)**: Unified and side-by-side Split diff views, wrapping diff header controls, foldable unchanged regions, hunk navigation (`↑ Prev` / `↓ Next`), syntax-highlighted diff lines, inline LSP hover, and asynchronous `git blame` annotations.
- **Search Everywhere (`Cmd+Shift+P`)**: Unified palette searching across **Files** (with `:line` jumps), **Symbols**, **Text**, **Run Configurations**, and **Commands**, prioritizing exact and prefix text matches across categories with live code preview.
- **Workspace Search & Replace**: Regex/case/whole-word search across `.gitignore`-filtered files, per-file diff preview, disk replacement (`Replace` / `Replace All`), and direct per-occurrence `Go to →` navigation.
- **Integrated PTY Terminal (`TerminalManager`)**: Multi-session real PTY terminal emulator with ANSI/256-color grid, alt-screen TUI support, mouse/scrollback handling, Powerlevel10k/Nerd Font presets, and copy/paste/select-all context menus.
- **Run & Compound Configurations (`RunConfigStore`)**: Manage `.tulstudio/run-configs.json` (`Shell`, `Debug`, `DebugPlugin`, and `Compound` configurations with `before_launch` chaining) from the topbar selector or the 3-step **New Run Configuration Wizard** in Settings.
- **Settings & Keybindings**: Categorized Settings UI (`All`, `Appearance`, `Editor`, `LSP`, `Debug & Run`, `Plugins`, `Keybindings`) with 6 built-in themes, persistent plugin themes, custom shortcut recording/conflict detection, and font configuration.
- **Integrated Native Titlebar & Multi-Project Windows**: Transparent macOS `FullSizeContentView` titlebar merging native window chrome with `ide-topbar` / `ide-project-tabs` (dynamic `78px`/`12px` fullscreen inset, app-owned drag/double-click zoom, and non-macOS `WindowControlArea` controls). Opening another project prompts **This Window**, **New Window**, or **New Tab**, and `MergeAllProjectWindows` combines open project windows into top-bar tabs with clean session isolation.

---

## Docked IDE Panels

| Panel ID | Default Title | Purpose |
| --- | --- | --- |
| `project_files` | **Project** | Workspace file tree with git status badges, create/rename/delete/reveal, and context menus. |
| `file_editor` | **Editor / Diff** | Code editor, Markdown + Mermaid preview, LSP overlays, and Unified/Split diff viewer. |
| `search_replace` | **Search** | Workspace-wide search and replace with diff previews and occurrence navigation. |
| `references` | **References** | Collapsible file → occurrence tree for LSP Find References (`Shift+F12`). |
| `local_history` | **Local History** | Timestamped local snapshot history with diff preview and one-click restore. |
| `terminal` | **Terminal** | Integrated multi-tab PTY terminal with Powerlevel10k & Nerd Font support. |
| `debugger` | **Debugger** | Native `lldb-dap` / `dlv dap` + WASM Plugin Tier 1/Tier 2 debugging (threads, frames, scopes, watches, breakpoints, expression eval). |
| `settings` | **Settings** | Themes (built-in & plugin), fonts, editor/LSP preferences, Run Config Wizard, plugins, and keybindings. |
| `welcome` | **Welcome** | Quick-start workspace overview, recent projects/files, and shortcut guide. |
| `launcher` | **Sandbox** | Out-of-process GPUI target launcher, debugger toggle, viewport presets, and Agent Mode (`Idle` / `Pick` / `Record`). |
| `preview` | **Live Preview** | Metal-rendered PNG frames from a connected GPUI sandbox window with coordinate inspection. |
| `inspector` | **Inspector** | Filterable live widget/layout tree snapshot, element highlight, and locator generator. |
| `state_inspector` | **App State** | Live application state & debug diagnostics view. |
| `script_editor` | **Test Script** | TypeScript (V8) and declarative JSON E2E test editor + suite runner. |
| `codegen` | **Rust Codegen** | Live generated Rust `#[test]` declarative E2E code export. |
| `trace` | **Test Trace** | Streaming E2E step results, timings, assertions, and failure screenshots. |
| `perf` | **Performance** | Snapshot/render latency percentiles (`p50`/`p95`/`p99`), CPU/RSS telemetry, and UI complexity insights. |
| `console` | **Console** | Sandbox process stdout/stderr/Studio log stream. |
| `plugin:<id>:<panel>` | **Plugin Panels** | Dynamically mounted WASM plugin UI panels rendered natively from `UiNode` trees. |

---

## Debugging (`tul-dap`)

TulStudio integrates [`tul-dap`](../tul-dap) for both native and plugin debugging:

- **Native Debugging**: Launches compiled binaries under `lldb-dap` (Rust/C/C++) or `dlv dap` (Go) with breakpoints, `Stop on Entry`, stepping (`Continue`, `Step Over`, `Step Into`, `Step Out`), call stacks, local/watched variables, and expression evaluation.
- **WASM Plugin Debugging**:
  - **Tier 1 (WASM Trace)**: Inspects plugin host calls, KV state, and event replay inside the live IDE.
  - **Tier 2 (Native Debug Proxy / Sandbox IDE Host)**: Compiles the plugin natively and attaches `lldb-dap` against a dedicated Sandbox IDE Host window (`PluginDebugProxyServer`).

---

## WASM Plugin Ecosystem

Plugins live under `plugins/` (see [../../plugins/README.md](../../plugins/README.md)) and are hosted by [`tul-plugin-host`](../tul-plugin-host) using [`tul-plugin-abi`](../tul-plugin-abi) and [`tul-plugin-sdk`](../tul-plugin-sdk/README.md):

| Plugin | Language | Capabilities |
| --- | --- | --- |
| `git-studio-rs` | Rust WASM | Git status, staged/unstaged diffs, commit log, branches, stashes, and conflict workflows. |
| `rust-lang-rs` | Rust WASM (headless) | `rust-analyzer` LSP, `lldb-dap` integration, and Cargo toolchain commands. |
| `go-lang-rs` | Rust WASM (headless) | `gopls` LSP, Delve DAP integration, and Go file associations. |
| `theme-pack-rs` | Rust WASM (headless) | 10 curated WCAG-AA checked developer color themes (`Tokyo Night Storm`, `Catppuccin Mocha`, `Gruvbox Dark Hard`, `Nord Aurora`, `Rosé Pine Moon`, `Synthwave '84`, `Spectrum Pro`, `Solarized Dark`, `Solarized Light`, `Obsidian Violet`). |
| `theme-designer-rs` | Rust WASM | Interactive theme editor with live preview, color pickers, and JSON/TOML/Rust export. |
| `tul-plan-rs` | Rust WASM | Integrated `tul-plan` notebook viewer & task/problem tracker panel with `TextArea` inputs. |
| `feedback-steer-rs` | Rust WASM | One-shortcut (`Cmd+Shift+.`) steering feedback capture with workspace/layout snapshots and agent handoff. |
| `acp-chat-go` | Go 1.25 (`wasip1/wasm`) | Agent Client Protocol (ACP) AI chat panel with model/effort controls, `TextArea` composer, and context attachment. |

Hot-reload any modified WASM plugin without restarting TulStudio:

```bash
tul-ctl reload-plugin --name <session> <plugin_id>
```

---

## Quick Start, CLI & Tests

### Build & Launch (macOS)

Prefix Cargo commands with `DEVELOPER_DIR` on macOS:

```bash
# Build debug binaries (recommended before launching sandbox targets)
DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo build --workspace

# Build and run TulStudio IDE (release)
DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo build --release -p tul-studio
./target/release/tul-studio
```

### CLI Options

```text
tul-studio [--target <binary>] [--suite <e2e_dir>] [--launch] [--debug]
```

| Flag | Description |
| --- | --- |
| `--target <path>` | Pre-select a target executable or `.app` bundle in the Sandbox Launcher. |
| `--suite <dir>` | Pre-load a TypeScript/JSON E2E test suite folder. |
| `--launch` | Immediately launch the selected target sandbox on startup. |
| `--debug` | Attach `lldb-dap` debugger when launching the target. |

### Running Tests

```bash
# Fast unit tests for TulStudio (89 lib tests)
DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test -p tul-studio --lib

# Full TulStudio test suite (including IPC, JS engine, and E2E sandbox suites)
DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test -p tul-studio
```

---

## Built-In GPUI DevTools & Declarative E2E Automation

TulStudio retains full support for testing and automating GPUI apps out-of-process via `libdevtuls`, `tul-ctl`, `tul-mcp`, and the embedded V8 TypeScript engine (`denoshim`):

1. **Instrument a GPUI app** by enabling `gpui-kit/test-support`, calling `tul_studio::agent::attach_if_env(cx)` after `gpui_kit::init(cx)`, and annotating custom elements with `.id(...).test_support()` (and `.test_text(...)`).
2. **Write Rust E2E tests** using `SandboxSession`, `LaunchConfig`, `Page`, `Locator`, and auto-waiting strict `expect(...)` assertions:

```rust
use std::time::Duration;
use tul_studio::{expect, LaunchConfig, SandboxSession};

#[test]
fn profile_form_flow() -> Result<(), String> {
    let bin = env!("CARGO_BIN_EXE_tul-studio-demo-app");
    let session = SandboxSession::launch(
        LaunchConfig::binary(bin)
            .with_viewport(1100.0, 760.0)
            .with_startup_timeout(Duration::from_secs(20))
            .with_default_timeout(Duration::from_secs(5)),
    )?;

    let page = session.page();
    page.get_by_id("name-input").fill("Ada Lovelace")?;
    page.get_by_id("terms-checkbox").click()?;
    page.get_by_id("submit-btn").click()?;
    expect(page.get_by_id("status-banner")).to_contain_text("Saved Ada Lovelace")?;

    session.shutdown();
    Ok(())
}
```

3. **Write TypeScript E2E tests** executed on the sandboxed V8 thread (`page`, `Locator`, `expect`, `test(name, fn)`), or control live instrumented sessions via **`tul-ctl`** / **`tul-mcp`**.

### NDJSON Wire Protocol Environment Variables

When launching an instrumented target subprocess, `SandboxSession::launch` injects:

| Variable | Purpose |
| --- | --- |
| `TUL_STUDIO_ADDR` | Ephemeral loopback address (`127.0.0.1:<port>`) the agent connects to. |
| `TUL_STUDIO_SESSION` | Per-session UUIDv4 token verified in `WireMessage::Hello` (`protocol_version == 1`). |
| `TUL_STUDIO_VIEWPORT` | Optional initial window size (`<width>x<height>`). |
