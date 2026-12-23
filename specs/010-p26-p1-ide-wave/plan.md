# Implementation Plan: P-26 P1 IDE Wave (Shortcuts, Chrome, History, Theming, Rust Plugin & ACP)

**Branch**: `010-p26-p1-ide-wave` | **Date**: 2026-12-23 | **Spec**: [spec.md](./spec.md)  
**Plan Tracking**: `tul-plan` **P-26** (`T-156`–`T-161`, `T-163`–`T-166`, `T-168`–`T-171`)

---

## Summary

Deliver the 14 open P1 implementation tickets in `tul-plan` **P-26** in dependency-ordered waves:
1. **Wave A — Quick Editor & Chrome Fixes**: `T-158` (`Cmd+S`), `T-161` (multiline `Cmd+/`), `T-171` (`Cmd+D`), `T-166` (`Cmd+Shift+F` → palette text mode), `T-160` (right vertical tab `+90°`), `T-163` (wizard `"Selected"` badge clip).
2. **Wave B — Plugin Lifecycle & ACP Usability**: `T-156` (Settings plugin toggle switches), `T-169` (ACP Chat `"Allow All Commands"`), `T-170` (plugin markdown link interception in `PluginPanelView`).
3. **Wave C — Navigation & Safety Panels**: `T-168` (`ReferencesPanel` tree in bottom dock), `T-159` (`LocalHistoryStore` + `LocalHistoryPanel`).
4. **Wave D — Advanced Theming & Tooling**: `T-165` (`EditorChromeTheme` + `SyntaxPalette` + `HighlightTheme` sync), `T-157` (`host_preview_theme` ABI + `plugins/theme-designer-rs/`).
5. **Wave E — Rust Language Plugin**: `T-164` (`plugins/rust-lang-rs/` + plugin-driven `LspKind::Rust` resolution).

---

## Technical Context

**Language/Version**: Rust (workspace edition `2024`) + Go (`wasip1/wasm` for `acp-chat-go`)  
**Primary Dependencies**: `gpui-kit` `1.0.0` (`test-support`, `tree-sitter-languages`), `tul-core`, `tul-gpui`, `tul-ui`, `tul-plugin-abi`, `tul-plugin-host`, `tul-plugin-sdk`, `tul-studio`, `lsp-types`, `serde`/`serde_json`, `url`  
**Storage**: `~/.config/tul-studio/settings.json` (`StudioSettings`), `<project_root>/.tul-studio/history/` (`index.json` + SHA-256 content-addressed blobs), plugin KV storage  
**Testing**: `cargo test --workspace --lib`, `cargo run -p tul-lint -- --strict`, `cargo build --offline --target wasm32-unknown-unknown --release` (Rust plugins), `go test ./...` & WASM build (`acp-chat-go`), live `tul-studio` + `tul-ctl` smoke checks  
**Target Platform**: macOS Desktop (`TulStudio` native window + `wasmi` WASM sandbox)  
**Project Type**: Multi-crate Rust workspace + out-of-workspace WASM plugins  
**Performance Goals**: 120fps main-thread rendering; zero blocking FS/subprocess/WASM locks on UI thread; local history capture offloaded to background executor  
**Constraints**: `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer` on macOS, sequential `cargo` invocations, `--offline` WASM plugin builds, no standalone `cargo test -p tul-gpui`, GPUI overlay & scroll invariants  
**Scale/Scope**: 5 host crates (`tul-gpui`, `tul-ui`, `tul-plugin-abi`, `tul-plugin-host`, `tul-plugin-sdk`), `tul-studio`, 4 plugins (`theme-pack-rs`, `theme-designer-rs` [NEW], `rust-lang-rs` [NEW], `acp-chat-go`)

---

## Constitution Check

*GATE: Checked against `.specify/memory/constitution.md` before implementation.*

| Article | Gate Requirement | Design Compliance & Status |
|---------|------------------|----------------------------|
| **Article I — 120fps Main-Thread Sanctity** | No blocking FS, subprocess, LSP/DAP RPC, or blocking WASM locks on UI thread | **PASS** — `LocalHistoryStore` capture/diff/prune runs on `cx.background_executor()`; `PluginManager` enable/disable unloads/reloads without stalling frames; `ReferencesPanel` receives async LSP results; `rust-lang-rs` probes via async `host::tools::spawn`. |
| **Article II — Capability-Sandboxed Extensibility** | Explicit `plugin.toml` permissions, `is_secret_path`, gesture-gated edits, secret isolation | **PASS** — `host_preview_theme` requires `permissions.themes = true`; `LocalHistoryStore` enforces `is_secret_path`; `rust-lang-rs` declares scoped `tool_runners = ["rustc", "cargo", "rust-analyzer", "rustup", "lldb-dap"]`; `theme-designer-rs` file export blocks traversal & secrets. |
| **Article III — Inspectable & Testable by Construction** | `.id(...).test_support()`, `.label(...)`, `min_w(22px)`, `tul-lint --strict` | **PASS** — Plugin toggle switches (`settings-plugin-toggle-{id}`), `ReferencesPanel` tree rows/buttons, `LocalHistoryPanel` snapshot rows/buttons, and `Theme Designer` controls chain `.id(...).test_support()` with accessible `.label(...)` and `.tooltip(...)`. |
| **Article IV — Spec-First & Unified Tracking** | Spec Kit docs linked to `tul-plan` `P-*` / `T-*` | **PASS** — Linked to `tul-plan` **P-26** with 1:1 mapping in `tasks.md` to all 14 P1 ticket IDs (`T-156`–`T-171`, excluding spec ticket `T-162` in `specs/011-*`). |
| **Article V — GPUI UI & Resource Invariants** | `.occlude()`, scroll/click isolation, `.flex_none()`, deferred `cx.set_menus()`, paired `did_open`/`did_close` | **PASS** — `ReferencesPanel`, `LocalHistoryPanel`, and `Settings` plugin cards use `flex_1 min_h_0 overflow_hidden` + `.flex_none()` children; plugin enable/disable defers `cx.set_menus()` via `cx.spawn`; Theme Designer live preview does not mutate menus inside `Entity::update`. |
| **Article VI — Verification Before Completion** | `DEVELOPER_DIR` prefix, sequential `cargo`, `--offline` WASM, tests before `task done` | **PASS** — Each ticket lists exact unit tests, WASM builds, `tul-lint --strict`, and live `tul-ctl` smoke checks before closing in `tul-plan`. |

---

## Project Structure & File Scope

```text
specs/010-p26-p1-ide-wave/
├── spec.md              # Requirements, user stories & acceptance criteria
├── plan.md              # This technical plan & contracts
└── tasks.md             # Dependency-ordered task list mapped to P-26 T-*

crates/
├── tul-gpui/src/
│   ├── theme.rs                         # T-165: EditorChromeTheme, SyntaxPalette & 6 built-in palettes
│   └── views/stack.rs                   # T-160: TabPosition::Right rotate(90) + cache key
├── tul-ui/src/
│   └── theme_sync.rs                    # T-165: sync_kit_theme_from_tul_theme (Theme + HighlightTheme)
├── tul-plugin-abi/src/
│   └── lib.rs                           # T-165: ThemeContribution v2 fields; T-157: preview theme ABI msg
├── tul-plugin-host/src/
│   └── lib.rs                           # T-156: discovered_plugins, load_directory_with_disabled, disable/enable
│                                        # T-157: host_preview_theme import gated by permissions.themes
├── tul-plugin-sdk/src/
│   └── lib.rs                           # T-157: host::theme::preview(&json) / clear_preview()
└── tul-studio/src/
    ├── main.rs                          # T-156: disabled_plugins load; T-168/T-159: register panels; T-165: theme sync
    └── studio/
        ├── commands.rs                  # T-171: edit.duplicate (secondary-d); T-158: key context check
        ├── menus.rs                     # T-171: Edit->Duplicate; T-166: FindInWorkspace->palette text; T-159: Local History
        ├── markdown.rs                  # T-170: resolve_plugin_markdown_link
        ├── settings.rs                  # T-156: disabled_plugins; T-165: editor_font_family, editor_line_height, highlight_active_line
        ├── local_history.rs             # [NEW] T-159: LocalHistoryStore (SHA-256 blobs + index.json + pruning)
        ├── lsp/manager.rs               # T-164: resolve LspKind::Rust via plugin LSP spec + unavailable message
        ├── state/
        │   ├── mod.rs                   # T-166: pending_palette_scope; T-168: ReferencesState; T-159: history state; T-156: toggle_plugin
        │   └── project_ops.rs           # T-156: fallback theme on disable; T-158: active_file_path sync
        └── panels/
            ├── mod.rs                   # T-168/T-159: export ReferencesPanel & LocalHistoryPanel
            ├── command_palette.rs       # T-166: consume pending_palette_scope (SearchScope::Text)
            ├── settings.rs              # T-163: badge clip fix; T-156: plugin toggle switches; T-165: editor theming settings
            ├── plugin_panel.rs          # T-170: on_link_click; T-165: theme_from_contribution v2; T-156: disabled placeholder
            ├── project_files.rs         # T-159: "Local History…" context menu action
            ├── references.rs            # [NEW] T-168: collapsible file->occurrence tree in bottom dock
            ├── local_history.rs         # [NEW] T-159: snapshot list + diff preview + restore/copy
            └── file_editor/
                ├── mod.rs               # T-158: is_target_editor + on_action::<SaveActiveFile> + Focus sync; T-165: typography/active line
                ├── code_view.rs         # T-161: multiline toggle_line_comment; T-171: duplicate; T-159: history capture; T-168: open ReferencesPanel
                ├── lsp_overlays.rs      # T-168: remove EditorLspOverlay::References
                └── diff_view.rs         # T-165: honor Theme diff/syntax tokens

plugins/
├── theme-pack-rs/plugin.toml            # T-165: populate editor chrome & syntax palette for 6 themes
├── theme-designer-rs/                   # [NEW] T-157: Rust WASM theme designer (JSON export + Rust codegen)
│   ├── Cargo.toml
│   ├── plugin.toml
│   └── src/lib.rs
├── rust-lang-rs/                        # [NEW] T-164: Headless Rust WASM language plugin (mirrors go-lang-rs)
│   ├── Cargo.toml
│   ├── plugin.toml
│   └── src/lib.rs
└── acp-chat-go/
    ├── plugin.toml                      # T-169: allow_all_commands setting
    ├── main.go                          # T-169: toggle event handling & KV persistence
    ├── acp.go                           # T-169: auto-approve logic + audit message
    ├── ui.go                            # T-169: header toggle & permission-banner button
    └── acp_test.go                      # T-169: unit tests for auto-approval & fallback
```

---

## Key Contracts & Data Schemas

### 1. `StudioSettings` Additions (`T-156`, `T-165`)
```rust
#[serde(default)]
pub struct StudioSettings {
    // ... existing fields ...
    pub disabled_plugins: BTreeSet<String>,        // T-156
    pub editor_font_family: Option<String>,        // T-165 (falls back to theme.mono_font_family)
    pub editor_line_height: f32,                   // T-165 (default 1.45, clamped 1.1..=2.2)
    pub highlight_active_line: bool,               // T-165 (default true)
}
```

### 2. `ThemeContribution` v2 (`T-165`, backward-compatible)
```rust
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditorChromeTheme {
    pub gutter_bg: Option<String>,
    pub gutter_fg: Option<String>,
    pub gutter_active_fg: Option<String>,
    pub active_line_bg: Option<String>,
    pub selection_bg: Option<String>,
    pub cursor: Option<String>,
    pub matching_bracket_bg: Option<String>,
    pub indent_guide: Option<String>,
    pub inlay_hint_fg: Option<String>,
    pub blame_fg: Option<String>,
    pub diff_added_bg: Option<String>,
    pub diff_removed_bg: Option<String>,
    pub diff_modified_bg: Option<String>,
    pub diag_error: Option<String>,
    pub diag_warning: Option<String>,
    pub diag_info: Option<String>,
    pub diag_hint: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyntaxPalette {
    pub comment: Option<String>,
    pub comment_doc: Option<String>,
    pub keyword: Option<String>,
    pub string: Option<String>,
    pub string_escape: Option<String>,
    pub number: Option<String>,
    pub boolean: Option<String>,
    pub constant: Option<String>,
    pub function: Option<String>,
    pub method: Option<String>,
    pub type_name: Option<String>,
    pub type_builtin: Option<String>,
    pub variable: Option<String>,
    pub parameter: Option<String>,
    pub property: Option<String>,
    pub field: Option<String>,
    pub operator: Option<String>,
    pub punctuation: Option<String>,
    pub attribute: Option<String>,
    pub macro_name: Option<String>,
    pub tag: Option<String>,
    pub namespace: Option<String>,
    pub lifetime: Option<String>,
}
```
Added onto `ThemeContribution` as `#[serde(default)] pub editor: Option<EditorChromeTheme>` and `#[serde(default)] pub syntax: Option<SyntaxPalette>`. All hex values validated via `validate_hex_color`.

### 3. `host_preview_theme` ABI (`T-157`)
- WASM import in `tul_host`: `host_preview_theme(ptr: i32, len: i32) -> i32`
- Permission check: requires `manifest.permissions.themes == true`; else returns `host_error::PERMISSION_DENIED`.
- Payload: UTF-8 JSON of `ThemeContribution`; empty slice (`len == 0`) clears the temporary preview and restores the persisted theme.
- Host effect: pushes `PendingThemePreview(Option<ThemeContribution>)` processed by `StudioState` without overwriting `StudioSettings::plugin_theme_id`.

### 4. `LocalHistoryStore` On-Disk Layout (`T-159`)
```text
<project_root>/.tul-studio/history/
├── index.json                 # Map<relative_path, Vec<LocalHistoryEntry>>
└── blobs/
    └── <sha256_prefix>/<sha256>.blob
```
- Atomic write via `.tmp` + `fs::rename`.
- Limits: `MAX_FILE_BYTES = 2 * 1024 * 1024`, `MAX_ENTRIES_PER_FILE = 100`, `MAX_TOTAL_BYTES = 50 * 1024 * 1024`.
- Exclusion guard: `is_secret_path(&path)` (reused from `tul-plugin-host` / shared helper) + NUL-byte binary check.

### 5. `resolve_plugin_markdown_link` (`T-170`)
```rust
pub enum PluginLinkTarget {
    LocalFile { path: PathBuf, line: Option<u32>, col: Option<u32> },
    ExternalUrl(String),
    Blocked(String),
}
```
- Handles `file://` URIs (percent-decoded, `#L10` / `#L10-L20` / `:10` / `:10:4`, including paths outside `workspace_root`), relative paths inside `workspace_root`, `http://` / `https://`, and blocks `javascript:`, `data:`, `vbscript:`.

### 6. `ReferencesPanel` Dock Placement (`T-168`)
- Component key: `"references"`, title: `"References"`.
- Opened via `StudioState::open_panel_in_bottom_stack("references", "References", cx)` targeting the `TabPosition::Bottom` stack alongside `Terminal`.

---

## Verification Plan

1. **Static Lint**:
   `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo run -p tul-lint -- --strict`
2. **Workspace Unit Tests**:
   `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test --workspace --lib`
3. **Out-of-Workspace Rust WASM Plugin Builds (`--offline`)**:
   - `plugins/theme-pack-rs`: `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo build --offline --target wasm32-unknown-unknown --release`
   - `plugins/theme-designer-rs`: `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo build --offline --target wasm32-unknown-unknown --release`
   - `plugins/rust-lang-rs`: `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo build --offline --target wasm32-unknown-unknown --release`
4. **Go Plugin Tests & WASM Build (`acp-chat-go`)**:
   - `go test ./...`
   - `GOOS=wasip1 GOARCH=wasm go build -buildmode=c-shared -o plugin.wasm .`
5. **Live GUI Smoke Checks (`tul-studio` + `tul-ctl`)**:
   - Verify right vertical tab SVG direction (`T-160`), wizard `"Selected"` badge (`T-163`), Settings plugin switches (`T-156`), `Cmd+S` (`T-158`), multiline `Cmd+/` (`T-161`), `Cmd+D` (`T-171`), `Cmd+Shift+F` (`T-166`), `ReferencesPanel` in bottom stack (`T-168`), `LocalHistoryPanel` diff/restore (`T-159`), Theme Designer live preview/export (`T-157`), `rust-lang-rs` toggle (`T-164`), and ACP Chat `allow_all_commands` + markdown links (`T-169`, `T-170`).

---

## Complexity Tracking

| Decision | Why Needed | Simpler Alternative Rejected Because |
|----------|------------|-------------------------------------|
| SHA-256 content-addressed blobs for `LocalHistoryStore` | Deduplicates unchanged/reverted snapshots and keeps disk usage bounded below `50 MiB` | Raw per-save copies waste disk and complicate identical-content dedup |
| `host_preview_theme` ABI import instead of mutating `settings.json` | Live preview must be instant, reversible, and non-destructive to persisted user settings | Writing to `settings.json` on every keystroke causes churn and loses original theme on cancel |
| Keeping `plugins/rust-lang-rs` & `plugins/theme-designer-rs` out-of-workspace | Matches `go-lang-rs` / `theme-pack-rs` convention and keeps `--offline` WASM compilation isolated | Adding WASM crates to root workspace complicates default host builds and test targets |
