# Technical Plan: IDE & Plugin UI Polish, Design System Unification & Render Architecture Overhaul

**Spec**: [spec.md](file:///Users/madnerd/tul-rust/specs/008-ide-ui-polish-and-architecture/spec.md) | **Tasks**: [tasks.md](file:///Users/madnerd/tul-rust/specs/008-ide-ui-polish-and-architecture/tasks.md) | **Audit**: [ide-ui-taste-audit.md](file:///Users/madnerd/tul-rust/docs/ide-ui-taste-audit.md) | **Plan ID**: `P-33` (`T-130`–`T-134`)

---

## Constitution Check

| Article | Gate | Status |
|---|---|---|
| **I. 120fps Main-Thread Sanctity** | Eliminates sync `std::fs` I/O from `render()` and click handlers (`0` `W003`), scopes `StudioState` observers to domain entities, and gates `codegen.rs` on `script_revision` | PASS |
| **II. Capability-Sandboxed Extensibility** | Preserves WASM capability sandbox; fixes `go-lang-rs` `on_command()` routing and adds additive `#[serde(default)]` fields to `tul-plugin-abi` | PASS |
| **III. Inspectable & Testable** | Fixes 21 unlabeled icon buttons, `16×16px` tab close hit target, `tul-ui::icon_button`, and `tul-ctl audit --contrast` legibility across Light/Retro/Orbit | PASS |
| **IV. Spec-First & Unified Tracking** | `docs/ide-ui-taste-audit.md` and `specs/008-ide-ui-polish-and-architecture/{spec.md,plan.md,tasks.md}` synced 1:1 with `tul-plan` `P-33` (`T-130`–`T-134`) | PASS |
| **V. GPUI UI & Resource Invariants** | Fixes missing `.occlude()`/`.on_scroll()` on `tul-context-menu` & `tul-ui::overlay`, anchors `ide-run-config-popover`, wires `Escape` with focus tracking, and cleans up temp diff files | PASS |
| **VI. Verification Before Completion** | Full `cargo test --workspace --lib`, `cargo run -p tul-lint -- --strict` (0 errors, 0 warnings), `--offline` WASM plugin builds, and `tul-ctl audit --contrast` | PASS |

---

## Phased Architecture

### Phase 1 — Overlays, Focus & Accessibility (`T-130`, P0)
1. **`crates/tul-gpui/src/views/workspace.rs` (`render_context_menu_overlay`)**:
   - Add `.occlude()` + `.on_scroll(|_, _, cx| cx.stop_propagation())` to `#context-menu-backdrop` and `#tul-context-menu`; add `.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())` to `#tul-context-menu`.
   - Wire `Escape` dismissal for `#tul-context-menu` and `#overflow-dropdown-menu` in `WorkspaceView` / `PopoutWorkspaceView`.
2. **`crates/tul-studio/src/studio/root.rs` & `file_editor.rs`**:
   - Anchor `#ide-run-config-popover` dynamically relative to the selector trigger bounds (or a right-aligned wrapper around the Run Config button rather than topbar-wide `right: 130px`) and dismiss on `Escape`.
   - Ensure `FileEditorPanel` root carries `.track_focus(...)` so `Escape` closes `mermaid_lightbox`, `lsp_overlay`, and `diff_hover_popover` reliably.
3. **Hit Targets & Labels (`stack.rs`, `tul-ui`, `debugger.rs`, `script_editor.rs`, `inspector.rs`, `console.rs`, `settings.rs`)**:
   - Increase tab close button (`stack.rs:878`) hit target to `>= 22×22px`.
   - Update `tul_ui::icon_button` (`crates/tul-ui/src/controls.rs`) to require/apply `.label(...)` + `.min_w(px(MIN_HIT_TARGET_PX))` and fix `tul_ui::overlay::modal_backdrop` (`crates/tul-ui/src/overlay.rs`) to include `.occlude()` + `.on_scroll` propagation guard.
   - Add `.label(...)` (and `.tooltip(...)` on the 4 missing ones) to all 21 unlabeled icon-only buttons across `debugger.rs`, `script_editor.rs`, `inspector.rs`, `console.rs`, and `settings.rs`.

### Phase 2 — Semantic Theme Tokens & Design System Consolidation (`T-131`, P1)
1. **`crates/tul-gpui/src/theme.rs` & `stack.rs`**:
   - Add semantic palette & chrome tokens to `Theme`: `success`, `warning`, `danger`, `info`, `bg_hover`, `bg_elevated`, `text_muted`, `tab_border_width`, `tab_gap`, `tab_header_accent`.
   - Replace the 7 `theme.is_retro` / `theme.is_orbit` layout branches in `stack.rs` with those tokens and remove `is_retro`/`is_orbit` from `stack.rs`.
2. **Eliminate Light/Retro-breaking hardcoded RGBs & Tokenize Typography/Radii**:
   - Replace neon/pastel `rgb()`/`rgba()` literals in `workspace.rs` toasts (`0x50fa7b`, `0xf1fa8c`), `file_editor.rs`, `script_editor.rs`, `debugger.rs`, `plugin_panel.rs`, etc. with `Theme` semantic tokens.
   - Standardize typography (`FONT_XS..FONT_L`) and radii (`RADIUS_SM..RADIUS_LG`) in `tul-ui` and adopt `tul_ui::overlay` across `command_palette.rs` / `settings.rs`; prune or consolidate unused `tul-style` duplication.
3. **Expand `ThemeContribution` (`crates/tul-plugin-abi/src/lib.rs`, `plugin_panel.rs`)**:
   - Add optional `bg_editor`, `bg_header`, `bg_tab`, `bg_tab_active`, `border_active_stack`, `accent_hover` (`#[serde(default)]`) so `theme-pack-rs` styles the entire workbench without Orbit blue leaks.

### Phase 3 — Default Layout, IDE Density & Chrome Unification (`T-132`, P1)
1. **`crates/tul-studio/src/studio/layout.rs` & `theme.rs`**:
   - Tune `ThemeId::Orbit` `tab_height` (`34.0`–`36.0`) and `radius_panel` (`8.0`–`10.0`) for crisp IDE density.
   - Make left-dock `launcher` closeable, collapse/hide empty right-dock `inspector`/`state_inspector` by default until a target app connects (still accessible via shortcuts/View menu), and add a clean Welcome / Recent & Shortcuts empty state in the center editor area when no tabs are open.
2. **Status Bar & Toolbar Cleanup (`root.rs`, `terminal.rs`, `file_editor.rs`, `script_editor.rs`, `settings.rs`, `debugger.rs`)**:
   - Merge per-panel bottom status strips into `ide-global-status-bar` (showing active editor Ln/Col, indent, LSP, wrap when an editor is active) instead of stacking 2–3 status bars.
   - Remove the double-bordered `top_bar` + `panel_toolbar` nesting in `settings.rs` and fix `settings-kb-search` to filter settings across all category tabs.
   - Consolidate `debugger.rs` redundant inner `left_rail` into the debugger toolbar/sub-tabs and add `panel_toolbar` / `tul_ui::empty_state` consistently to `inspector.rs`, `state_inspector.rs`, `launcher.rs`, and `search_replace.rs`.

### Phase 4 — Plugin ABI v2.1, Host Bridge & Plugin Polish (`T-133`, P1)
1. **`crates/tul-plugin-abi/src/lib.rs` & `crates/tul-studio/src/studio/panels/plugin_panel.rs`**:
   - Fix `UiNode::TextInput` so inline inputs render compactly, honor `value`, and support explicit `submit_clears` / `style: "composer" | "inline"` instead of forcing a chat-footer slab that wipes filters on Enter.
   - Fix `UiNode::Text` inside `Row` (do not force `.w_full()`; use `.min_w_0()` + optional `flex` / `truncate`), honor `Row.pad` and `Row.justify`, use unique index-salted fallback IDs on `CodeBlock`, pass toast severity, and allow `EmptyState` icon selection.
   - Add `Tone` (`Neutral`, `Accent`, `Success`, `Warning`, `Danger`), `UiNode::Segmented`, `UiNode::Tooltip` / `icon`, and `UiNode::Spacer` (`#[serde(default)]`).
2. **Upgrade Plugins (`plugins/*`)**:
   - `git-studio-rs`: inline confirmation for `discard`, `delete-branch`, and `drop-stash`; compact hover/grouped row actions; explicit loading vs clean empty states; edge-to-edge toolbar/status bar; shared SDK `txt`/`segmented` helpers.
   - `tul-plan-rs`: resolve `tul-plan` binary via PATH / `TUL_PLAN_BIN` / workspace probe instead of hardcoded `./target/debug/tul-plan`; switch 5 fake tab buttons to `Segmented`; add empty/dismissible error states on all tabs.
   - `acp-chat-go`: update `ui.go` `UiNode` struct to match ABI (`vertical`, `keys`, `Segmented`, `Tone`), fix overflowing composer bar wrapping, and assign unique IDs to tool-call `CodeBlock`s.
   - `go-lang-rs`: delete dead `render()`/`on_event()` UI and implement `on_command()` for `go.test`, `go.vet`, and `go.debug`.

### Phase 5 — Monolith Decomposition & Zero `W003` (`T-134`, P2)
1. **Decompose `file_editor.rs` -> `crates/tul-studio/src/studio/panels/file_editor/`**:
   - `mod.rs` (panel struct, state, lifecycle), `code_view.rs` (editor + gutter), `diff_view.rs` (unified/split diff + blame + hover), `markdown_view.rs` (Markdown + Mermaid + lightbox), `lsp_overlays.rs` (rename/refs/code-actions).
2. **Eliminate Blocking `std::fs` I/O**:
   - Move `save_file` (`file_editor.rs:2114`), LSP post-rename/code-action reads (`L2589`, `L4257`), and `search_replace.rs:256-260` diff file writes to `cx.background_executor()` with tracked temp-file cleanup on `Drop`.
3. **Domain-Scoped State Observers**:
   - Migrate `StudioRootView` and the 11 panels off monolithic `cx.observe(&studio)` onto domain entities (`editor_domain`, `project_domain`, `debug_domain`, `chrome_domain`, `perf_domain`), and gate `codegen.rs` on `script_revision`.

---

## Exact File Scope

- `docs/ide-ui-taste-audit.md` *(audit findings)*
- `crates/tul-gpui/src/{theme.rs, views/workspace.rs, views/stack.rs}`
- `crates/tul-ui/src/{controls.rs, overlay.rs, tokens.rs, lists.rs}` *(and `crates/tul-style/` cleanup)*
- `crates/tul-plugin-abi/src/lib.rs`, `crates/tul-plugin-sdk/src/lib.rs`
- `crates/tul-studio/src/studio/{root.rs, layout.rs, panels/*.rs}`
- `plugins/{git-studio-rs, tul-plan-rs, acp-chat-go, go-lang-rs, theme-pack-rs}`

---

## Verification Strategy

1. `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test --workspace --lib`
2. `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo run -p tul-lint -- --strict` (**0 errors, 0 warnings**)
3. Plugin builds: `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo build --offline --target wasm32-unknown-unknown --release` in Rust plugin crates + Go WASM build for `acp-chat-go`
4. Live `tul-ctl audit --name studio --contrast --fail-on error` across `Orbit`, `Light`, and `Retro` themes
