# Tasks: Spec 015 — P-37 UX Polish, Stack Policies & Multi-Project Windows

**Plan:** `P-37`

## Workstream A — Stack Schema Policies

- [x] **T-186**: Stack schema per-direction / full split disable (`tul-core`, `tul-gpui`) + apply to `tul-studio` left & right sidebars
- [x] **T-189**: Stack schema `disable_tab_drop` (`tul-core`, `tul-gpui`) + apply to `tul-paint` headless tools sidebar

## Workstream B — Unified Tab Text, Vertical Tabs & Retro Cleanup

- [x] **T-188**: Unify horizontal & vertical tab title rendering onto crisp `1:1` Retina CoreText pipeline (`tab_text.rs`, with `ExactSize` SVG fallback) in `tul-gpui` — see `research.md`
- [x] **T-192**: Apply `theme.tab_gap` to vertical tab strips in `tul-gpui`
- [x] **T-193**: Match vertical tab close-button padding and gap to horizontal tabs in `tul-gpui`
- [x] **T-194**: Remove unused 3D retro bevel fields/UI across `tul-gpui`, `tul-plugin-abi`, `tul-studio`, and `plugins/theme-designer-rs`

## Workstream C — Plugin Auto-Expanding Textareas

- [x] **T-187**: Add auto-expanding `UiNode::TextArea` in `tul-plugin-abi` & `PluginPanelView`; adopt in `tul-plan-rs`, `feedback-steer-rs`, and `acp-chat-go`

## Workstream D — Multi-Project Windows & Merging

- [x] **T-190**: Prompt Same Window vs New Window on project open, add multi-window project registry, and reset old layout/tabs cleanly on project switch
- [x] **T-191**: Add top-bar multi-project "Merge All Project Windows" into a single window with a top project tab bar
