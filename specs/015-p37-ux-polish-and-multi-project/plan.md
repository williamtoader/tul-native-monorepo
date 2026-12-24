# Implementation Plan: P-37 UX Polish, Stack Policies & Multi-Project Windows

**Branch**: `015-p37-ux-polish-and-multi-project` | **Date**: 2026-12-24 | **Spec**: [spec.md](./spec.md)

## Summary

Implement all 9 `P-37` tickets (`T-186` through `T-194`) in 4 cohesive workstreams:
1. **Stack Split & Tab-Drop Policies (`T-186`, `T-189`)** across `tul-core`, `tul-gpui`, `tul-studio`, and `tul-paint`.
2. **Unified `1:1` Retina Tab Text, Vertical Tab Spacing/Padding & Retro Bevel Removal (`T-188`, `T-192`, `T-193`, `T-194`)** across `tul-gpui`, `tul-plugin-abi`, `tul-studio`, and `plugins/theme-designer-rs` (detailed root-cause analysis and invariants in [research.md](./research.md)).
3. **Auto-Expanding Plugin Textareas (`T-187`)** via `UiNode::TextArea` in `tul-plugin-abi`, `PluginPanelView`, `tul-plan-rs`, `feedback-steer-rs`, and `acp-chat-go`.
4. **Multi-Project Window Prompt, Clean Project Switch & Top-Bar Multi-Project Merge (`T-190`, `T-191`)** via `StudioAppRegistry`, `ProjectSession`/`ProjectTab`, `StudioRootView`, `menus.rs`, and `commands.rs`.

## Technical Context

**Language/Version**: Rust (workspace edition) + Go (`wasip1/wasm` for `plugins/acp-chat-go`)

**Primary Dependencies**: `tul-core`, `tul-gpui`, `tul-ui`, `tul-plugin-abi`, `tul-plugin-sdk`, `tul-plugin-host`, `tul-studio`, `tul-paint`, `gpui-kit 1.0.0` (`gpui-component` / `gpui-base`)

**Storage**: `.tulstudio/workspace.json` per project; JSON layout configs (`ItemConfig`)

**Testing**: `cargo test -p tul-core --tests`, `cargo test -p tul-plugin-abi -p tul-plugin-sdk -p tul-plugin-host -p tul-paint --lib`, `cargo test --workspace --lib`, `cargo test -p tul-studio --test locator_and_script_tests`, plugin unit tests (`cargo test` / `go test`), `cargo run -p tul-lint -- --strict`

**Target Platform**: macOS desktop (`tul-studio`, `tul-paint`) + `wasm32-unknown-unknown` / `wasip1/wasm` plugins

**Project Type**: Multi-crate desktop IDE workspace + out-of-workspace WASM plugins

**Performance Goals**: 120fps GPUI UI thread; cached `1:1` physical-pixel tab label `RenderImage`s (`TAB_LABEL_CACHE_LIMIT = 512`, `cx.drop_image` eviction)

**Constraints**: Sequential macOS Cargo commands with `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer`; `--offline` Rust WASM plugin builds; never run standalone `cargo test -p tul-gpui`

**Scale/Scope**: 6 workspace crates (`tul-core`, `tul-gpui`, `tul-plugin-abi`, `tul-studio`, `tul-paint`) + 4 plugins (`theme-designer-rs`, `tul-plan-rs`, `feedback-steer-rs`, `acp-chat-go`)

## Constitution Check

| Article | Status | Notes |
| :--- | :--- | :--- |
| **I — 120fps Main-Thread Sanctity** | PASS | Tab label `RenderImage`s are cached in thread-local `TAB_LABEL_IMAGE_CACHE` (`512` max, `cx.drop_image` on eviction); `hovered_tab` skips re-renders on active tabs. Project shutdown/window close uses async/deferred hooks; no blocking I/O added on UI thread. |
| **II — Capability-Sandboxed Extensibility** | PASS | `UiNode::TextArea` is purely declarative UI; no new plugin permissions or host secret exposure. Removing `retro_bevel_*` shrinks ABI surface. |
| **III — Inspectable & Testable by Construction** | PASS | Both horizontal and vertical tabs expose `.test_text(title)`. Modal cards/buttons have `.id(...)` before `.test_support()`, `.label(...)`, and `.min_w(px(22.0))`. Agent commands added for multi-project window ops. |
| **IV — Spec-First & Unified Tracking** | PASS | Spec 015 linked to `P-37`; `tasks.md` embeds `T-186`..`T-194` for exact `tul-plan spec sync` / `spec check` parity. |
| **V — GPUI UI & Resource Invariants** | PASS | Open-project modal uses `tul_ui::modal_backdrop` + `modal_shell` (`.occlude()`, `.on_scroll`, `.on_mouse_down` stop propagation). `Textarea` wrappers use `.flex_none().w_full().min_w_0()` (no height clipping). Closing the last project tab defers `window.remove_window()` via `cx.spawn`. |
| **VI — Verification Before Completion** | PASS | All Cargo, plugin, WASM, lint, and `tul-plan spec check` verifications are mandatory before marking tasks done. |

## Project Structure

### Documentation (this feature)

```text
specs/015-p37-ux-polish-and-multi-project/
├── spec.md
├── plan.md
├── research.md
└── tasks.md
```

### Source Code Scope

```text
crates/tul-core/src/
├── lib.rs                          # Re-export SplitDirection
├── types.rs                        # SplitDirection, ItemConfig fields & builders
├── node.rs                         # StackData fields & policy helpers
└── engine/
    ├── serde_io.rs                 # Build/serialize policy fields
    └── mutation.rs                 # Enforce policies in execute_drop

crates/tul-gpui/src/
├── model.rs                        # split_tab & drop preview guards, hovered_tab tracking
├── theme.rs                        # Remove retro_bevel_light / retro_bevel_dark
└── views/
    ├── mod.rs                      # Export tab_text
    ├── tab_text.rs                 # NEW: 1:1 Retina CoreText + ExactSize SVG fallback renderer
    ├── stack.rs                    # Unified 1:1 snapped paint_image, tab_gap, padding/gap parity
    └── workspace.rs                # Context menu split disable flags

crates/tul-paint/src/
└── layout.rs                       # disable_tab_drop on headless toolstrip stack

crates/tul-plugin-abi/src/
└── lib.rs                          # Remove retro_bevel_*, add UiNode::TextArea

crates/tul-studio/src/
├── main.rs                         # Use window_manager & StudioAppRegistry
└── studio/
    ├── mod.rs                      # Export window_manager
    ├── window_manager.rs           # NEW: ProjectSession, StudioAppRegistry, merge/open helpers
    ├── root.rs                     # ProjectTab list, top tab bar, open-project modal
    ├── layout.rs                   # disable_split on left & right sidebars
    ├── commands.rs                 # MergeAllProjectWindows, Next/PrevProjectTab
    ├── menus.rs                    # Dynamic active-studio routing + Window menu items
    ├── state/
    │   ├── mod.rs                  # pending_open_project field, reset_workspace_layout plugin attach
    │   └── project_ops.rs          # request_open_project + clean set_project_root reset
    └── panels/
        └── plugin_panel.rs         # Remove retro_bevel_*, add TextareaState rendering

plugins/
├── theme-designer-rs/src/lib.rs    # Remove retro_bevel_* state, exports & UI
├── tul-plan-rs/src/lib.rs          # TextArea for quick-add-task & quick-add-note
├── feedback-steer-rs/src/lib.rs    # TextArea for feedback-title & feedback-details
└── acp-chat-go/ui.go               # TextArea for chat-input
```

## Contracts

### Stack Policy JSON Schema (`ItemConfig`, camelCase)
```json
{
  "type": "stack",
  "disableSplit": true,
  "disabledSplitDirections": ["left", "right"],
  "disableTabDrop": true
}
```
All three fields default to `false` / `[]` and are omitted when default.

### Plugin UI ABI (`UiNode::TextArea`, snake_case tag)
```json
{
  "type": "text_area",
  "id": "chat-input",
  "value": "",
  "placeholder": "...",
  "submit_label": "Send",
  "style": "composer",
  "clear_on_submit": true,
  "min_rows": 1,
  "max_rows": 6,
  "submit_on_enter": true
}
```

### Complexity Tracking

No Constitution violations. Removing 3D retro bevels and unifying tab text onto one SVG renderer both reduce code complexity and eliminate divergence.
