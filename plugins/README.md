# TulStudio WASM Plugins

First-party extensions for **TulStudio**, executed inside fuel-metered `wasmi` sandboxes hosted by [`tul-plugin-host`](../crates/tul-plugin-host) with explicit capabilities declared in `plugin.toml`.

## Security & Architecture Guarantees

- **Explicit Permissions**: Every plugin declares required capabilities (`tool_runners`, `editor_decorate`, `storage`, `lsp`, `dap`, `workspace_read`, `menus`, `panels`, `themes`, `devtools_read`, `clipboard`) in `plugin.toml`.
- **Per-Plugin Isolation**: `PluginManager` shares a `wasmi::Engine` across plugins while guarding each guest instance with its own `Arc<Mutex<WasmPluginInstance>>`.
- **Secret Protection**: Host-side file reads, context capture, and snapshots enforce `is_secret_path`, and `WorkspaceEdit` proposals remain gesture-gated.
- **Headless Language Plugins**: Language packs (`rust-lang-rs`, `go-lang-rs`) contribute LSP/DAP/commands without cluttering the UI with dedicated side panels.

## Bundled Plugins

| Plugin | Language | Mode | Key Permissions | Summary |
| --- | --- | --- | --- | --- |
| [`git-studio-rs`](git-studio-rs) | Rust WASM | Panel | `panels`, `menus`, `storage`, `editor_decorate`, `tool_runners` | Git staging, diffs, blame gutter, commit log, branches, stashes, and conflict resolution. |
| [`rust-lang-rs`](rust-lang-rs) | Rust WASM | Headless | `settings`, `menus`, `lsp`, `dap`, `tool_runners` | `rust-analyzer`, `lldb-dap`, and Cargo toolchain commands. |
| [`go-lang-rs`](go-lang-rs) | Rust WASM | Headless | `settings`, `menus`, `lsp`, `dap`, `tool_runners` | `gopls`, Delve DAP, and Go file associations. |
| [`theme-pack-rs`](theme-pack-rs) | Rust WASM | Headless | `themes` | 10 curated developer themes (`Tokyo Night Storm`, `Catppuccin Mocha`, `Gruvbox Dark Hard`, `Nord Aurora`, `Rosé Pine Moon`, `Synthwave '84`, `Spectrum Pro`, `Solarized Dark`, `Solarized Light`, `Obsidian Violet`). |
| [`theme-designer-rs`](theme-designer-rs) | Rust WASM | Panel | `themes`, `panels`, `storage` | Interactive theme editor with live preview, color pickers, contrast checks, and JSON/TOML/Rust export. |
| [`tul-plan-rs`](tul-plan-rs) | Rust WASM | Panel | `panels`, `menus`, `storage`, `tool_runners` | Live `.tul-plan/notebook.json` panel with target plan selector and auto-growing `TextArea` quick-add inputs. |
| [`feedback-steer-rs`](feedback-steer-rs) | Rust WASM | Panel | `panels`, `menus`, `storage`, `devtools_read`, `clipboard`, `tool_runners` | One-shortcut (`Cmd+Shift+.`) steering feedback capture with workspace/layout snapshot context and agent handoff. |
| [`acp-chat-go`](acp-chat-go) | Go 1.25 (`wasip1/wasm`) | Panel | `themes`, `settings`, `menus`, `panels`, `storage`, `clipboard`, `workspace_read`, `tool_runners` | Agent Client Protocol (ACP) AI chat panel with threads, streaming plans/tools, and permission approvals. |

## Building Plugins

Each plugin is an out-of-workspace project so its target artifacts stay isolated from the root workspace.

### Rust WASM Plugins

```bash
export DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer
cargo build --offline --manifest-path plugins/<name>/Cargo.toml --target wasm32-unknown-unknown --release
cp plugins/<name>/target/wasm32-unknown-unknown/release/<crate_name>.wasm plugins/<name>/plugin.wasm
```

*(Replace `<crate_name>` with the underscored package name, e.g., `tul_plan_rs`, `theme_pack_rs`, `git_studio_rs`.)*

### Go 1.25 WASM Plugin (`acp-chat-go`)

```bash
cd plugins/acp-chat-go
go test ./...
GOOS=wasip1 GOARCH=wasm go build -buildmode=c-shared -o plugin.wasm .
```

## Hot-Reloading Without Restarting

When only a `plugin.wasm` binary changes, reload it in place via [`tul-ctl`](../crates/tul-ctl/README.md) or [`tul-mcp`](../crates/tul-mcp/README.md):

```bash
./target/debug/tul-ctl reload-plugin --name <session> <plugin_id>
```

Pass `--reset-state` to clear persisted KV/settings state during reload.

## Authoring & Debugging

- **Rust SDK:** See [`crates/tul-plugin-sdk/README.md`](../crates/tul-plugin-sdk/README.md) for theme packs, headless language plugins, and interactive `UiNode` panel examples.
- **Debugging:**
  - **Tier 1 (WASM Trace/Replay):** Inspect host calls, fuel/stderr diagnostics, and KV state inside TulStudio.
  - **Tier 2 (Native DAP):** Compile with `--features native-debug` and attach `lldb-dap` (Rust) or `dlv dap` (Go) against an isolated Sandbox IDE Host window.

## License

All first-party plugins in this directory are licensed under the **MIT License** (`Copyright (c) 2026 Wiliam-Ioan Toader`) — see [../LICENSE](../LICENSE).
