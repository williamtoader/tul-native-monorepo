# Tasks: P-26 P1 IDE Wave

**Input**: Design documents from `/specs/010-p26-p1-ide-wave/`  
**Prerequisites**: [spec.md](./spec.md), [plan.md](./plan.md)  
**Plan Tracking**: `tul-plan` **P-26** (14 implementation tickets; `T-162` is tracked in [`specs/011-decouple-tul-framework-plugin/tasks.md`](../011-decouple-tul-framework-plugin/tasks.md))

---

## Wave A: Core Editor Shortcuts & Chrome Fixes

- [ ] **T-158** [US1] Fix `Cmd+S` (`SaveActiveFile`) when `FileEditorPanel` is focused
  - Files: `crates/tul-studio/src/studio/panels/file_editor/mod.rs`, `crates/tul-studio/src/studio/commands.rs`, `crates/tul-studio/src/studio/state/project_ops.rs`
  - Use `self.is_target_editor(window, cx, &active_file)` on `save_seq` & `revert_seq`, attach `.on_action::<SaveActiveFile>` on root container, sync `active_file_path` on `InputEvent::Focus` & tab activation, and verify `BaseKeybindings` `"Input"` context cannot swallow `secondary-s`.
  - Verify: Unit test + live `Cmd+S` check across focused/unfocused tabs.

- [ ] **T-161** [US1] Fix multiline `Cmd+/` (`ToggleLineComment`)
  - Files: `crates/tul-studio/src/studio/panels/file_editor/code_view.rs`, `crates/tul-studio/src/studio/commands.rs`
  - Compute `start_line..=end_line` from selection (excluding trailing line at col 0), toggle comment state across all non-blank lines using minimum common indent, preserve selection + focus, and ensure `ToggleLineComment` works inside `EDITOR_CTX`.
  - Verify: Pure helper unit tests covering single-line, multiline, trailing-col-0, blank lines, mixed state, `//`, `#`, `--`.

- [ ] **T-171** [US1] Add `Cmd+D` duplicate line or selection
  - Files: `crates/tul-studio/src/studio/commands.rs`, `crates/tul-studio/src/studio/menus.rs`, `crates/tul-studio/src/studio/state/mod.rs`, `crates/tul-studio/src/studio/panels/file_editor/mod.rs`, `crates/tul-studio/src/studio/panels/file_editor/code_view.rs`
  - Register `edit.duplicate` (`secondary-d`), `DuplicateLineOrSelection`, `EditorCommand::Duplicate`, and `Edit → Duplicate`. Caret-only duplicates line below (handling no-trailing-newline); non-empty selection duplicates selection inline and selects duplicate.
  - Verify: Unit tests for line & selection duplication + keybinding conflict check.

- [ ] **T-166** [US1] Wire `Cmd+Shift+F` to open Command Palette in text search mode
  - Files: `crates/tul-studio/src/studio/state/mod.rs`, `crates/tul-studio/src/studio/menus.rs`, `crates/tul-studio/src/studio/panels/command_palette.rs`
  - Add `pending_palette_scope: Option<SearchScope>` + `open_command_palette_with_scope(SearchScope::Text, cx)`; wire `FindInWorkspace` to it while keeping `ReplaceInWorkspace` on `search_replace`.
  - Verify: Unit test for scope transition + live `Cmd+Shift+F` check.

- [ ] **T-160** [P] [US2] Fix right-side vertical tab text orientation (`rotate(90)`)
  - Files: `crates/tul-gpui/src/views/stack.rs`
  - Thread `tab_pos: TabPosition` into `get_or_build_vertical_tab_svg`, `build_vertical_tab_svg`, `format_vertical_tab_svg`, and `VERTICAL_LABEL_CACHE` key. `Left => rotate(-90)`, `Right => rotate(90)`.
  - Verify: Unit tests asserting `-90` for Left, `90` for Right, valid SVG parse.

- [ ] **T-163** [P] [US2] Fix Run Configuration Wizard `"Selected"` badge clipping
  - Files: `crates/tul-studio/src/studio/panels/settings.rs`
  - On Step 0 runner-type cards (`~L2218-L2256`): add `.overflow_hidden()` on card, `.w_full().min_w_0().gap(px(6.0))` on header row, `.flex_1().min_w_0().truncate()` on label, `.flex_none()` on `"Selected"` `Tag`.
  - Verify: `tul-lint --strict` + live visual inspection via `tul-ctl`.

---

## Wave B: Plugin Lifecycle & ACP Chat Usability

- [ ] **T-156** [US2] Add plugin enable/disable toggle switches in Settings
  - Files: `crates/tul-studio/src/studio/settings.rs`, `crates/tul-plugin-host/src/lib.rs`, `crates/tul-studio/src/studio/state/mod.rs`, `crates/tul-studio/src/studio/state/project_ops.rs`, `crates/tul-studio/src/studio/panels/settings.rs`, `crates/tul-studio/src/studio/panels/plugin_panel.rs`, `crates/tul-studio/src/main.rs`
  - Add `disabled_plugins: BTreeSet<String>`; extend `PluginManager` with `discovered_plugins`, `load_directory_with_disabled`, `disable_plugin`, `enable_plugin`; add `Switch` (`settings-plugin-toggle-{id}`) in Settings → Plugins; defer menu refresh; safely fall back if active plugin theme belongs to disabled plugin; show clean disabled placeholder on open plugin tabs.
  - Verify: Unit tests for `StudioSettings` round-trip and `PluginManager` enable/disable/skip-disabled lifecycle.

- [ ] **T-169** [P] [US5] Add `"Allow All Commands"` option in `plugins/acp-chat-go/`
  - Files: `plugins/acp-chat-go/plugin.toml`, `plugins/acp-chat-go/main.go`, `plugins/acp-chat-go/acp.go`, `plugins/acp-chat-go/ui.go`, `plugins/acp-chat-go/acp_test.go`
  - Persist `allow_all_commands` (default `false`); add warning-styled header toggle and permission-banner button; auto-approve (`allow_always` → `allow_once` → any `allow*`) with audit notice; fall back to manual prompt when no allow option exists.
  - Verify: `go test ./...` + rebuild `plugin.wasm`.

- [ ] **T-170** [P] [US5] Intercept markdown file links in `PluginPanelView` (open in `TulStudio`)
  - Files: `crates/tul-studio/src/studio/markdown.rs`, `crates/tul-studio/src/studio/panels/plugin_panel.rs`
  - Add `resolve_plugin_markdown_link(href, workspace_root)` supporting `file://` (percent-decoded, `#L` / `:line[:col]`, workspace and external absolute paths), relative paths, `http`/`https`, and blocking dangerous schemes. Wire `.on_link_click(...)` onto `TextView::markdown`.
  - Verify: Unit tests for every link shape and blocked scheme.

---

## Wave C: References Tree Panel & Local File Undo History

- [ ] **T-168** [US3] Move Find References to collapsible tree `ReferencesPanel` in bottom dock
  - Files: `crates/tul-studio/src/studio/panels/references.rs` [NEW], `crates/tul-studio/src/studio/panels/mod.rs`, `crates/tul-studio/src/studio/panels/file_editor/lsp_overlays.rs`, `crates/tul-studio/src/studio/panels/file_editor/code_view.rs`, `crates/tul-studio/src/studio/state/mod.rs`, `crates/tul-studio/src/main.rs`
  - Register `"references"` panel; add `open_panel_in_bottom_stack`; store `ReferencesState` grouped by file; implement collapsible tree UI with counts, previews, Expand/Collapse All, Refresh, Clear; remove `EditorLspOverlay::References`.
  - Verify: Unit tests for grouping & collapse state + `tul-lint --strict` + live smoke check.

- [ ] **T-159** [US3] Implement JetBrains-style Local File History (`LocalHistoryStore` + `LocalHistoryPanel`)
  - Files: `crates/tul-studio/src/studio/local_history.rs` [NEW], `crates/tul-studio/src/studio/panels/local_history.rs` [NEW], `crates/tul-studio/src/studio/mod.rs`, `crates/tul-studio/src/studio/panels/mod.rs`, `crates/tul-studio/src/studio/panels/file_editor/code_view.rs`, `crates/tul-studio/src/studio/panels/project_files.rs`, `crates/tul-studio/src/studio/menus.rs`, `crates/tul-studio/src/studio/commands.rs`, `crates/tul-studio/src/main.rs`
  - Content-addressed SHA-256 blobs + atomic `index.json` under `.tul-studio/history/`; skip secrets/binary/`>2 MiB`; dedup; retention pruning (`100`/file, `50 MiB` total); background capture on save/revert/refactor/restore; split-view panel with unified highlighted diff + `Restore This Version` + `Copy Snapshot`.
  - Verify: Unit tests for dedup, secret/binary/size exclusion, pruning, restore round-trip; `tul-lint --strict`.

---

## Wave D: Advanced Editor Theming & Theme Designer Plugin

- [ ] **T-165** [US4] Extend editor chrome & Tree-sitter syntax theming
  - Files: `crates/tul-gpui/src/theme.rs`, `crates/tul-ui/src/theme_sync.rs`, `crates/tul-plugin-abi/src/lib.rs`, `crates/tul-studio/src/studio/settings.rs`, `crates/tul-studio/src/studio/panels/plugin_panel.rs`, `crates/tul-studio/src/studio/panels/file_editor/mod.rs`, `crates/tul-studio/src/studio/panels/file_editor/diff_view.rs`, `crates/tul-studio/src/studio/panels/settings.rs`, `crates/tul-studio/src/studio/state/mod.rs`, `plugins/theme-pack-rs/plugin.toml`
  - Add `EditorChromeTheme` and `SyntaxPalette` to `Theme` and `ThemeContribution` (`#[serde(default)]`); add `editor_font_family`, `editor_line_height`, `highlight_active_line` to `StudioSettings`; implement `sync_kit_theme_from_tul_theme` updating `HighlightTheme` (`SyntaxColors`); populate all 6 built-in & 6 `theme-pack-rs` themes.
  - Verify: Backward-compat TOML/JSON deserialization tests + hex validation tests + rebuild `theme-pack-rs` WASM `--offline`.

- [ ] **T-157** [US4] Build `plugins/theme-designer-rs/` (depends on `T-165`)
  - Files: `crates/tul-plugin-abi/src/lib.rs`, `crates/tul-plugin-host/src/lib.rs`, `crates/tul-plugin-sdk/src/lib.rs`, `crates/tul-studio/src/studio/state/mod.rs`, `plugins/theme-designer-rs/{Cargo.toml, plugin.toml, src/lib.rs}` [NEW]
  - Add capability-gated `host_preview_theme` (`permissions.themes = true`); build Theme Designer UI with preset loader, metadata inputs, categorized token editors with swatch + WCAG contrast ratio, live sample code preview, **Export JSON**, and **Codegen Rust Struct** (`tul_gpui::Theme` + `ThemeContribution`).
  - Verify: Host ABI permission-denial test, JSON/codegen unit tests, `cargo build --offline --target wasm32-unknown-unknown --release`.

---

## Wave E: Rust Language Plugin

- [ ] **T-164** [US5] Package Rust support into `plugins/rust-lang-rs/` (verify toggle with `T-156`)
  - Files: `plugins/rust-lang-rs/{Cargo.toml, plugin.toml, src/lib.rs}` [NEW], `crates/tul-studio/src/studio/lsp/manager.rs`
  - Headless WASM plugin mirroring `go-lang-rs`: `[[languages]]`, `[[lsp_servers]]` (`rust-analyzer`), `[[dap_adapters]]` (`lldb-dap`/`codelldb`), `[[settings]]`, `[[menus]]` under `Tools`; probe toolchain & run Cargo/`rustup` commands via `host::tools::spawn`. Update `LspManager` so `LspKind::Rust` resolves via registered plugin spec and reports `"Rust LSP plugin (rust-lang-rs) not loaded"` when disabled.
  - Verify: `cargo build --offline --target wasm32-unknown-unknown --release`, `LspManager` test, toggle off/on in Settings → Plugins.

---

## Final Verification Gate

- [ ] **V-01** `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo run -p tul-lint -- --strict` passes (`0 error(s), 0 warning(s)`).
- [ ] **V-02** `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test --workspace --lib` passes.
- [ ] **V-03** All affected WASM plugins rebuilt cleanly (`--offline` for Rust plugins; `go test ./...` + WASM build for `acp-chat-go`).
- [ ] **V-04** Live `tul-studio` + `tul-ctl` smoke checks completed for UI/plugin changes; all 14 `tul-plan` tasks closed with verification evidence.

---

## Dependencies

- `T-156` → required before end-to-end verification of `T-164` disabling `rust-lang-rs`.
- `T-165` → required before `T-157` (Theme Designer targets `ThemeContribution` v2 & `EditorChromeTheme`/`SyntaxPalette`).
- All `[P]` tasks touch disjoint files and can execute independently.
