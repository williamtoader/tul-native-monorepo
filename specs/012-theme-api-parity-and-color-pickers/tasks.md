# Tasks: Spec 012 — Theme API Parity & Plugin Color Pickers

**Plan:** `P-35`

- [x] Extend `tul-plugin-abi` and `tul-plugin-sdk` with `ThemeLayoutContribution`, full color/bevel fields, validation, and `UiNode::{ColorPicker, Switch, Slider}`.
- [x] Update `theme_from_contribution` and render `ColorPicker`, `Switch`, and `Slider` in `PluginPanelView`.
- [x] Upgrade `theme-designer-rs` with color pickers, `Layout` tab (geometry sliders, theme flag switches, retro bevels, fonts), complete editor & syntax palettes, presets, and JSON/TOML/Rust export.
- [x] Rebuild `plugins/theme-designer-rs/plugin.wasm` (`--offline`), run `tul-lint --strict`, and run tests for `theme-designer-rs`, `tul-plugin-abi`, `tul-plugin-host`, and `tul-studio`.
