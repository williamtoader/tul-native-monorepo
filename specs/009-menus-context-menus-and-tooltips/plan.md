# Implementation Plan: Menu Bar Menus, Context Menus, and Tooltips

**Branch**: `009-menus-context-menus-and-tooltips` | **Date**: 2026-12-16 | **Spec**: [spec.md](./spec.md)  
**Plan Tracking**: `tul-plan` **P-34** (`T-135` – `T-139`, Decision `N-104`)

---

## Summary

Deliver full native macOS menu bar coverage (extending `File`, `Edit`, `View` and adding `Run`, `Tools` with live plugin `[[menus]]` mounting, `Window`, and `Help`), a reusable viewport-clamped `tul_ui::context_menu` primitive deployed across all 9 primary and secondary IDE right-click surfaces, and 100% tooltip coverage (all 128 uncovered `Button::new` sites, `tul-gpui` stack/tab chrome, `#ide-global-status-bar`, and WASM plugin compact buttons) with dynamic live-keybinding hints.

---

## Technical Context

**Language/Version**: Rust (workspace edition) + Go / Rust (existing `wasmi` WASM plugins)  
**Primary Dependencies**: `gpui`, `gpui_component`, `tul-ui`, `tul-gpui`, `tul-plugin-abi` (v2.1), `tul-plugin-host`, `libdevtuls`  
**Storage**: Workspace settings (`StudioSettings`, recent projects/files in memory/settings JSON) — no new database schema  
**Testing**: `cargo test --workspace --lib`, `cargo run -p tul-lint -- --strict`, offline `--target wasm32-unknown-unknown --release`, live `tul-ctl` inspection  
**Target Platform**: macOS Desktop (`TulStudio` native window + macOS menu bar)  
**Project Type**: Multi-crate Rust workspace + sandboxed WASM plugins  
**Performance Goals**: Zero main-thread blocking (`120fps` budget); `ContextMenu` opens `< 1 frame`; deferred menu bar sync  
**Constraints**: GPUI overlay invariants (`.occlude()`, scroll/click propagation blocking, `.id(...).test_support()`), deferred `cx.set_menus()` via `cx.spawn`, `--offline` WASM plugin builds, no inverted `tul-gpui -> tul-studio` dependency  
**Scale/Scope**: 3 host crates (`tul-ui`, `tul-gpui`, `tul-studio`), 19 `tul-studio` modules (128 `Button::new` calls + 9 context menu targets + 7 top-level menus), 3 WASM plugins (`git-studio-rs`, `tul-plan-rs`, `acp-chat-go`)

---

## Constitution Check

*GATE: Checked against `.specify/memory/constitution.md` before implementation.*

| Article | Gate Requirement | Design Compliance & Status |
|---------|------------------|----------------------------|
| **Article I — 120fps Main-Thread Sanctity** | No blocking FS, subprocess, LSP/DAP RPC, or blocking WASM locks on UI thread | **PASS** — `build_studio_menus` reads in-memory snapshots (`StudioSettings`, cached recent projects, `PluginManifest` snapshots); context-menu clipboard/LSP/terminal/FS actions reuse async `cx.spawn` / background executor handlers. |
| **Article II — Capability-Sandboxed Extensibility** | Plugin actions respect `plugin.toml` permissions and `is_secret_path` / gesture gates | **PASS** — `Tools` menu mounts only declared `[[menus]]` items from active manifests and routes execution through `PluginManager`'s existing capability-checked command dispatcher; plugin buttons only gain descriptive `tooltip` text. |
| **Article III — Inspectable & Testable by Construction** | Deterministic `.id(...).test_support()`, `.label(...)`, `min_w(22px)`, `tul-lint --strict` | **PASS** — `#tul-context-menu`, backdrop, and menu item rows (`#ctx-menu-item-<id>`) chain `.id(...).test_support()`; `stack.rs` icon chrome and all icon-only buttons retain `.label(...)` + `.min_w(px(22.0))`; verified via `tul-lint --strict`. |
| **Article IV — Spec-First & Unified Tracking** | Spec Kit docs linked to `tul-plan` `P-*` / `T-*` | **PASS** — Linked to `tul-plan` **P-34** with atomic tasks `T-135`–`T-139` and architectural decision note `N-104`. |
| **Article V — GPUI UI & Resource Invariants** | `.occlude()`, scroll/click stop-propagation, `.flex_none()`, deferred `cx.set_menus()` | **PASS** — `tul_ui::context_menu` backdrop and card strictly enforce `.occlude()`, `.on_scroll(\|_, _, cx\| cx.stop_propagation())`, and `.on_mouse_down(MouseButton::Left, \|_, _, cx\| cx.stop_propagation())`; all menu bar rebuilds run via `cx.spawn`. |
| **Article VI — Verification Before Completion** | `DEVELOPER_DIR` prefix, sequential `cargo`, `--offline` WASM, tests run before `task done` | **PASS** — Tasks `T-135`–`T-139` specify per-phase tests, `tul-lint --strict`, `cargo test --workspace --lib`, offline WASM builds, and `tul-ctl` smoke verification. |

---

## Architecture & Component Design

### 1. Reusable Context Menu Primitive (`crates/tul-ui/src/context_menu.rs`)

- **Data Model**:
  - `ContextMenuItem`:
    - `Action { id: SharedString, label: SharedString, icon: Option<IconName>, shortcut: Option<SharedString>, disabled: bool, danger: bool, on_select: Rc<dyn Fn(&mut Window, &mut App)> }`
    - `Separator`
    - `SectionHeader(SharedString)`
  - `ContextMenuState`:
    - `anchor: Point<Pixels>` (window coordinates)
    - `items: Vec<ContextMenuItem>`
    - `focused_index: Option<usize>` (for `Up`/`Down`/`Enter` keyboard navigation)
- **Viewport Clamping & Layout**:
  - Estimate menu dimensions (`width ~ 230px–260px` or bounded max width, height derived from item/separator/header count with `padding`), clamp `(x, y)` against `window.viewport_size()` with `8px` edge margin so menus near bottom-right never clip offscreen.
- **Single Active Menu Slot**:
  - `StudioRoot` owns a single `active_context_menu: Option<ContextMenuState>` overlay slot (plus window-level dispatch helper/callback passed or triggered via GPUI event/context) for IDE panels, while `workspace.rs` coordinates closing any stack tab menu when another context menu opens (preventing stacked menus).
- **GPUI Overlay Invariants**:
  - Full-window transparent dismissal backdrop: `.absolute().inset_0().occlude().on_scroll(|_, _, cx| cx.stop_propagation())`, dismissing on Left/Right `mouse_down` outside the card.
  - Menu card (`#tul-context-menu`): `.occlude().on_scroll(|_, _, cx| cx.stop_propagation()).on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())`, semantic tokens (`bg_elevated`, `border`, `bg_hover`, `danger`, `text_primary`, `text_muted`).
  - `Escape` key handler dismisses cleanly and restores focus; `ArrowUp`/`ArrowDown`/`Enter` step through enabled `Action` rows; every row uses `.id(...).test_support()`.

### 2. Native macOS Menu Bar & Plugin `[[menus]]` (`crates/tul-studio/src/studio/menus.rs`, `actions.rs`, `root.rs`)

- **Action Definitions (`actions.rs`)**: Declare typed GPUI `actions!` for all missing `File`, `Edit`, `View`, `Run`, `Tools` (including `ReloadAllPlugins`, `OpenPluginManager`, and dynamic `TriggerPluginMenuItem { plugin_id, command_id }`), `Window` (`WindowMinimize`, `WindowZoom`, `CloseWindow`), and `Help` (`ShowKeyboardShortcuts`, `ShowWorkspaceDiagnostics`) commands.
- **Builder Signature**: Extend `build_studio_menus(settings: &StudioSettings, plugin_menus: &[PluginMenuEntry], recent_items: &[RecentEntry]) -> Vec<Menu>` so menus are pure data construction testable in isolation.
- **Dynamic Plugin `Tools` Menu**:
  - Read enabled plugins' `[[menus]]` metadata from `PluginManager` snapshot (`try_lock()` / cached manifest metadata), group items per plugin with section separators, bind to parameterized `TriggerPluginMenuItem` action or command ID, and append `Reload All Plugins` + `Plugin Manager…`.
- **Deferred Synchronization**:
  - Wrap `cx.set_menus(build_studio_menus(...))` in a helper `schedule_menu_sync(cx)` using `cx.spawn` whenever settings, recent files/projects, or plugins load/reload.

### 3. Host-Decoupled Stack Tab Hook (`crates/tul-gpui/src/views/workspace.rs`, `stack.rs`)

- Keep `tul-gpui` independent of `tul-studio`: add an optional callback/trait hook on `WorkspaceView` (e.g., `TabContextMenuContributor`) returning extra `tul_ui::ContextMenuItem`s (`Copy Path`, `Copy Relative Path`, `Reveal in Project Tree`, `Close Saved Tabs`, `Split Right`, `Split Down`) and handling `Close Tabs to the Right` / `Maximize / Restore Stack` natively in `tul-gpui`.
- Replace custom inline `#tul-context-menu` styling drift in `workspace.rs` with `tul_ui::context_menu` primitives so tabs and all studio panels share identical look, clamping, and testability.

### 4. Core & Secondary Panel Context Menus (`crates/tul-studio/src/studio/panels/*`)

- Each panel registers a right-click (`MouseButton::Right`) handler at the row/surface level constructing `Vec<ContextMenuItem>` with live shortcuts from `StudioSettings` and emitting a request to open the single window context menu:
  - **Core (P0)**: `project_files.rs` (File vs Folder vs Empty Workspace root), `file_editor/{mod.rs, code_view.rs}` (LSP + Clipboard + Breakpoints + View + Path), `terminal.rs` (`!mouse_reporting || modifiers.shift` guard so Vim/tmux keep standard right-click).
  - **Secondary (P1)**: `file_editor/diff_view.rs`, `search_replace.rs`, `debugger.rs` (per-section hit target: Variables/Watches, Breakpoints, Call Stack), `console.rs`, `inspector.rs`.

### 5. Comprehensive Tooltip Coverage & Live Shortcut Hints (`crates/tul-studio/src/studio/tooltip.rs`)

- **`tooltip_with_shortcut(description: &str, command_id: Option<&str>, settings: &StudioSettings) -> SharedString`**: looks up `settings.effective_shortcut_by_id(command_id)` and formats `"{description} ({shortcut})"` when bound, or `"{description}"` when unbound.
- **`tooltip_destructive(action: &str, effect: &str, command_id: Option<&str>, settings: &StudioSettings)`**: appends concise consequence/confirmation cue (e.g., `"Delete File… (prompts for confirmation)"`).
- **Button Audit Sweep**: Cover all **128** missing `Button::new` call sites across the 19 listed files (`settings.rs` 30 .. `console.rs` 1).
- **Non-Button Chrome**:
  - `crates/tul-gpui/src/views/stack.rs`: add GPUI `.tooltip(...)` on `popout-*`, `min-*`, `max-*`, `close-*`, `overflow-*`, `tab-close-*`, and truncated tab title labels.
  - `crates/tul-studio/src/studio/root.rs`: add `.tooltip(...)` to `#ide-global-status-bar` indicators (LSP status, active buffer language/line-col/encoding, plugin count, active theme).
  - `plugins/{git-studio-rs, tul-plan-rs, acp-chat-go}`: populate `tooltip: Some(...)` on compact/icon `UiNode::Button` nodes using ABI v2.1 (`tul-plugin-sdk` helpers) and rebuild WASM binaries with `--offline`.

---

## Project Structure & File Scope

```text
specs/009-menus-context-menus-and-tooltips/
├── spec.md              # Feature specification & inventories
├── plan.md              # This technical implementation plan
└── tasks.md             # Phased checklist synced 1:1 with tul-plan P-34

crates/
├── tul-ui/src/
│   ├── lib.rs           # Export context_menu module
│   └── context_menu.rs  # [NEW] Reusable clamped context menu primitive
├── tul-gpui/src/views/
│   ├── workspace.rs     # Tab context menu hook + tul_ui::context_menu integration
│   └── stack.rs         # Stack header, tab-close, and truncated title tooltips
└── tul-studio/src/studio/
    ├── tooltip.rs       # [NEW] tooltip_with_shortcut & destructive tooltip helpers
    ├── actions.rs       # New File/Edit/View/Run/Tools/Window/Help GPUI actions
    ├── menus.rs         # Extended build_studio_menus + dynamic plugin [[menus]]
    ├── root.rs          # Menu action dispatch, deferred cx.set_menus, status bar + 4 button tooltips
    └── panels/
        ├── project_files.rs
        ├── file_editor/{mod.rs, code_view.rs, diff_view.rs, lsp_overlays.rs}
        ├── terminal.rs
        ├── search_replace.rs
        ├── debugger.rs
        ├── console.rs
        ├── inspector.rs
        ├── settings.rs      # 30 button tooltips
        ├── preview.rs       # 11 button tooltips
        ├── launcher.rs      # 10 button tooltips
        ├── script_editor.rs # 9 button tooltips
        ├── command_palette.rs # 6 button tooltips
        ├── perf.rs          # 6 button tooltips
        ├── plugin_panel.rs  # 4 button tooltips
        ├── trace.rs         # 4 button tooltips
        ├── state_inspector.rs # 3 button tooltips
        ├── welcome.rs       # 3 button tooltips
        └── codegen.rs       # 1 button tooltip

plugins/
├── git-studio-rs/src/lib.rs # Compact button tooltips + offline WASM rebuild
├── tul-plan-rs/src/lib.rs   # Compact button tooltips + offline WASM rebuild
└── acp-chat-go/main.go      # Compact button tooltips + WASM rebuild
```

---

## Verification Strategy

1. **Static Invariants & Lints**:
   - `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo run -p tul-lint -- --strict` (must report `0 error(s), 0 warning(s)`).
   - Repo-wide grep check confirming zero `Button::new` calls without `.tooltip(...)` in `crates/tul-studio/src/studio/`.
2. **Unit & Workspace Tests**:
   - Unit tests for `tul_ui::context_menu` viewport clamping & item filtering/navigation, `tooltip_with_shortcut` dynamic formatting, and `build_studio_menus` menu tree / plugin `Tools` assertions.
   - `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test --workspace --lib`.
3. **Offline Plugin WASM Builds**:
   - `cargo build --offline --target wasm32-unknown-unknown --release` for `git-studio-rs` and `tul-plan-rs`; `GOOS=wasip1 GOARCH=wasm go build -buildmode=c-shared -o plugin.wasm .` for `acp-chat-go`.
4. **Live GUI Smoke Check (`tul-ctl`)**:
   - Trigger `#tul-context-menu` via `tul-ctl` / test harness on project tree, editor, and stack tabs; confirm single-menu replacement, viewport clamping, and `Escape` dismissal.
