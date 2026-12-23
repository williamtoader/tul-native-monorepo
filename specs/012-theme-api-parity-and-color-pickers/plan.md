# Implementation Plan: Spec 012 — Theme API Parity & Plugin Color Pickers

**Plan:** `P-35`

## Scope
- `crates/tul-plugin-abi/src/lib.rs` — `ThemeLayoutContribution`, expanded `ThemeContribution`, validation, `UiNode::{ColorPicker, Switch, Slider}`, builders, tests.
- `crates/tul-plugin-sdk/src/lib.rs` — re-export `ThemeLayoutContribution`.
- `crates/tul-studio/src/studio/panels/plugin_panel.rs` — full `theme_from_contribution` mapping, `hsla_to_hex_compact`, `ColorPickerState`/`SliderState` entity maps & subscriptions, rendering arms, tests.
- `plugins/theme-designer-rs/src/lib.rs` & `plugin.wasm` — expanded `DesignerDraft` (`#[serde(default)]`), 5 presets, color pickers + inline hex inputs, `Layout` tab (sliders/switches/fonts), full editor (17) + syntax (23) tokens, JSON/TOML/Rust export, tests.

## Contracts & Compatibility
- `ThemeContribution` changes derive from `PartialEq, Eq` to `PartialEq` due to `f32` fields in `ThemeLayoutContribution`.
- `UiEvent` is unchanged: `ColorPicker` emits hex (`#rrggbb` or `#rrggbbaa`), `Switch` emits `"true"`/`"false"`, and `Slider` emits formatted numbers via `UiEvent::InputChange`.
- All new manifest and draft fields use `#[serde(default)]`.

## Constitution Check
- **Article I (Main-Thread Sanctity):** Control subscriptions only enqueue events via existing `dispatch_plugin_event` background executor path.
- **Article II (Capability Sandboxing):** Theme preview remains gated by `permissions.themes`; manifest validation rejects malformed colors and out-of-range/non-finite layout metrics.
- **Article III (Inspectable & Testable):** `Switch` has `.label(...)` + `.tooltip(...)`, `ColorPicker` sets `.accessibility_label(...)`, and all interactive IDs are namespaced via `self.namespaced_id(...)`.
- **Article IV (Spec-First & Unified Tracking):** Tracked under `specs/012-theme-api-parity-and-color-pickers/` and `tul-plan` `P-35`.
- **Article V (GPUI Invariants):** All new rows inside `ScrollColumn` use `.flex_none()`; `ColorPicker` uses `Anchor::TopRight` to avoid right-dock popover clipping.
- **Article VI (Verification Before Completion):** Sequential `DEVELOPER_DIR=... cargo test`, `--offline` WASM build, and `tul-lint --strict`.
