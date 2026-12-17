# TulStudio IDE & Plugin UI Taste Audit

**Date:** 2026-12-16  
**Scope Audited:** **25,834 LOC** across `tul-studio` (`root.rs`, `layout.rs`, 18 panels), `tul-gpui` (`theme.rs`, `views/*.rs`), `tul-ui`, `tul-plugin-abi`, and all 5 plugins (`acp-chat-go`, `git-studio-rs`, `tul-plan-rs`, `go-lang-rs`, `theme-pack-rs`).  
**Improvement Plan:** [specs/008-ide-ui-polish-and-architecture/spec.md](file:///Users/madnerd/tul-rust/specs/008-ide-ui-polish-and-architecture/spec.md) (`P-33` / `T-130`–`T-134`)

---

## Executive Summary & Scorecard

TulStudio has strong underlying engine capabilities (docking, WASM sandboxing, Tree-sitter, LSP, DAP, live devtools, Markdown/Mermaid), **but the UI layer grew organically into a collection of ad-hoc workarounds**. Good intentions (`tul-ui`, `tul-style`, `tul-gpui` themes, `tul-plugin-abi`) exist alongside bypassed abstractions, broken overlays, consumer-app padding inside an IDE, and giant `render()` functions doing disk I/O.

| Metric | Observed Reality | Verdict |
|---|---|---|
| Largest UI file | [file_editor.rs](file:///Users/madnerd/tul-rust/crates/tul-studio/src/studio/panels/file_editor.rs) (**4,567 LOC**; single `render()` is **2,576 LOC**) | **Critical** |
| Hardcoded `rgb()`/`rgba()` calls | **238** across `tul-studio` & `tul-gpui` (198 in `panels/` + `root.rs`, breaking Light/Retro themes) | **Critical** |
| Theme-specific layout branches | **7** `is_retro` / `is_orbit` branches in [stack.rs](file:///Users/madnerd/tul-rust/crates/tul-gpui/src/views/stack.rs) | **Critical** |
| Dead design-system modules | `tul-style` (**0** prod uses), [overlay.rs](file:///Users/madnerd/tul-rust/crates/tul-ui/src/overlay.rs) (**0** uses + violates invariants) | **Critical** |
| Accessibility violations | **21** icon-only `Button`s missing `.label(...)` (4 also lack `.tooltip(...)`) + `16×16px` tab close | **Major** |
| Ad-hoc font & radius scales | **14** distinct font sizes (`9.5px`–`20px`) and **12** distinct border radii (`1px`–`999px`) | **Polish** |
| Silently dropped plugin ABI fields | `Row.pad`, `TextInput.value`, non-`"between"` `Row.justify`, toast severity | **Critical** |
| Unconfirmed destructive plugin actions | `git checkout --` (discard), `git branch -D`, `git stash drop` execute in 1 click | **Critical** |

---

## 1. Core IDE Chrome, Layout & Density ("Consumer Card App vs Enterprise IDE")

### 1.1 Startup Viewport Squandered on Empty Chrome ([layout.rs](file:///Users/madnerd/tul-rust/crates/tul-studio/src/studio/layout.rs))
- **32% right dock (`min_width: 280px`)** is permanently occupied on launch by `Inspector` and `App State` ([layout.rs#L36-L43](file:///Users/madnerd/tul-rust/crates/tul-studio/src/studio/layout.rs#L36-L43)) — both render empty `"No active session"` stubs until a sandbox app connects.
- **Left dock (`260px`)** pins `launcher` ("Sandbox") with `.with_closeable(false)` ([layout.rs#L14-L23](file:///Users/madnerd/tul-rust/crates/tul-studio/src/studio/layout.rs#L14-L23)), even though Run/Debug/Stop already live permanently in the topbar ([root.rs#L135-L184](file:///Users/madnerd/tul-rust/crates/tul-studio/src/studio/root.rs#L135-L184)).
- **Center editor stack starts completely blank** (`ItemConfig::stack(vec![])`, [layout.rs#L25](file:///Users/madnerd/tul-rust/crates/tul-studio/src/studio/layout.rs#L25)) with no welcome view, recent files, or keyboard shortcut hints.
- **Orbit default proportions** ([theme.rs#L113-L116](file:///Users/madnerd/tul-rust/crates/tul-gpui/src/theme.rs#L113-L116)): `tab_height: 46.0` and `radius_panel: 18.0` waste vertical space and look like mobile/consumer cards rather than a high-density workstation IDE (compare `Retro: 32px`, `Cyber: 36px`, `Executive: 38px`).

### 1.2 Triple-Stacked Status Bars & Double Toolbars
- **Three competing status bars at the bottom of the screen:**
  1. Global IDE bar `ide-global-status-bar` ([root.rs#L277](file:///Users/madnerd/tul-rust/crates/tul-studio/src/studio/root.rs#L277)).
  2. Terminal's own `status_bar(&theme)` sitting directly above the global bar ([terminal.rs#L1268](file:///Users/madnerd/tul-rust/crates/tul-studio/src/studio/panels/terminal.rs#L1268)).
  3. Hand-rolled `10.5px` status bars in [file_editor.rs#L4322-L4370](file:///Users/madnerd/tul-rust/crates/tul-studio/src/studio/panels/file_editor.rs#L4322-L4370) and [script_editor.rs#L1074-L1106](file:///Users/madnerd/tul-rust/crates/tul-studio/src/studio/panels/script_editor.rs#L1074-L1106) duplicating LSP status, line/col, tab width, and soft-wrap state.
- **Nested double-bordered toolbar in Settings** ([settings.rs#L2113-L2151](file:///Users/madnerd/tul-rust/crates/tul-studio/src/studio/panels/settings.rs#L2113-L2151)): `panel_toolbar(&theme)` (which already brings its own padding, background, and `border_b_1`) is wrapped inside a `top_bar` div that applies *another* `px(14).py(8).bg(theme.bg_panel).border_b_1()`.
- **Broken Settings search on category tabs** ([settings.rs#L2191-L2221](file:///Users/madnerd/tul-rust/crates/tul-studio/src/studio/panels/settings.rs#L2191-L2221)): typing in `settings-kb-search` silently does nothing unless `active_category == SettingsCategory::All` or `Keybindings`.
- **Overcrowded editor & debugger chrome**: [file_editor.rs](file:///Users/madnerd/tul-rust/crates/tul-studio/src/studio/panels/file_editor.rs) packs 10+ buttons into one toolbar (36 `Button::new` calls total); [debugger.rs#L378-L492](file:///Users/madnerd/tul-rust/crates/tul-studio/src/studio/panels/debugger.rs#L378-L492) embeds a custom `34px` vertical `left_rail` inside a bottom-docked panel that already has topbar Run/Debug controls, a `top_bar`, and sub-tabs.
- **Inconsistent panel headers & empty states**: `inspector.rs`, `state_inspector.rs`, and `launcher.rs` omit `panel_toolbar(&theme)`; `search_replace.rs` and `launcher.rs` omit `tul_ui::empty_state`.

---

## 2. Design System Failure & Theme Leaks

### 2.1 Theme-Identity Branching in Core Layout ([stack.rs](file:///Users/madnerd/tul-rust/crates/tul-gpui/src/views/stack.rs))
- [theme.rs#L82-L83](file:///Users/madnerd/tul-rust/crates/tul-gpui/src/theme.rs#L82-L83) exposes `pub is_retro: bool` and `pub is_orbit: bool`.
- [stack.rs](file:///Users/madnerd/tul-rust/crates/tul-gpui/src/views/stack.rs) branches on them **7 times** (L108, L150, L176, L243, L376, L790, L808) to alter border thickness (`2.0` vs `1.0`), tab gap (`6.0` vs `2.0`), corner rounding, header background, control color, and active accent strips — violating theme-agnostic layout discipline.

### 2.2 Missing Semantic Tokens → 238 Hardcoded Colors & Broken Light Mode
- `Theme` has no `success`, `warning`, `error`, `info`, `bg_hover`, `bg_elevated`, or `text_muted` tokens.
- Views compensate with **238 hardcoded `rgb()`/`rgba()`/`hsla()` calls** (`file_editor.rs`: 62, `debugger.rs`: 34, `terminal.rs`: 27, `settings.rs`: 12, `project_files.rs`: 9, `command_palette.rs`: 8, `script_editor.rs`: 7, `launcher.rs`: 7, `root.rs`: 4).
- **Legibility failure on Light/Retro:** [workspace.rs#L834-L835](file:///Users/madnerd/tul-rust/crates/tul-gpui/src/views/workspace.rs#L834-L835) hardcodes Dracula neon `rgb(0x50fa7b)` and `rgb(0xf1fa8c)` on toasts; [file_editor.rs#L3665-L3667](file:///Users/madnerd/tul-rust/crates/tul-studio/src/studio/panels/file_editor.rs#L3665-L3667) and [script_editor.rs#L1143](file:///Users/madnerd/tul-rust/crates/tul-studio/src/studio/panels/script_editor.rs#L1143) hardcode light-on-dark pastels (`0xfca5a5`, `0xfcd34d`) that wash out on light themes.

### 2.3 Dead Design System (`tul-style` & `tul-ui`)
- **`tul-style` crate & `tul-ui::style`**: **0 production uses** in `tul-studio` or `tul-paint` (only used in `tul-demo/src/components/ui_gallery.rs`).
- **[tul-ui/src/overlay.rs](file:///Users/madnerd/tul-rust/crates/tul-ui/src/overlay.rs#L6-L41)**: `modal_backdrop`, `modal_shell`, and `palette_shell` have **0 callers** anywhere, and `modal_backdrop` omits `.occlude()` and `.on_scroll(|_, _, cx| cx.stop_propagation())`.
- **`tul-ui` primitives ignored**: `icon_button`, `inspector_row`, `swatch_tile`, `GAP_XS`/`GAP_L`, `PAD_S`/`PAD_L`, and `RADIUS_SM`/`MD`/`LG` have **0 uses** in `tul-studio`, which instead mixes **14 font sizes** (`9.5px`–`20px`) and **12 border radii** (`1px`–`999px`).

---

## 3. Broken Overlays, Focus & Accessibility

### 3.1 Context Menu Overlay Breaks GPUI Invariants ([workspace.rs#L715-L793](file:///Users/madnerd/tul-rust/crates/tul-gpui/src/views/workspace.rs#L715-L793))
- Neither `#tul-context-menu` nor `#context-menu-backdrop` calls `.occlude()` or `.on_scroll(|_, _, cx| cx.stop_propagation())`.
- `#tul-context-menu` lacks `.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())`, so clicking padding between items bubbles to the backdrop and dismisses the menu; wheel scrolling bleeds into underlying editors.

### 3.2 Unanchored Floating Popover & Missing `Escape` Dismissal
- **`ide-run-config-popover`** ([root.rs#L337-L340](file:///Users/madnerd/tul-rust/crates/tul-studio/src/studio/root.rs#L337-L340)) hardcodes `.top(px(36.0)).right(px(130.0))`. When `can_stop` becomes true and inserts the `Stop` button, the Run Config button shifts left while the popover stays stranded at `right: 130px`.
- **Missing `Escape` handling** on `ide-run-config-popover`, `overflow-dropdown-menu`, `tul-context-menu`, and `file_editor.rs`'s `lsp_overlay` / `diff_hover_popover`. Even `mermaid_lightbox`'s `Escape` listener ([file_editor.rs#L2215-L2220](file:///Users/madnerd/tul-rust/crates/tul-studio/src/studio/panels/file_editor.rs#L2215-L2220)) sits on an un-focused `div()` (no `.track_focus(...)`), so clicking the lightbox breaks `Escape`.

### 3.3 Hit-Target & Accessibility Gaps
- **Tab close button is `16×16px`** ([stack.rs#L878-L879](file:///Users/madnerd/tul-rust/crates/tul-gpui/src/views/stack.rs#L878-L879)) and hardcodes `rgb(0xffffff)` on hover.
- **21 icon-only `Button`s omit `.label(...)`**: 12 in `debugger.rs`, 4 in `script_editor.rs`, 2 in `inspector.rs`, 1 in `console.rs`, 1 in `settings.rs` (plus `tul-ui::icon_button` itself at [controls.rs#L12-L21](file:///Users/madnerd/tul-rust/crates/tul-ui/src/controls.rs#L12-L21), which also ignores `MIN_HIT_TARGET_PX`). **4 buttons lack both `.label()` and `.tooltip()`** (`debugger.rs:1212, 1563`; `script_editor.rs:513, 524`).

---

## 4. Monolith `render()` Functions, Sync I/O & Re-render Storms

- **God-file `file_editor.rs` (4,567 LOC; `render()` = 2,576 LOC):** fuses code editing, LSP overlays (rename/refs/code-actions/hover), unified & split git diff + blame, Markdown preview/split, Mermaid renderer/export/lightbox, and breakpoint gutter into one struct.
- **Blocking `std::fs` inside `render()` and click handlers:**
  - `render()` synchronously executes `self.save_file(cx)` (`std::fs::write` + `std::fs::rename`, [file_editor.rs#L1593, L2114](file:///Users/madnerd/tul-rust/crates/tul-studio/src/studio/panels/file_editor.rs#L2114)), triggering `tul-lint` `W003` warnings alongside sync `std::fs::read_to_string` in click handlers (`L2589`, `L4257`) and `search_replace.rs:256-260` (which leaks temp `.diff` files on click without cleanup).
- **10 panels over `400` LOC in `render()` alone:** `file_editor.rs` (2,576), `debugger.rs` (1,701), `script_editor.rs` (910), `inspector.rs` (757), `command_palette.rs` (666), `preview.rs` (625), `terminal.rs` (608), `launcher.rs` (586), `perf.rs` (406), `root.rs` (379).
- **Coarse `cx.observe(&studio)` storms:** `root.rs` and **11 panels** subscribe to the monolithic `StudioState`. `StudioRootView::render` locks `plugin_manager` and clones `run_configs` every frame; [codegen.rs#L69](file:///Users/madnerd/tul-rust/crates/tul-studio/src/studio/panels/codegen.rs#L69) regenerates and diffs the entire Rust test string on *every* `StudioState` notification.

---

## 5. Plugin ABI, Host Bridge (`plugin_panel.rs`) & Individual Plugins

### 5.1 Broken Host `UiNode` Rendering ([plugin_panel.rs](file:///Users/madnerd/tul-rust/crates/tul-studio/src/studio/panels/plugin_panel.rs))
- **`UiNode::TextInput` is hardcoded as a bottom chat-composer bar** ([L837-L881](file:///Users/madnerd/tul-rust/crates/tul-studio/src/studio/panels/plugin_panel.rs#L837-L881)): renders `.w_full().p(px(8.0)).border_t_1().bg(theme.bg_tab)`, ignores `value` (`..` at L841), and unconditionally clears the input on Enter ([L492, L869](file:///Users/madnerd/tul-rust/crates/tul-studio/src/studio/panels/plugin_panel.rs#L492)). Inline inputs in `git-studio-rs` and `tul-plan-rs` look like misplaced chat bars and wipe filters when the user presses Enter.
- **`UiNode::Text` hardcodes `.w_full()`** ([L618-L620](file:///Users/madnerd/tul-rust/crates/tul-studio/src/studio/panels/plugin_panel.rs#L618-L620)): inside `UiNode::Row`, any text claims 100% width and forces sibling badges/buttons onto new lines or crushes `justify: "between"` headers.
- **Silently dropped fields & ID collisions:** `Row.pad` is ignored (`pad: _` at L551), `Row.justify` ignores values other than `"between"` (L561), toast severity is ignored (L373), `CodeBlock` falls back to static `"code"` / `"copy-code"` IDs (L649, L684 — colliding when multiple tool calls expand in `acp-chat-go`), error/warn cards hardcode `rgb(0xf59e0b)`/`rgb(0xef4444)` (L730-731), and `EmptyState` / loading screens hardcode `IconName::Bot` for every plugin (L953, L1020).

### 5.2 Anemic `UiNode` ABI ([tul-plugin-abi/src/lib.rs](file:///Users/madnerd/tul-rust/crates/tul-plugin-abi/src/lib.rs#L260-L386))
- Lacks **`Tabs`/`SegmentedControl`**, **`Icon`/`Tooltip`**, semantic **`Tone`** (`Neutral | Accent | Success | Warning | Danger`), **`Table`/`Tree`/`Select`/`Spinner`/`Spacer`**, and **`ScrollColumn` sticky tail**.
- `Card.tone` leaks chat-specific strings (`"user"` / `"assistant"`) into the host ([plugin_panel.rs#L726-L733](file:///Users/madnerd/tul-rust/crates/tul-studio/src/studio/panels/plugin_panel.rs#L726-L733)).
- `ThemeContribution` ([tul-plugin-abi/src/lib.rs#L66-L85](file:///Users/madnerd/tul-rust/crates/tul-plugin-abi/src/lib.rs#L66-L85)) overrides only **7 of 28** `Theme` fields, so Orbit blue leaks into all 6 `theme-pack-rs` themes.

### 5.3 Plugin-by-Plugin Critique
| Plugin | Bad Taste / UX Bugs |
|---|---|
| [git-studio-rs](file:///Users/madnerd/tul-rust/plugins/git-studio-rs/src/lib.rs) | **Unconfirmed destructive actions:** `↺` (`git checkout --`), `Delete` branch, and `Drop` stash execute in 1 click. File rows pack 5 controls (`Badge` + ghost `Button` filename + `Diff` + `+` + `↺`) with no truncation. Fakes a tree using bordered `Collapsible` boxes capped at 25 dirs / 120 rows. Floating 6px root padding isolates toolbar & status bar from panel edges. Blank `History`/`Branches` empty states; flashes `"Working tree clean."` while loading. |
| [tul-plan-rs](file:///Users/madnerd/tul-rust/plugins/tul-plan-rs/src/lib.rs) | **Hardcodes `"./target/debug/tul-plan"`** (breaks outside `tul-rust`). 5 fake tab buttons wrap onto 2 lines. 4 of 5 tabs lack empty states. `last_error` uses a neutral card with no dismiss button. Floating 6px root padding; duplicates `txt()`/`tab_btn()` helpers from `git-studio-rs`. |
| [acp-chat-go](file:///Users/madnerd/tul-rust/plugins/acp-chat-go/ui.go) | Hand-rolled 30-field Go struct mirroring Rust `UiNode` (missing `vertical`, `keys`). Composer action bar uses `justify: "between"` (which disables `flex_wrap()`), clipping controls in narrow sidebars. Tool-call `CodeBlock`s omit IDs and collide. Config pickers are walls of buttons. |
| [go-lang-rs](file:///Users/madnerd/tul-rust/plugins/go-lang-rs/src/lib.rs) | Sets `panels = false` in `plugin.toml`, yet ships **114 lines of dead `render()`/`on_event()` UI**. Registers 3 Tools menu items (`go.test`, `go.vet`, `go.debug`) without implementing `on_command()` — all 3 menu items are silent no-ops. |
| [theme-pack-rs](file:///Users/madnerd/tul-rust/plugins/theme-pack-rs/src/lib.rs) | Clean 12-line manifest wrapper, but incomplete `ThemeContribution` leaves Orbit blues across `bg_editor`, `bg_header`, `bg_tab_active`, and `border_active_stack`. |
