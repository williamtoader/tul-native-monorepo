# Feature Specification: Spec 012 — Theme API Parity & Plugin Color Pickers

**Plan:** `P-35`
**Status:** Approved (User Request)

## Summary
Achieve full parity between built-in `tul_gpui::Theme` configuration and the plugin theming API (`ThemeContribution`), add native `ColorPicker`, `Switch`, and `Slider` controls to the plugin UI tree (`UiNode`), and upgrade `theme-designer-rs` to use interactive color pickers and expose every configurable theme surface, bevel, geometry metric, flag, font family, editor chrome token, and syntax token.

## User Stories
1. **Plugin Theme Author** — As a theme author, I can configure all surfaces (`bg_header_active`, `bg_hover`, `bg_elevated`, `bg_console`), text/editor/console foregrounds, semantic colors (`success`, `warning`, `danger`, `info`, `drop_zone`, `close_hover`, `splitter_grip`), retro bevels (`retro_bevel_light`, `retro_bevel_dark`, including `"none"` to clear), layout geometry (`tab_height`, `splitter_size`, `radius_panel`, `radius_inner`, `stack_border_width`, `tab_gap`), theme flags (`tab_pill_rounded`, `tab_show_active_bar`, `header_highlight_active`), and typography (`font_family`, `mono_font_family`) from `plugin.toml` or `host::theme::preview`.
2. **Plugin UI Author** — As a plugin developer, I can emit `UiNode::ColorPicker`, `UiNode::Switch`, and `UiNode::Slider` without modifying `UiEvent` (changes reuse `UiEvent::InputChange`).
3. **Theme Designer User** — As a TulStudio user, I can pick colors visually with native color pickers alongside hex inputs, adjust radii/borders/tab metrics with sliders, toggle theme flags and retro 3D bevels with switches, edit fonts, preview live across the IDE, and export valid JSON, TOML (`[[themes]]`), or Rust `Theme` code.

## Acceptance Criteria
- Old `plugin.toml` manifests and v1 `DesignerDraft` KV payloads deserialize without error (`#[serde(default)]` on all new fields).
- `PluginManifest::validate()` validates all new hex colors, accepts `""`/`"none"` for retro bevels, and enforces finite numeric bounds on `ThemeLayoutContribution`.
- `PluginPanelView` renders `ColorPicker` (anchored `Anchor::TopRight`), `Switch` (accessible label + tooltip), and `Slider` (label + unit badge) and syncs external changes without fighting open popovers or active drags.
- `theme_from_contribution` preserves existing fallback propagation while allowing explicit overrides for every new color, bevel clearing, clamped geometry, flags, and fonts.
- `theme-designer-rs` covers all 17 editor chrome tokens, all 23 syntax tokens, all surface/semantic/console/bevel colors, 6 geometry sliders, 4 flag switches, and 2 font inputs while staying well below `MAX_UI_NODES` per tab.
- `tul-lint --strict` reports `0 error(s), 0 warning(s)` and unit tests pass across `tul-plugin-abi`, `tul-plugin-host`, `tul-studio`, and `theme-designer-rs`.
