use serde::{Deserialize, Serialize};
use tul_plugin_sdk::prelude::*;

const KV_DRAFT_KEY: &str = "theme_designer_draft_v1";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
struct DesignerDraft {
    id: String,
    name: String,
    base: String,
    active_tab: String,
    live_preview: bool,
    // Chrome surfaces
    bg_base: String,
    bg_panel: String,
    bg_tab: String,
    bg_tab_active: String,
    bg_header: String,
    bg_header_active: String,
    bg_hover: String,
    bg_elevated: String,
    bg_editor: String,
    bg_console: String,
    // Accents & semantic
    accent: String,
    accent_hover: String,
    border_active_stack: String,
    border: String,
    success: String,
    warning: String,
    danger: String,
    info: String,
    drop_zone: String,
    close_hover: String,
    splitter_grip: String,
    // Text
    text_primary: String,
    text_secondary: String,
    text_muted: String,
    text_header_active: String,
    text_editor: String,
    text_console: String,
    // Bevels
    retro_bevel_enabled: bool,
    retro_bevel_light: String,
    retro_bevel_dark: String,
    // Layout geometry
    tab_height: f32,
    splitter_size: f32,
    radius_panel: f32,
    radius_inner: f32,
    stack_border_width: f32,
    tab_gap: f32,
    // Theme flags
    tab_pill_rounded: bool,
    tab_show_active_bar: bool,
    header_highlight_active: bool,
    // Typography
    font_family: String,
    mono_font_family: String,
    // Editor Chrome (10)
    gutter_bg: String,
    gutter_fg: String,
    gutter_active_fg: String,
    active_line_bg: String,
    selection_bg: String,
    cursor: String,
    matching_bracket_bg: String,
    indent_guide: String,
    inlay_hint_fg: String,
    blame_fg: String,
    // Diff & Diag (7)
    diff_added_bg: String,
    diff_removed_bg: String,
    diff_modified_bg: String,
    diag_error: String,
    diag_warning: String,
    diag_info: String,
    diag_hint: String,
    // Syntax Palette (23)
    syn_comment: String,
    syn_comment_doc: String,
    syn_keyword: String,
    syn_string: String,
    syn_string_escape: String,
    syn_number: String,
    syn_boolean: String,
    syn_constant: String,
    syn_function: String,
    syn_method: String,
    syn_type_name: String,
    syn_type_builtin: String,
    syn_variable: String,
    syn_parameter: String,
    syn_property: String,
    syn_field: String,
    syn_operator: String,
    syn_punctuation: String,
    syn_attribute: String,
    syn_macro_name: String,
    syn_tag: String,
    syn_namespace: String,
    syn_lifetime: String,
}

impl Default for DesignerDraft {
    fn default() -> Self {
        Self::preset_orbit()
    }
}

impl DesignerDraft {
    fn preset_orbit() -> Self {
        Self {
            id: "custom-orbit".into(),
            name: "Custom Orbit".into(),
            base: "orbit".into(),
            active_tab: "tab-chrome".into(),
            live_preview: false,
            bg_base: "#070b14".into(),
            bg_panel: "#111622eb".into(),
            bg_tab: "#151c2b".into(),
            bg_tab_active: "#222b40".into(),
            bg_header: "#0a0e16c8".into(),
            bg_header_active: "#0e1420d8".into(),
            bg_hover: "#ffffff12".into(),
            bg_elevated: "#181f2ef5".into(),
            bg_editor: "#080b12eb".into(),
            bg_console: "#05070cf5".into(),
            accent: "#7c9cff".into(),
            accent_hover: "#a8beff".into(),
            border_active_stack: "#7c9cff40".into(),
            border: "#ffffff14".into(),
            success: "#34d399".into(),
            warning: "#fbbf24".into(),
            danger: "#f87171".into(),
            info: "#60a5fa".into(),
            drop_zone: "#7c9cff2e".into(),
            close_hover: "#ff5a78eb".into(),
            splitter_grip: "#ffffff26".into(),
            text_primary: "#eef2ff".into(),
            text_secondary: "#b4bed2".into(),
            text_muted: "#8b95a8".into(),
            text_header_active: "#ffffff".into(),
            text_editor: "#eef2ff".into(),
            text_console: "#bed2ff".into(),
            retro_bevel_enabled: false,
            retro_bevel_light: "#ffffff".into(),
            retro_bevel_dark: "#404040".into(),
            tab_height: 36.0,
            splitter_size: 6.0,
            radius_panel: 10.0,
            radius_inner: 7.0,
            stack_border_width: 1.0,
            tab_gap: 6.0,
            tab_pill_rounded: true,
            tab_show_active_bar: false,
            header_highlight_active: false,
            font_family: "Inter".into(),
            mono_font_family: "Menlo".into(),
            gutter_bg: "#070a10".into(),
            gutter_fg: "#5b6782".into(),
            gutter_active_fg: "#cbd5e1".into(),
            active_line_bg: "#131a28".into(),
            selection_bg: "#7c9cff44".into(),
            cursor: "#7c9cff".into(),
            matching_bracket_bg: "#7c9cff33".into(),
            indent_guide: "#ffffff14".into(),
            inlay_hint_fg: "#78849e".into(),
            blame_fg: "#64748b".into(),
            diff_added_bg: "#22c55e24".into(),
            diff_removed_bg: "#ef444424".into(),
            diff_modified_bg: "#60a5fa22".into(),
            diag_error: "#f87171".into(),
            diag_warning: "#fbbf24".into(),
            diag_info: "#60a5fa".into(),
            diag_hint: "#34d399".into(),
            syn_comment: "#7886a3".into(),
            syn_comment_doc: "#8fa0bf".into(),
            syn_keyword: "#c792ea".into(),
            syn_string: "#86efac".into(),
            syn_string_escape: "#38bdf8".into(),
            syn_number: "#fb923c".into(),
            syn_boolean: "#f97316".into(),
            syn_constant: "#fbbf24".into(),
            syn_function: "#7aa2f7".into(),
            syn_method: "#5ccfe6".into(),
            syn_type_name: "#2dd4bf".into(),
            syn_type_builtin: "#5eead4".into(),
            syn_variable: "#e6edf7".into(),
            syn_parameter: "#fda4af".into(),
            syn_property: "#a5b4fc".into(),
            syn_field: "#93c5fd".into(),
            syn_operator: "#7dd3fc".into(),
            syn_punctuation: "#8b9bb4".into(),
            syn_attribute: "#fde047".into(),
            syn_macro_name: "#f472b6".into(),
            syn_tag: "#f87171".into(),
            syn_namespace: "#b4befe".into(),
            syn_lifetime: "#fb7185".into(),
        }
    }

    fn preset_tokyo() -> Self {
        let mut d = Self::preset_orbit();
        d.id = "tokyo-night-custom".into();
        d.name = "Tokyo Night Custom".into();
        d.bg_base = "#1a1b26".into();
        d.bg_panel = "#24283b".into();
        d.bg_tab = "#1f2335".into();
        d.bg_tab_active = "#292e42".into();
        d.bg_header = "#1f2335".into();
        d.bg_header_active = "#24283b".into();
        d.bg_elevated = "#292e42".into();
        d.bg_editor = "#1a1b26".into();
        d.bg_console = "#16161e".into();
        d.accent = "#7aa2f7".into();
        d.accent_hover = "#89b4fa".into();
        d.border_active_stack = "#7aa2f7".into();
        d.text_primary = "#c0caf5".into();
        d.text_secondary = "#9aa5ce".into();
        d.text_muted = "#565f89".into();
        d.text_header_active = "#c0caf5".into();
        d.text_editor = "#c0caf5".into();
        d.text_console = "#a9b1d6".into();
        d.border = "#3b4261".into();
        d.gutter_bg = "#16161e".into();
        d.gutter_fg = "#565f89".into();
        d.gutter_active_fg = "#a9b1d6".into();
        d.active_line_bg = "#24283b".into();
        d.selection_bg = "#33467c99".into();
        d.cursor = "#c0caf5".into();
        d.syn_comment = "#565f89".into();
        d.syn_keyword = "#bb9af7".into();
        d.syn_string = "#9ece6a".into();
        d.syn_number = "#ff9e64".into();
        d.syn_function = "#7aa2f7".into();
        d.syn_type_name = "#2ac3de".into();
        d.syn_variable = "#c0caf5".into();
        d.syn_property = "#73daca".into();
        d.syn_operator = "#89ddff".into();
        d.syn_macro_name = "#f7768e".into();
        d
    }

    fn preset_light() -> Self {
        let mut d = Self::preset_orbit();
        d.id = "pro-light-custom".into();
        d.name = "Pro Light Custom".into();
        d.base = "light".into();
        d.bg_base = "#f1f5f9".into();
        d.bg_panel = "#ffffff".into();
        d.bg_tab = "#f8fafc".into();
        d.bg_tab_active = "#ffffff".into();
        d.bg_header = "#ffffff".into();
        d.bg_header_active = "#ffffff".into();
        d.bg_hover = "#0f172a0d".into();
        d.bg_elevated = "#ffffff".into();
        d.bg_editor = "#ffffff".into();
        d.bg_console = "#1e293b".into();
        d.accent = "#2563eb".into();
        d.accent_hover = "#1d4ed8".into();
        d.border_active_stack = "#2563eb".into();
        d.text_primary = "#0f172a".into();
        d.text_secondary = "#475569".into();
        d.text_muted = "#64748b".into();
        d.text_header_active = "#0f172a".into();
        d.text_editor = "#1e293b".into();
        d.text_console = "#e2e8f0".into();
        d.border = "#cbd5e1".into();
        d.success = "#15803d".into();
        d.warning = "#b45309".into();
        d.danger = "#b91c1c".into();
        d.info = "#1d4ed8".into();
        d.tab_height = 44.0;
        d.splitter_size = 8.0;
        d.radius_panel = 14.0;
        d.radius_inner = 10.0;
        d.tab_gap = 2.0;
        d.tab_pill_rounded = false;
        d.tab_show_active_bar = true;
        d.header_highlight_active = false;
        d.gutter_bg = "#f8fafc".into();
        d.gutter_fg = "#94a3b8".into();
        d.gutter_active_fg = "#334155".into();
        d.active_line_bg = "#f1f5f9".into();
        d.selection_bg = "#2563eb2e".into();
        d.cursor = "#2563eb".into();
        d.matching_bracket_bg = "#2563eb26".into();
        d.indent_guide = "#0f172a14".into();
        d.syn_comment = "#64748b".into();
        d.syn_comment_doc = "#475569".into();
        d.syn_keyword = "#7c3aed".into();
        d.syn_string = "#15803d".into();
        d.syn_string_escape = "#0284c7".into();
        d.syn_number = "#c2410c".into();
        d.syn_boolean = "#b45309".into();
        d.syn_constant = "#9a3412".into();
        d.syn_function = "#1d4ed8".into();
        d.syn_method = "#0369a1".into();
        d.syn_type_name = "#0f766e".into();
        d.syn_type_builtin = "#0e7490".into();
        d.syn_variable = "#0f172a".into();
        d.syn_parameter = "#9333ea".into();
        d.syn_property = "#0284c7".into();
        d.syn_field = "#0369a1".into();
        d.syn_operator = "#334155".into();
        d.syn_punctuation = "#64748b".into();
        d.syn_attribute = "#a16207".into();
        d.syn_macro_name = "#be185d".into();
        d.syn_tag = "#b91c1c".into();
        d.syn_namespace = "#4338ca".into();
        d.syn_lifetime = "#be123c".into();
        d
    }

    fn preset_cyber() -> Self {
        let mut d = Self::preset_orbit();
        d.id = "cyber-custom".into();
        d.name = "Phosphor Custom".into();
        d.base = "cyber".into();
        d.bg_base = "#020202".into();
        d.bg_panel = "#080808".into();
        d.bg_tab = "#040404".into();
        d.bg_tab_active = "#141414".into();
        d.bg_header = "#050505".into();
        d.bg_header_active = "#090909".into();
        d.bg_hover = "#f59e0b1f".into();
        d.bg_elevated = "#121212".into();
        d.bg_editor = "#000000".into();
        d.bg_console = "#000000".into();
        d.accent = "#f59e0b".into();
        d.accent_hover = "#fbbf24".into();
        d.border_active_stack = "#f59e0b".into();
        d.border = "#f59e0b4d".into();
        d.text_primary = "#fcd34d".into();
        d.text_secondary = "#d97706".into();
        d.text_muted = "#b45309".into();
        d.text_header_active = "#fcd34d".into();
        d.text_editor = "#facc15".into();
        d.text_console = "#fbbf24".into();
        d.splitter_grip = "#f59e0b66".into();
        d.tab_height = 36.0;
        d.splitter_size = 4.0;
        d.radius_panel = 0.0;
        d.radius_inner = 0.0;
        d.stack_border_width = 1.0;
        d.tab_gap = 2.0;
        d.tab_pill_rounded = false;
        d.tab_show_active_bar = true;
        d.header_highlight_active = false;
        d.font_family = "Menlo".into();
        d.mono_font_family = "Menlo".into();
        d.gutter_bg = "#020202".into();
        d.gutter_fg = "#b4691e".into();
        d.gutter_active_fg = "#fcd34d".into();
        d.active_line_bg = "#1a1204".into();
        d.selection_bg = "#f59e0b44".into();
        d.cursor = "#fbbf24".into();
        d.syn_comment = "#b8732a".into();
        d.syn_comment_doc = "#d48d3b".into();
        d.syn_keyword = "#ff6b35".into();
        d.syn_string = "#4ade80".into();
        d.syn_number = "#c084fc".into();
        d.syn_function = "#38bdf8".into();
        d.syn_type_name = "#2dd4bf".into();
        d.syn_variable = "#fde68a".into();
        d.syn_property = "#facc15".into();
        d.syn_operator = "#fb7185".into();
        d.syn_macro_name = "#e879f9".into();
        d
    }

    fn preset_retro() -> Self {
        let mut d = Self::preset_light();
        d.id = "retro-90s-custom".into();
        d.name = "90's Workstation Custom".into();
        d.base = "retro".into();
        d.bg_base = "#909090".into();
        d.bg_panel = "#c0c0c0".into();
        d.bg_tab = "#b0b0b0".into();
        d.bg_tab_active = "#c0c0c0".into();
        d.bg_header = "#b8b8b8".into();
        d.bg_header_active = "#000080".into();
        d.bg_hover = "#d4d4d4".into();
        d.bg_elevated = "#d0d0d0".into();
        d.bg_editor = "#ffffff".into();
        d.bg_console = "#000000".into();
        d.accent = "#000080".into();
        d.accent_hover = "#0000ff".into();
        d.border_active_stack = "#000080".into();
        d.border = "#404040".into();
        d.text_primary = "#000000".into();
        d.text_secondary = "#222222".into();
        d.text_muted = "#444444".into();
        d.text_header_active = "#ffffff".into();
        d.text_editor = "#000000".into();
        d.text_console = "#00ff00".into();
        d.success = "#006400".into();
        d.warning = "#804000".into();
        d.danger = "#aa0000".into();
        d.info = "#000080".into();
        d.drop_zone = "#00008033".into();
        d.close_hover = "#ff0000".into();
        d.splitter_grip = "#333333aa".into();
        d.retro_bevel_enabled = true;
        d.retro_bevel_light = "#ffffff".into();
        d.retro_bevel_dark = "#404040".into();
        d.tab_height = 32.0;
        d.splitter_size = 8.0;
        d.radius_panel = 0.0;
        d.radius_inner = 0.0;
        d.stack_border_width = 2.0;
        d.tab_gap = 2.0;
        d.tab_pill_rounded = false;
        d.tab_show_active_bar = false;
        d.header_highlight_active = true;
        d.font_family = "Courier New".into();
        d.mono_font_family = "Courier New".into();
        d.gutter_bg = "#e8e8e8".into();
        d.gutter_fg = "#606060".into();
        d.gutter_active_fg = "#000000".into();
        d.active_line_bg = "#e8eef8".into();
        d.selection_bg = "#00008033".into();
        d.cursor = "#000000".into();
        d.syn_comment = "#008000".into();
        d.syn_comment_doc = "#006400".into();
        d.syn_keyword = "#0000b8".into();
        d.syn_string = "#a31515".into();
        d.syn_string_escape = "#800080".into();
        d.syn_number = "#007070".into();
        d.syn_boolean = "#0000ff".into();
        d.syn_constant = "#804000".into();
        d.syn_function = "#5c2d91".into();
        d.syn_method = "#6f2da8".into();
        d.syn_type_name = "#006b6b".into();
        d.syn_type_builtin = "#005080".into();
        d.syn_variable = "#000000".into();
        d.syn_parameter = "#333333".into();
        d.syn_property = "#7a3e00".into();
        d.syn_field = "#5c3317".into();
        d.syn_operator = "#333333".into();
        d.syn_punctuation = "#4d4d4d".into();
        d.syn_attribute = "#805000".into();
        d.syn_macro_name = "#990066".into();
        d.syn_tag = "#800000".into();
        d.syn_namespace = "#3b4c6b".into();
        d.syn_lifetime = "#b00020".into();
        d
    }

    fn to_contribution(&self) -> ThemeContribution {
        ThemeContribution {
            id: self.id.clone(),
            name: self.name.clone(),
            base: self.base.clone(),
            bg_base: Some(self.bg_base.clone()),
            bg_panel: Some(self.bg_panel.clone()),
            bg_tab: Some(self.bg_tab.clone()),
            bg_tab_active: Some(self.bg_tab_active.clone()),
            bg_header: Some(self.bg_header.clone()),
            bg_header_active: Some(self.bg_header_active.clone()),
            bg_hover: Some(self.bg_hover.clone()),
            bg_elevated: Some(self.bg_elevated.clone()),
            bg_editor: Some(self.bg_editor.clone()),
            bg_console: Some(self.bg_console.clone()),
            accent: Some(self.accent.clone()),
            accent_hover: Some(self.accent_hover.clone()),
            border_active_stack: Some(self.border_active_stack.clone()),
            text_primary: Some(self.text_primary.clone()),
            text_secondary: Some(self.text_secondary.clone()),
            text_muted: Some(self.text_muted.clone()),
            text_header_active: Some(self.text_header_active.clone()),
            text_editor: Some(self.text_editor.clone()),
            text_console: Some(self.text_console.clone()),
            border: Some(self.border.clone()),
            success: Some(self.success.clone()),
            warning: Some(self.warning.clone()),
            danger: Some(self.danger.clone()),
            info: Some(self.info.clone()),
            drop_zone: Some(self.drop_zone.clone()),
            close_hover: Some(self.close_hover.clone()),
            splitter_grip: Some(self.splitter_grip.clone()),
            retro_bevel_light: Some(if self.retro_bevel_enabled {
                self.retro_bevel_light.clone()
            } else {
                "none".into()
            }),
            retro_bevel_dark: Some(if self.retro_bevel_enabled {
                self.retro_bevel_dark.clone()
            } else {
                "none".into()
            }),
            layout: Some(ThemeLayoutContribution {
                tab_height: Some(self.tab_height),
                splitter_size: Some(self.splitter_size),
                radius_panel: Some(self.radius_panel),
                radius_inner: Some(self.radius_inner),
                stack_border_width: Some(self.stack_border_width),
                tab_gap: Some(self.tab_gap),
                tab_pill_rounded: Some(self.tab_pill_rounded),
                tab_show_active_bar: Some(self.tab_show_active_bar),
                header_highlight_active: Some(self.header_highlight_active),
                font_family: Some(self.font_family.clone()),
                mono_font_family: Some(self.mono_font_family.clone()),
            }),
            editor: Some(EditorChromeContribution {
                gutter_bg: Some(self.gutter_bg.clone()),
                gutter_fg: Some(self.gutter_fg.clone()),
                gutter_active_fg: Some(self.gutter_active_fg.clone()),
                active_line_bg: Some(self.active_line_bg.clone()),
                selection_bg: Some(self.selection_bg.clone()),
                cursor: Some(self.cursor.clone()),
                matching_bracket_bg: Some(self.matching_bracket_bg.clone()),
                indent_guide: Some(self.indent_guide.clone()),
                inlay_hint_fg: Some(self.inlay_hint_fg.clone()),
                blame_fg: Some(self.blame_fg.clone()),
                diff_added_bg: Some(self.diff_added_bg.clone()),
                diff_removed_bg: Some(self.diff_removed_bg.clone()),
                diff_modified_bg: Some(self.diff_modified_bg.clone()),
                diag_error: Some(self.diag_error.clone()),
                diag_warning: Some(self.diag_warning.clone()),
                diag_info: Some(self.diag_info.clone()),
                diag_hint: Some(self.diag_hint.clone()),
            }),
            syntax: Some(SyntaxPaletteContribution {
                comment: Some(self.syn_comment.clone()),
                comment_doc: Some(self.syn_comment_doc.clone()),
                keyword: Some(self.syn_keyword.clone()),
                string: Some(self.syn_string.clone()),
                string_escape: Some(self.syn_string_escape.clone()),
                number: Some(self.syn_number.clone()),
                boolean: Some(self.syn_boolean.clone()),
                constant: Some(self.syn_constant.clone()),
                function: Some(self.syn_function.clone()),
                method: Some(self.syn_method.clone()),
                type_name: Some(self.syn_type_name.clone()),
                type_builtin: Some(self.syn_type_builtin.clone()),
                variable: Some(self.syn_variable.clone()),
                parameter: Some(self.syn_parameter.clone()),
                property: Some(self.syn_property.clone()),
                field: Some(self.syn_field.clone()),
                operator: Some(self.syn_operator.clone()),
                punctuation: Some(self.syn_punctuation.clone()),
                attribute: Some(self.syn_attribute.clone()),
                macro_name: Some(self.syn_macro_name.clone()),
                tag: Some(self.syn_tag.clone()),
                namespace: Some(self.syn_namespace.clone()),
                lifetime: Some(self.syn_lifetime.clone()),
            }),
        }
    }

    fn field_mut(&mut self, key: &str) -> Option<&mut String> {
        match key {
            "id" => Some(&mut self.id),
            "name" => Some(&mut self.name),
            "base" => Some(&mut self.base),
            "font_family" => Some(&mut self.font_family),
            "mono_font_family" => Some(&mut self.mono_font_family),
            "bg_base" => Some(&mut self.bg_base),
            "bg_panel" => Some(&mut self.bg_panel),
            "bg_tab" => Some(&mut self.bg_tab),
            "bg_tab_active" => Some(&mut self.bg_tab_active),
            "bg_header" => Some(&mut self.bg_header),
            "bg_header_active" => Some(&mut self.bg_header_active),
            "bg_hover" => Some(&mut self.bg_hover),
            "bg_elevated" => Some(&mut self.bg_elevated),
            "bg_editor" => Some(&mut self.bg_editor),
            "bg_console" => Some(&mut self.bg_console),
            "accent" => Some(&mut self.accent),
            "accent_hover" => Some(&mut self.accent_hover),
            "border_active_stack" => Some(&mut self.border_active_stack),
            "border" => Some(&mut self.border),
            "success" => Some(&mut self.success),
            "warning" => Some(&mut self.warning),
            "danger" => Some(&mut self.danger),
            "info" => Some(&mut self.info),
            "drop_zone" => Some(&mut self.drop_zone),
            "close_hover" => Some(&mut self.close_hover),
            "splitter_grip" => Some(&mut self.splitter_grip),
            "text_primary" => Some(&mut self.text_primary),
            "text_secondary" => Some(&mut self.text_secondary),
            "text_muted" => Some(&mut self.text_muted),
            "text_header_active" => Some(&mut self.text_header_active),
            "text_editor" => Some(&mut self.text_editor),
            "text_console" => Some(&mut self.text_console),
            "retro_bevel_light" => Some(&mut self.retro_bevel_light),
            "retro_bevel_dark" => Some(&mut self.retro_bevel_dark),
            "gutter_bg" => Some(&mut self.gutter_bg),
            "gutter_fg" => Some(&mut self.gutter_fg),
            "gutter_active_fg" => Some(&mut self.gutter_active_fg),
            "active_line_bg" => Some(&mut self.active_line_bg),
            "selection_bg" => Some(&mut self.selection_bg),
            "cursor" => Some(&mut self.cursor),
            "matching_bracket_bg" => Some(&mut self.matching_bracket_bg),
            "indent_guide" => Some(&mut self.indent_guide),
            "inlay_hint_fg" => Some(&mut self.inlay_hint_fg),
            "blame_fg" => Some(&mut self.blame_fg),
            "diff_added_bg" => Some(&mut self.diff_added_bg),
            "diff_removed_bg" => Some(&mut self.diff_removed_bg),
            "diff_modified_bg" => Some(&mut self.diff_modified_bg),
            "diag_error" => Some(&mut self.diag_error),
            "diag_warning" => Some(&mut self.diag_warning),
            "diag_info" => Some(&mut self.diag_info),
            "diag_hint" => Some(&mut self.diag_hint),
            "syn_comment" => Some(&mut self.syn_comment),
            "syn_comment_doc" => Some(&mut self.syn_comment_doc),
            "syn_keyword" => Some(&mut self.syn_keyword),
            "syn_string" => Some(&mut self.syn_string),
            "syn_string_escape" => Some(&mut self.syn_string_escape),
            "syn_number" => Some(&mut self.syn_number),
            "syn_boolean" => Some(&mut self.syn_boolean),
            "syn_constant" => Some(&mut self.syn_constant),
            "syn_function" => Some(&mut self.syn_function),
            "syn_method" => Some(&mut self.syn_method),
            "syn_type_name" => Some(&mut self.syn_type_name),
            "syn_type_builtin" => Some(&mut self.syn_type_builtin),
            "syn_variable" => Some(&mut self.syn_variable),
            "syn_parameter" => Some(&mut self.syn_parameter),
            "syn_property" => Some(&mut self.syn_property),
            "syn_field" => Some(&mut self.syn_field),
            "syn_operator" => Some(&mut self.syn_operator),
            "syn_punctuation" => Some(&mut self.syn_punctuation),
            "syn_attribute" => Some(&mut self.syn_attribute),
            "syn_macro_name" => Some(&mut self.syn_macro_name),
            "syn_tag" => Some(&mut self.syn_tag),
            "syn_namespace" => Some(&mut self.syn_namespace),
            "syn_lifetime" => Some(&mut self.syn_lifetime),
            _ => None,
        }
    }

    fn export_json(&self) -> String {
        serde_json::to_string_pretty(&self.to_contribution()).unwrap_or_default()
    }

    fn export_toml(&self) -> String {
        let bevel_l = if self.retro_bevel_enabled {
            self.retro_bevel_light.as_str()
        } else {
            "none"
        };
        let bevel_d = if self.retro_bevel_enabled {
            self.retro_bevel_dark.as_str()
        } else {
            "none"
        };
        format!(
            r#"[[themes]]
id = "{id}"
name = "{name}"
base = "{base}"
bg_base = "{bg_base}"
bg_panel = "{bg_panel}"
bg_tab = "{bg_tab}"
bg_tab_active = "{bg_tab_active}"
bg_header = "{bg_header}"
bg_header_active = "{bg_header_active}"
bg_hover = "{bg_hover}"
bg_elevated = "{bg_elevated}"
bg_editor = "{bg_editor}"
bg_console = "{bg_console}"
accent = "{accent}"
accent_hover = "{accent_hover}"
border_active_stack = "{border_active_stack}"
border = "{border}"
text_primary = "{text_primary}"
text_secondary = "{text_secondary}"
text_muted = "{text_muted}"
text_header_active = "{text_header_active}"
text_editor = "{text_editor}"
text_console = "{text_console}"
success = "{success}"
warning = "{warning}"
danger = "{danger}"
info = "{info}"
drop_zone = "{drop_zone}"
close_hover = "{close_hover}"
splitter_grip = "{splitter_grip}"
retro_bevel_light = "{bevel_l}"
retro_bevel_dark = "{bevel_d}"

[themes.layout]
tab_height = {tab_height:.1}
splitter_size = {splitter_size:.1}
radius_panel = {radius_panel:.1}
radius_inner = {radius_inner:.1}
stack_border_width = {stack_border_width:.1}
tab_gap = {tab_gap:.1}
tab_pill_rounded = {tab_pill_rounded}
tab_show_active_bar = {tab_show_active_bar}
header_highlight_active = {header_highlight_active}
font_family = "{font_family}"
mono_font_family = "{mono_font_family}"

[themes.editor]
gutter_bg = "{gutter_bg}"
gutter_fg = "{gutter_fg}"
gutter_active_fg = "{gutter_active_fg}"
active_line_bg = "{active_line_bg}"
selection_bg = "{selection_bg}"
cursor = "{cursor}"
matching_bracket_bg = "{matching_bracket_bg}"
indent_guide = "{indent_guide}"
inlay_hint_fg = "{inlay_hint_fg}"
blame_fg = "{blame_fg}"
diff_added_bg = "{diff_added_bg}"
diff_removed_bg = "{diff_removed_bg}"
diff_modified_bg = "{diff_modified_bg}"
diag_error = "{diag_error}"
diag_warning = "{diag_warning}"
diag_info = "{diag_info}"
diag_hint = "{diag_hint}"

[themes.syntax]
comment = "{syn_comment}"
comment_doc = "{syn_comment_doc}"
keyword = "{syn_keyword}"
string = "{syn_string}"
string_escape = "{syn_string_escape}"
number = "{syn_number}"
boolean = "{syn_boolean}"
constant = "{syn_constant}"
function = "{syn_function}"
method = "{syn_method}"
type_name = "{syn_type_name}"
type_builtin = "{syn_type_builtin}"
variable = "{syn_variable}"
parameter = "{syn_parameter}"
property = "{syn_property}"
field = "{syn_field}"
operator = "{syn_operator}"
punctuation = "{syn_punctuation}"
attribute = "{syn_attribute}"
macro_name = "{syn_macro_name}"
tag = "{syn_tag}"
namespace = "{syn_namespace}"
lifetime = "{syn_lifetime}"
"#,
            id = self.id,
            name = self.name,
            base = self.base,
            bg_base = self.bg_base,
            bg_panel = self.bg_panel,
            bg_tab = self.bg_tab,
            bg_tab_active = self.bg_tab_active,
            bg_header = self.bg_header,
            bg_header_active = self.bg_header_active,
            bg_hover = self.bg_hover,
            bg_elevated = self.bg_elevated,
            bg_editor = self.bg_editor,
            bg_console = self.bg_console,
            accent = self.accent,
            accent_hover = self.accent_hover,
            border_active_stack = self.border_active_stack,
            border = self.border,
            text_primary = self.text_primary,
            text_secondary = self.text_secondary,
            text_muted = self.text_muted,
            text_header_active = self.text_header_active,
            text_editor = self.text_editor,
            text_console = self.text_console,
            success = self.success,
            warning = self.warning,
            danger = self.danger,
            info = self.info,
            drop_zone = self.drop_zone,
            close_hover = self.close_hover,
            splitter_grip = self.splitter_grip,
            tab_height = self.tab_height,
            splitter_size = self.splitter_size,
            radius_panel = self.radius_panel,
            radius_inner = self.radius_inner,
            stack_border_width = self.stack_border_width,
            tab_gap = self.tab_gap,
            tab_pill_rounded = self.tab_pill_rounded,
            tab_show_active_bar = self.tab_show_active_bar,
            header_highlight_active = self.header_highlight_active,
            font_family = self.font_family,
            mono_font_family = self.mono_font_family,
            gutter_bg = self.gutter_bg,
            gutter_fg = self.gutter_fg,
            gutter_active_fg = self.gutter_active_fg,
            active_line_bg = self.active_line_bg,
            selection_bg = self.selection_bg,
            cursor = self.cursor,
            matching_bracket_bg = self.matching_bracket_bg,
            indent_guide = self.indent_guide,
            inlay_hint_fg = self.inlay_hint_fg,
            blame_fg = self.blame_fg,
            diff_added_bg = self.diff_added_bg,
            diff_removed_bg = self.diff_removed_bg,
            diff_modified_bg = self.diff_modified_bg,
            diag_error = self.diag_error,
            diag_warning = self.diag_warning,
            diag_info = self.diag_info,
            diag_hint = self.diag_hint,
            syn_comment = self.syn_comment,
            syn_comment_doc = self.syn_comment_doc,
            syn_keyword = self.syn_keyword,
            syn_string = self.syn_string,
            syn_string_escape = self.syn_string_escape,
            syn_number = self.syn_number,
            syn_boolean = self.syn_boolean,
            syn_constant = self.syn_constant,
            syn_function = self.syn_function,
            syn_method = self.syn_method,
            syn_type_name = self.syn_type_name,
            syn_type_builtin = self.syn_type_builtin,
            syn_variable = self.syn_variable,
            syn_parameter = self.syn_parameter,
            syn_property = self.syn_property,
            syn_field = self.syn_field,
            syn_operator = self.syn_operator,
            syn_punctuation = self.syn_punctuation,
            syn_attribute = self.syn_attribute,
            syn_macro_name = self.syn_macro_name,
            syn_tag = self.syn_tag,
            syn_namespace = self.syn_namespace,
            syn_lifetime = self.syn_lifetime,
        )
    }

    fn codegen_rust(&self) -> String {
        let fn_name = sanitize_ident(&self.id);
        let rgba_lit =
            |hex: &str| format!("rgba(0x{:08x}).into()", hex_to_u32_rgba(hex).unwrap_or(0x000000ff));
        let base_enum = match self.base.trim().to_ascii_lowercase().as_str() {
            "executive" => "Executive",
            "nordic" => "Nordic",
            "cyber" => "Cyber",
            "light" => "Light",
            "retro" => "Retro",
            _ => "Orbit",
        };
        let bevel_light = if self.retro_bevel_enabled {
            format!("Some({})", rgba_lit(&self.retro_bevel_light))
        } else {
            "None".to_string()
        };
        let bevel_dark = if self.retro_bevel_enabled {
            format!("Some({})", rgba_lit(&self.retro_bevel_dark))
        } else {
            "None".to_string()
        };
        format!(
            r#"// Generated by Theme Designer (theme-designer-rs)
use gpui_kit::rgba;
use tul_gpui::{{EditorChromeTheme, SyntaxPalette, Theme, ThemeId}};

pub fn {fn_name}_theme() -> Theme {{
    let mut theme = Theme::from_id(ThemeId::{base_enum});
    theme.bg_base = {bg_base};
    theme.bg_panel = {bg_panel};
    theme.bg_tab = {bg_tab};
    theme.bg_tab_active = {bg_tab_active};
    theme.bg_header = {bg_header};
    theme.bg_header_active = {bg_header_active};
    theme.bg_hover = {bg_hover};
    theme.bg_elevated = {bg_elevated};
    theme.bg_editor = {bg_editor};
    theme.bg_console = {bg_console};
    theme.accent = {accent};
    theme.accent_hover = {accent_hover};
    theme.border_active_stack = {border_active};
    theme.border = {border};
    theme.text_primary = {text_primary};
    theme.text_secondary = {text_secondary};
    theme.text_muted = {text_muted};
    theme.text_header_active = {text_header_active};
    theme.text_editor = {text_editor};
    theme.text_console = {text_console};
    theme.success = {success};
    theme.warning = {warning};
    theme.danger = {danger};
    theme.info = {info};
    theme.drop_zone = {drop_zone};
    theme.close_hover = {close_hover};
    theme.splitter_grip = {splitter_grip};
    theme.retro_bevel_light = {bevel_light};
    theme.retro_bevel_dark = {bevel_dark};
    theme.tab_height = {tab_height:.1};
    theme.splitter_size = {splitter_size:.1};
    theme.radius_panel = {radius_panel:.1};
    theme.radius_inner = {radius_inner:.1};
    theme.stack_border_width = {stack_border_width:.1};
    theme.tab_gap = {tab_gap:.1};
    theme.tab_pill_rounded = {tab_pill_rounded};
    theme.tab_show_active_bar = {tab_show_active_bar};
    theme.header_highlight_active = {header_highlight_active};
    theme.font_family = "{font_family}".into();
    theme.mono_font_family = "{mono_font_family}".into();
    theme.editor_chrome = EditorChromeTheme {{
        gutter_bg: {gutter_bg},
        gutter_fg: {gutter_fg},
        gutter_active_fg: {gutter_active_fg},
        active_line_bg: {active_line_bg},
        selection_bg: {selection_bg},
        cursor: {cursor},
        matching_bracket_bg: {matching_bracket_bg},
        indent_guide: {indent_guide},
        inlay_hint_fg: {inlay_hint_fg},
        blame_fg: {blame_fg},
        diff_added_bg: {diff_added_bg},
        diff_removed_bg: {diff_removed_bg},
        diff_modified_bg: {diff_modified_bg},
        diag_error: {diag_error},
        diag_warning: {diag_warning},
        diag_info: {diag_info},
        diag_hint: {diag_hint},
    }};
    theme.syntax = SyntaxPalette {{
        comment: {syn_comment},
        comment_doc: {syn_comment_doc},
        keyword: {syn_keyword},
        string: {syn_string},
        string_escape: {syn_string_escape},
        number: {syn_number},
        boolean: {syn_boolean},
        constant: {syn_constant},
        function: {syn_function},
        method: {syn_method},
        type_name: {syn_type_name},
        type_builtin: {syn_type_builtin},
        variable: {syn_variable},
        parameter: {syn_parameter},
        property: {syn_property},
        field: {syn_field},
        operator: {syn_operator},
        punctuation: {syn_punctuation},
        attribute: {syn_attribute},
        macro_name: {syn_macro_name},
        tag: {syn_tag},
        namespace: {syn_namespace},
        lifetime: {syn_lifetime},
    }};
    theme
}}
"#,
            bg_base = rgba_lit(&self.bg_base),
            bg_panel = rgba_lit(&self.bg_panel),
            bg_tab = rgba_lit(&self.bg_tab),
            bg_tab_active = rgba_lit(&self.bg_tab_active),
            bg_header = rgba_lit(&self.bg_header),
            bg_header_active = rgba_lit(&self.bg_header_active),
            bg_hover = rgba_lit(&self.bg_hover),
            bg_elevated = rgba_lit(&self.bg_elevated),
            bg_editor = rgba_lit(&self.bg_editor),
            bg_console = rgba_lit(&self.bg_console),
            accent = rgba_lit(&self.accent),
            accent_hover = rgba_lit(&self.accent_hover),
            border_active = rgba_lit(&self.border_active_stack),
            border = rgba_lit(&self.border),
            text_primary = rgba_lit(&self.text_primary),
            text_secondary = rgba_lit(&self.text_secondary),
            text_muted = rgba_lit(&self.text_muted),
            text_header_active = rgba_lit(&self.text_header_active),
            text_editor = rgba_lit(&self.text_editor),
            text_console = rgba_lit(&self.text_console),
            success = rgba_lit(&self.success),
            warning = rgba_lit(&self.warning),
            danger = rgba_lit(&self.danger),
            info = rgba_lit(&self.info),
            drop_zone = rgba_lit(&self.drop_zone),
            close_hover = rgba_lit(&self.close_hover),
            splitter_grip = rgba_lit(&self.splitter_grip),
            tab_height = self.tab_height,
            splitter_size = self.splitter_size,
            radius_panel = self.radius_panel,
            radius_inner = self.radius_inner,
            stack_border_width = self.stack_border_width,
            tab_gap = self.tab_gap,
            tab_pill_rounded = self.tab_pill_rounded,
            tab_show_active_bar = self.tab_show_active_bar,
            header_highlight_active = self.header_highlight_active,
            font_family = self.font_family,
            mono_font_family = self.mono_font_family,
            gutter_bg = rgba_lit(&self.gutter_bg),
            gutter_fg = rgba_lit(&self.gutter_fg),
            gutter_active_fg = rgba_lit(&self.gutter_active_fg),
            active_line_bg = rgba_lit(&self.active_line_bg),
            selection_bg = rgba_lit(&self.selection_bg),
            cursor = rgba_lit(&self.cursor),
            matching_bracket_bg = rgba_lit(&self.matching_bracket_bg),
            indent_guide = rgba_lit(&self.indent_guide),
            inlay_hint_fg = rgba_lit(&self.inlay_hint_fg),
            blame_fg = rgba_lit(&self.blame_fg),
            diff_added_bg = rgba_lit(&self.diff_added_bg),
            diff_removed_bg = rgba_lit(&self.diff_removed_bg),
            diff_modified_bg = rgba_lit(&self.diff_modified_bg),
            diag_error = rgba_lit(&self.diag_error),
            diag_warning = rgba_lit(&self.diag_warning),
            diag_info = rgba_lit(&self.diag_info),
            diag_hint = rgba_lit(&self.diag_hint),
            syn_comment = rgba_lit(&self.syn_comment),
            syn_comment_doc = rgba_lit(&self.syn_comment_doc),
            syn_keyword = rgba_lit(&self.syn_keyword),
            syn_string = rgba_lit(&self.syn_string),
            syn_string_escape = rgba_lit(&self.syn_string_escape),
            syn_number = rgba_lit(&self.syn_number),
            syn_boolean = rgba_lit(&self.syn_boolean),
            syn_constant = rgba_lit(&self.syn_constant),
            syn_function = rgba_lit(&self.syn_function),
            syn_method = rgba_lit(&self.syn_method),
            syn_type_name = rgba_lit(&self.syn_type_name),
            syn_type_builtin = rgba_lit(&self.syn_type_builtin),
            syn_variable = rgba_lit(&self.syn_variable),
            syn_parameter = rgba_lit(&self.syn_parameter),
            syn_property = rgba_lit(&self.syn_property),
            syn_field = rgba_lit(&self.syn_field),
            syn_operator = rgba_lit(&self.syn_operator),
            syn_punctuation = rgba_lit(&self.syn_punctuation),
            syn_attribute = rgba_lit(&self.syn_attribute),
            syn_macro_name = rgba_lit(&self.syn_macro_name),
            syn_tag = rgba_lit(&self.syn_tag),
            syn_namespace = rgba_lit(&self.syn_namespace),
            syn_lifetime = rgba_lit(&self.syn_lifetime),
        )
    }
}

fn sanitize_ident(raw: &str) -> String {
    let mut out = String::new();
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches('_');
    if trimmed.is_empty() {
        "custom_theme".to_string()
    } else if trimmed.as_bytes()[0].is_ascii_digit() {
        format!("theme_{trimmed}")
    } else {
        trimmed.to_string()
    }
}

fn hex_to_u32_rgba(raw: &str) -> Option<u32> {
    let hex = raw.trim().strip_prefix('#').unwrap_or(raw.trim());
    match hex.len() {
        6 => u32::from_str_radix(hex, 16).ok().map(|v| (v << 8) | 0xff),
        8 => u32::from_str_radix(hex, 16).ok(),
        _ => None,
    }
}

fn is_valid_hex(raw: &str) -> bool {
    hex_to_u32_rgba(raw).is_some()
}

fn relative_luminance(rgba: u32) -> f64 {
    let chan = |shift: u32| -> f64 {
        let srgb = ((rgba >> shift) & 0xff) as f64 / 255.0;
        if srgb <= 0.03928 {
            srgb / 12.92
        } else {
            ((srgb + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * chan(24) + 0.7152 * chan(16) + 0.0722 * chan(8)
}

pub fn wcag_contrast_ratio(fg_hex: &str, bg_hex: &str) -> Option<f64> {
    let fg = hex_to_u32_rgba(fg_hex)?;
    let bg = hex_to_u32_rgba(bg_hex)?;
    let l1 = relative_luminance(fg);
    let l2 = relative_luminance(bg);
    let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    Some((hi + 0.05) / (lo + 0.05))
}

fn token_row(key: &str, label: &str, value: &str, pair_bg: Option<&str>) -> UiNode {
    let valid = is_valid_hex(value);
    let mut header_children = vec![
        txt(label, false, true, false),
        UiNode::Badge {
            text: if valid {
                value.to_string()
            } else {
                "INVALID".to_string()
            },
            tone: if valid { Tone::Neutral } else { Tone::Danger },
        },
    ];
    if let Some(bg) = pair_bg
        && let Some(cr) = wcag_contrast_ratio(value, bg)
    {
        let (lbl, tone) = if cr >= 7.0 {
            (format!("AAA {cr:.1}:1"), Tone::Success)
        } else if cr >= 4.5 {
            (format!("AA {cr:.1}:1"), Tone::Accent)
        } else {
            (format!("Low {cr:.1}:1"), Tone::Warning)
        };
        header_children.push(UiNode::Badge { text: lbl, tone });
    }
    UiNode::Column {
        gap: Some(3.0),
        pad: None,
        children: vec![
            UiNode::Row {
                gap: Some(6.0),
                pad: None,
                justify: Some("between".into()),
                children: header_children,
            },
            UiNode::Row {
                gap: Some(6.0),
                pad: None,
                justify: None,
                children: vec![
                    UiNode::ColorPicker {
                        id: format!("pick-{key}"),
                        value: value.to_string(),
                        label: None,
                        tooltip: Some(format!("Pick color for {label}")),
                    },
                    UiNode::inline_input(
                        format!("tok-{key}"),
                        value.to_string(),
                        "#RRGGBB or #RRGGBBAA",
                    ),
                ],
            },
        ],
    }
}

fn text_field_row(key: &str, label: &str, value: &str, placeholder: &str) -> UiNode {
    UiNode::Column {
        gap: Some(3.0),
        pad: None,
        children: vec![
            txt(label, false, true, false),
            UiNode::inline_input(format!("tok-{key}"), value.to_string(), placeholder),
        ],
    }
}

#[derive(Default)]
pub struct ThemeDesignerPlugin {
    draft: DesignerDraft,
    status: String,
}

impl ThemeDesignerPlugin {
    fn save(&self) {
        let _ = host::kv::set_json(KV_DRAFT_KEY, &self.draft);
    }

    fn push_preview_if_enabled(&mut self) {
        if self.draft.live_preview {
            let _ = host::theme::preview(&self.draft.to_contribution());
        }
    }

    fn load_preset(&mut self, next: DesignerDraft, label: &str) {
        let tab = self.draft.active_tab.clone();
        let lp = self.draft.live_preview;
        self.draft = next;
        self.draft.active_tab = tab;
        self.draft.live_preview = lp;
        self.save();
        self.push_preview_if_enabled();
        self.status = format!("Loaded {label} preset.");
    }
}

impl Plugin for ThemeDesignerPlugin {
    fn init(&mut self) {
        self.draft = host::kv::get_json(KV_DRAFT_KEY).unwrap_or_default();
        self.status = "Loaded Theme Designer.".to_string();
    }

    fn on_command(&mut self, command: &str) -> bool {
        if command == "theme_designer.open" {
            let _ = host::toast_info("Theme Designer ready (Tools / Right Dock).");
            return true;
        }
        false
    }

    fn render(&self, _panel_id: &str) -> UiNode {
        let d = &self.draft;
        let tabs = segmented(
            "designer-tabs",
            &[
                ("tab-chrome", "Chrome"),
                ("tab-layout", "Layout"),
                ("tab-editor", "Editor"),
                ("tab-syntax", "Syntax"),
                ("tab-export", "Export"),
            ],
            d.active_tab.clone(),
        );

        let body_children: Vec<UiNode> = match d.active_tab.as_str() {
            "tab-chrome" => vec![
                UiNode::Row {
                    gap: Some(4.0),
                    pad: None,
                    justify: None,
                    children: vec![
                        UiNode::button("preset-orbit", "Orbit").with_tooltip("Load Orbit dark preset"),
                        UiNode::button("preset-tokyo", "Tokyo").with_tooltip("Load Tokyo Night preset"),
                        UiNode::button("preset-light", "Light").with_tooltip("Load Pro Light preset"),
                        UiNode::button("preset-cyber", "Cyber").with_tooltip("Load Phosphor Cyber preset"),
                        UiNode::button("preset-retro", "Retro").with_tooltip("Load 90's Workstation preset"),
                    ],
                },
                UiNode::section(
                    "SURFACES",
                    vec![
                        token_row("bg_base", "Background Base", &d.bg_base, None),
                        token_row("bg_panel", "Panel Background", &d.bg_panel, None),
                        token_row("bg_tab", "Tab Background", &d.bg_tab, None),
                        token_row("bg_tab_active", "Active Tab", &d.bg_tab_active, None),
                        token_row("bg_header", "Header Background", &d.bg_header, None),
                        token_row("bg_header_active", "Active Header BG", &d.bg_header_active, None),
                        token_row("bg_hover", "Hover Surface", &d.bg_hover, None),
                        token_row("bg_elevated", "Elevated Surface", &d.bg_elevated, None),
                        token_row("bg_editor", "Editor Background", &d.bg_editor, None),
                    ],
                ),
                UiNode::section(
                    "TEXT & BORDERS",
                    vec![
                        token_row("text_primary", "Primary Text", &d.text_primary, Some(&d.bg_panel)),
                        token_row("text_secondary", "Secondary Text", &d.text_secondary, Some(&d.bg_panel)),
                        token_row("text_muted", "Muted Text", &d.text_muted, Some(&d.bg_panel)),
                        token_row("text_header_active", "Active Header Text", &d.text_header_active, Some(&d.bg_header_active)),
                        token_row("text_editor", "Editor Foreground", &d.text_editor, Some(&d.bg_editor)),
                        token_row("border", "Border", &d.border, None),
                        token_row("border_active_stack", "Active Stack Border", &d.border_active_stack, None),
                    ],
                ),
                UiNode::section(
                    "ACCENTS & SEMANTIC",
                    vec![
                        token_row("accent", "Accent", &d.accent, Some(&d.bg_panel)),
                        token_row("accent_hover", "Accent Hover", &d.accent_hover, Some(&d.bg_panel)),
                        token_row("success", "Success", &d.success, Some(&d.bg_panel)),
                        token_row("warning", "Warning", &d.warning, Some(&d.bg_panel)),
                        token_row("danger", "Danger", &d.danger, Some(&d.bg_panel)),
                        token_row("info", "Info", &d.info, Some(&d.bg_panel)),
                        token_row("drop_zone", "Drop Zone", &d.drop_zone, None),
                        token_row("close_hover", "Tab Close Hover", &d.close_hover, None),
                    ],
                ),
                UiNode::section(
                    "CONSOLE & SPLITTER",
                    vec![
                        token_row("bg_console", "Console Background", &d.bg_console, None),
                        token_row("text_console", "Console Text", &d.text_console, Some(&d.bg_console)),
                        token_row("splitter_grip", "Splitter Grip", &d.splitter_grip, None),
                    ],
                ),
            ],
            "tab-layout" => {
                let mut flag_children = vec![
                    UiNode::switch("flag-tab_pill_rounded", "Rounded Pill Tabs", d.tab_pill_rounded),
                    UiNode::switch("flag-tab_show_active_bar", "Show Active Tab Bar", d.tab_show_active_bar),
                    UiNode::switch("flag-header_highlight_active", "Highlight Active Header", d.header_highlight_active),
                    UiNode::switch("flag-retro_bevel_enabled", "Retro 3D Bevels", d.retro_bevel_enabled),
                ];
                if d.retro_bevel_enabled {
                    flag_children.push(token_row("retro_bevel_light", "Bevel Light", &d.retro_bevel_light, None));
                    flag_children.push(token_row("retro_bevel_dark", "Bevel Dark", &d.retro_bevel_dark, None));
                }
                vec![
                    UiNode::section(
                        "GEOMETRY",
                        vec![
                            UiNode::slider("num-tab_height", d.tab_height, 20.0, 72.0, Some(1.0), Some("Tab Height"), Some("px")),
                            UiNode::slider("num-splitter_size", d.splitter_size, 1.0, 20.0, Some(1.0), Some("Splitter Size"), Some("px")),
                            UiNode::slider("num-radius_panel", d.radius_panel, 0.0, 32.0, Some(1.0), Some("Panel Radius"), Some("px")),
                            UiNode::slider("num-radius_inner", d.radius_inner, 0.0, 28.0, Some(1.0), Some("Inner Radius"), Some("px")),
                            UiNode::slider("num-stack_border_width", d.stack_border_width, 0.0, 6.0, Some(0.5), Some("Stack Border Width"), Some("px")),
                            UiNode::slider("num-tab_gap", d.tab_gap, 0.0, 24.0, Some(1.0), Some("Tab Gap"), Some("px")),
                        ],
                    ),
                    UiNode::section("THEME FLAGS", flag_children),
                    UiNode::section(
                        "TYPOGRAPHY",
                        vec![
                            text_field_row("font_family", "UI Font Family", &d.font_family, "Inter"),
                            text_field_row("mono_font_family", "Mono Font Family", &d.mono_font_family, "Menlo"),
                        ],
                    ),
                ]
            }
            "tab-editor" => vec![
                UiNode::section(
                    "EDITOR CHROME",
                    vec![
                        token_row("gutter_bg", "Gutter Background", &d.gutter_bg, None),
                        token_row("gutter_fg", "Gutter Line Numbers", &d.gutter_fg, Some(&d.gutter_bg)),
                        token_row("gutter_active_fg", "Active Line Number", &d.gutter_active_fg, Some(&d.gutter_bg)),
                        token_row("active_line_bg", "Active Line Tint", &d.active_line_bg, None),
                        token_row("selection_bg", "Selection Highlight", &d.selection_bg, None),
                        token_row("cursor", "Caret / Cursor", &d.cursor, Some(&d.bg_editor)),
                        token_row("matching_bracket_bg", "Matching Bracket BG", &d.matching_bracket_bg, None),
                        token_row("indent_guide", "Indent Guide", &d.indent_guide, None),
                        token_row("inlay_hint_fg", "Inlay Hints", &d.inlay_hint_fg, Some(&d.bg_editor)),
                        token_row("blame_fg", "Inline Blame", &d.blame_fg, Some(&d.bg_editor)),
                    ],
                ),
                UiNode::section(
                    "DIFF & DIAGNOSTICS",
                    vec![
                        token_row("diff_added_bg", "Diff Added BG", &d.diff_added_bg, None),
                        token_row("diff_removed_bg", "Diff Removed BG", &d.diff_removed_bg, None),
                        token_row("diff_modified_bg", "Diff Modified BG", &d.diff_modified_bg, None),
                        token_row("diag_error", "Diagnostic Error", &d.diag_error, Some(&d.bg_editor)),
                        token_row("diag_warning", "Diagnostic Warning", &d.diag_warning, Some(&d.bg_editor)),
                        token_row("diag_info", "Diagnostic Info", &d.diag_info, Some(&d.bg_editor)),
                        token_row("diag_hint", "Diagnostic Hint", &d.diag_hint, Some(&d.bg_editor)),
                    ],
                ),
            ],
            "tab-syntax" => vec![
                UiNode::section(
                    "CORE TOKENS",
                    vec![
                        token_row("syn_comment", "Comment", &d.syn_comment, Some(&d.bg_editor)),
                        token_row("syn_keyword", "Keyword", &d.syn_keyword, Some(&d.bg_editor)),
                        token_row("syn_string", "String", &d.syn_string, Some(&d.bg_editor)),
                        token_row("syn_number", "Number", &d.syn_number, Some(&d.bg_editor)),
                        token_row("syn_function", "Function", &d.syn_function, Some(&d.bg_editor)),
                        token_row("syn_type_name", "Type", &d.syn_type_name, Some(&d.bg_editor)),
                        token_row("syn_variable", "Variable", &d.syn_variable, Some(&d.bg_editor)),
                        token_row("syn_property", "Property", &d.syn_property, Some(&d.bg_editor)),
                        token_row("syn_operator", "Operator", &d.syn_operator, Some(&d.bg_editor)),
                        token_row("syn_macro_name", "Macro", &d.syn_macro_name, Some(&d.bg_editor)),
                    ],
                ),
                UiNode::section(
                    "EXTENDED TOKENS",
                    vec![
                        token_row("syn_comment_doc", "Doc Comment", &d.syn_comment_doc, Some(&d.bg_editor)),
                        token_row("syn_string_escape", "String Escape", &d.syn_string_escape, Some(&d.bg_editor)),
                        token_row("syn_boolean", "Boolean", &d.syn_boolean, Some(&d.bg_editor)),
                        token_row("syn_constant", "Constant", &d.syn_constant, Some(&d.bg_editor)),
                        token_row("syn_method", "Method", &d.syn_method, Some(&d.bg_editor)),
                        token_row("syn_type_builtin", "Builtin Type", &d.syn_type_builtin, Some(&d.bg_editor)),
                        token_row("syn_parameter", "Parameter", &d.syn_parameter, Some(&d.bg_editor)),
                        token_row("syn_field", "Field", &d.syn_field, Some(&d.bg_editor)),
                        token_row("syn_punctuation", "Punctuation", &d.syn_punctuation, Some(&d.bg_editor)),
                        token_row("syn_attribute", "Attribute", &d.syn_attribute, Some(&d.bg_editor)),
                        token_row("syn_tag", "Tag", &d.syn_tag, Some(&d.bg_editor)),
                        token_row("syn_namespace", "Namespace", &d.syn_namespace, Some(&d.bg_editor)),
                        token_row("syn_lifetime", "Lifetime", &d.syn_lifetime, Some(&d.bg_editor)),
                    ],
                ),
            ],
            _ => {
                let json = d.export_json();
                let toml_snippet = d.export_toml();
                let rust_code = d.codegen_rust();
                let base_selector = segmented(
                    "base-theme",
                    &[
                        ("base-orbit", "Orbit"),
                        ("base-executive", "Exec"),
                        ("base-nordic", "Nord"),
                        ("base-cyber", "Cyber"),
                        ("base-light", "Light"),
                        ("base-retro", "Retro"),
                    ],
                    format!("base-{}", d.base.to_ascii_lowercase()),
                );
                vec![
                    text_field_row("id", "Theme ID", &d.id, "theme-slug"),
                    text_field_row("name", "Display Name", &d.name, "Display Name"),
                    txt("Base Theme", false, true, false),
                    base_selector,
                    UiNode::Row {
                        gap: Some(6.0),
                        pad: None,
                        justify: None,
                        children: vec![
                            UiNode::primary_button("copy-json", "Copy JSON")
                                .with_tooltip("Copy ThemeContribution JSON"),
                            UiNode::button("copy-toml", "Copy TOML")
                                .with_tooltip("Copy plugin.toml [[themes]] snippet"),
                            UiNode::button("copy-rust", "Copy Rust")
                                .with_tooltip("Copy generated tul_gpui::Theme Rust initializer"),
                        ],
                    },
                    UiNode::code_block("export-toml", toml_snippet, "toml"),
                    UiNode::code_block("export-json", json, "json"),
                    UiNode::code_block("export-rust", rust_code, "rust"),
                ]
            }
        };

        UiNode::Column {
            gap: Some(0.0),
            pad: Some(0.0),
            children: vec![
                UiNode::Toolbar {
                    children: vec![
                        UiNode::Row {
                            gap: Some(6.0),
                            pad: None,
                            justify: None,
                            children: vec![
                                txt("Theme Designer", false, true, false),
                                UiNode::Badge {
                                    text: if d.live_preview { "LIVE" } else { "DRAFT" }.into(),
                                    tone: if d.live_preview {
                                        Tone::Accent
                                    } else {
                                        Tone::Neutral
                                    },
                                },
                            ],
                        },
                        UiNode::Row {
                            gap: Some(6.0),
                            pad: None,
                            justify: None,
                            children: vec![
                                UiNode::Button {
                                    id: "toggle-live-preview".into(),
                                    label: if d.live_preview {
                                        "Preview: ON"
                                    } else {
                                        "Preview"
                                    }
                                    .into(),
                                    primary: d.live_preview,
                                    disabled: false,
                                    tone: if d.live_preview {
                                        Tone::Accent
                                    } else {
                                        Tone::Neutral
                                    },
                                    tooltip: Some(
                                        "Toggle temporary live theme preview across TulStudio"
                                            .into(),
                                    ),
                                },
                                UiNode::button("revert-preview", "Revert").with_tooltip(
                                    "Clear temporary preview and restore saved theme",
                                ),
                            ],
                        },
                    ],
                },
                UiNode::Column {
                    gap: Some(6.0),
                    pad: Some(8.0),
                    children: vec![tabs],
                },
                UiNode::ScrollColumn {
                    id: "designer-body".into(),
                    gap: Some(8.0),
                    pad: Some(10.0),
                    children: body_children,
                },
                UiNode::Column {
                    gap: None,
                    pad: Some(6.0),
                    children: vec![txt(&self.status, true, false, false)],
                },
            ],
        }
    }

    fn on_event(&mut self, event: UiEvent) -> bool {
        match event {
            UiEvent::Click { id } => match id.as_str() {
                "tab-chrome" | "tab-layout" | "tab-editor" | "tab-syntax" | "tab-export" => {
                    self.draft.active_tab = id;
                    self.save();
                    true
                }
                "preset-orbit" => {
                    self.load_preset(DesignerDraft::preset_orbit(), "Orbit");
                    true
                }
                "preset-tokyo" => {
                    self.load_preset(DesignerDraft::preset_tokyo(), "Tokyo Night");
                    true
                }
                "preset-light" => {
                    self.load_preset(DesignerDraft::preset_light(), "Pro Light");
                    true
                }
                "preset-cyber" => {
                    self.load_preset(DesignerDraft::preset_cyber(), "Phosphor Cyber");
                    true
                }
                "preset-retro" => {
                    self.load_preset(DesignerDraft::preset_retro(), "90's Workstation");
                    true
                }
                id if id.starts_with("base-") => {
                    let slug = id.trim_start_matches("base-").to_string();
                    self.draft.base = slug.clone();
                    self.save();
                    self.push_preview_if_enabled();
                    self.status = format!("Set base theme -> {slug}");
                    true
                }
                "toggle-live-preview" => {
                    self.draft.live_preview = !self.draft.live_preview;
                    if self.draft.live_preview {
                        let _ = host::theme::preview(&self.draft.to_contribution());
                        self.status = "Live preview enabled.".into();
                    } else {
                        let _ = host::theme::clear_preview();
                        self.status = "Live preview disabled.".into();
                    }
                    self.save();
                    true
                }
                "revert-preview" => {
                    self.draft.live_preview = false;
                    let _ = host::theme::clear_preview();
                    self.save();
                    self.status = "Reverted to saved theme.".into();
                    true
                }
                "copy-json" => {
                    let _ = host::clipboard::write(&self.draft.export_json());
                    let _ = host::toast_info("Copied ThemeContribution JSON.");
                    self.status = "Copied JSON to clipboard.".into();
                    true
                }
                "copy-toml" => {
                    let _ = host::clipboard::write(&self.draft.export_toml());
                    let _ = host::toast_info("Copied plugin.toml [[themes]] snippet.");
                    self.status = "Copied TOML to clipboard.".into();
                    true
                }
                "copy-rust" => {
                    let _ = host::clipboard::write(&self.draft.codegen_rust());
                    let _ = host::toast_info("Copied Rust theme struct code.");
                    self.status = "Copied Rust struct to clipboard.".into();
                    true
                }
                _ => false,
            },
            UiEvent::InputChange { id, value } | UiEvent::InputSubmit { id, value } => {
                if let Some(key) = id.strip_prefix("flag-") {
                    let val = value.trim().eq_ignore_ascii_case("true");
                    match key {
                        "tab_pill_rounded" => self.draft.tab_pill_rounded = val,
                        "tab_show_active_bar" => self.draft.tab_show_active_bar = val,
                        "header_highlight_active" => self.draft.header_highlight_active = val,
                        "retro_bevel_enabled" => self.draft.retro_bevel_enabled = val,
                        _ => return false,
                    }
                    self.save();
                    self.push_preview_if_enabled();
                    self.status = format!("Updated {key} -> {val}");
                    return true;
                }
                if let Some(key) = id.strip_prefix("num-") {
                    let Ok(parsed) = value.trim().parse::<f32>() else {
                        self.status = format!("Invalid number for {key}: {value}");
                        return true;
                    };
                    if !parsed.is_finite() {
                        return true;
                    }
                    let clamped = match key {
                        "tab_height" => {
                            let v = parsed.clamp(20.0, 72.0);
                            self.draft.tab_height = v;
                            v
                        }
                        "splitter_size" => {
                            let v = parsed.clamp(1.0, 20.0);
                            self.draft.splitter_size = v;
                            v
                        }
                        "radius_panel" => {
                            let v = parsed.clamp(0.0, 32.0);
                            self.draft.radius_panel = v;
                            v
                        }
                        "radius_inner" => {
                            let v = parsed.clamp(0.0, 28.0);
                            self.draft.radius_inner = v;
                            v
                        }
                        "stack_border_width" => {
                            let v = parsed.clamp(0.0, 6.0);
                            self.draft.stack_border_width = v;
                            v
                        }
                        "tab_gap" => {
                            let v = parsed.clamp(0.0, 24.0);
                            self.draft.tab_gap = v;
                            v
                        }
                        _ => return false,
                    };
                    self.save();
                    self.push_preview_if_enabled();
                    self.status = format!("Updated {key} -> {clamped:.1}");
                    return true;
                }
                if let Some(key) = id
                    .strip_prefix("pick-")
                    .or_else(|| id.strip_prefix("tok-"))
                {
                    let trimmed = value.trim().to_string();
                    let is_meta =
                        matches!(key, "id" | "name" | "base" | "font_family" | "mono_font_family");
                    if !is_meta && !is_valid_hex(&trimmed) {
                        self.status = format!("Invalid hex for {key}: {trimmed}");
                        return true;
                    }
                    if let Some(slot) = self.draft.field_mut(key) {
                        *slot = trimmed.clone();
                        self.save();
                        self.push_preview_if_enabled();
                        self.status = format!("Updated {key} -> {trimmed}");
                        return true;
                    }
                }
                false
            }
            _ => false,
        }
    }
}

export_plugin!(ThemeDesignerPlugin);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wcag_contrast_and_export_codegen_work() {
        let cr = wcag_contrast_ratio("#ffffff", "#000000").unwrap();
        assert!((cr - 21.0).abs() < 0.05);

        let d = DesignerDraft::preset_tokyo();
        let json = d.export_json();
        let parsed: ThemeContribution =
            serde_json::from_str(&json).expect("valid ThemeContribution JSON");
        assert_eq!(parsed.id, "tokyo-night-custom");
        assert!(parsed.editor.is_some());
        assert!(parsed.syntax.is_some());
        assert!(parsed.layout.is_some());

        let toml_out = d.export_toml();
        assert!(toml_out.contains("[[themes]]"));
        assert!(toml_out.contains("[themes.layout]"));
        assert!(toml_out.contains("radius_inner = 7.0"));
        assert!(toml_out.contains("tab_pill_rounded = true"));
        assert!(toml_out.contains("[themes.editor]"));
        assert!(toml_out.contains("[themes.syntax]"));
        assert!(toml_out.contains("lifetime ="));

        let rust = d.codegen_rust();
        assert!(rust.contains("pub fn tokyo_night_custom_theme() -> Theme"));
        assert!(rust.contains("rgba(0x1a1b26ff).into()"));
        assert!(rust.contains("theme.radius_inner = 7.0;"));
        assert!(rust.contains("theme.tab_pill_rounded = true;"));
        assert!(rust.contains("theme.font_family = \"Inter\".into();"));
        assert!(rust.contains("EditorChromeTheme"));
        assert!(rust.contains("SyntaxPalette"));
    }

    #[test]
    fn retro_preset_and_controls_emit_within_node_budget() {
        let mut plugin = ThemeDesignerPlugin::default();
        assert!(plugin.on_event(UiEvent::Click {
            id: "preset-retro".into(),
        }));
        let contrib = plugin.draft.to_contribution();
        assert_eq!(contrib.retro_bevel_light.as_deref(), Some("#ffffff"));
        assert_eq!(contrib.retro_bevel_dark.as_deref(), Some("#404040"));
        assert_eq!(contrib.layout.as_ref().unwrap().header_highlight_active, Some(true));
        assert_eq!(contrib.layout.as_ref().unwrap().stack_border_width, Some(2.0));

        // Verify all tabs stay well below MAX_UI_NODES (2000) and emit ColorPicker/Switch/Slider
        let mut saw_picker = false;
        let mut saw_switch = false;
        let mut saw_slider = false;

        fn scan(node: &UiNode, p: &mut bool, sw: &mut bool, sl: &mut bool) {
            match node {
                UiNode::ColorPicker { .. } => *p = true,
                UiNode::Switch { .. } => *sw = true,
                UiNode::Slider { .. } => *sl = true,
                UiNode::Column { children, .. }
                | UiNode::Row { children, .. }
                | UiNode::ScrollColumn { children, .. }
                | UiNode::Toolbar { children }
                | UiNode::Section { children, .. }
                | UiNode::Card { children, .. }
                | UiNode::Collapsible { children, .. } => {
                    for c in children {
                        scan(c, p, sw, sl);
                    }
                }
                _ => {}
            }
        }

        for tab in ["tab-chrome", "tab-layout", "tab-editor", "tab-syntax", "tab-export"] {
            plugin.on_event(UiEvent::Click { id: tab.into() });
            let tree = plugin.render("theme-designer");
            assert!(
                tree.count_nodes() < tul_plugin_sdk::abi::MAX_UI_NODES,
                "tab {tab} exceeded node budget: {}",
                tree.count_nodes()
            );
            scan(&tree, &mut saw_picker, &mut saw_switch, &mut saw_slider);
        }
        assert!(saw_picker, "expected ColorPicker nodes");
        assert!(saw_switch, "expected Switch nodes");
        assert!(saw_slider, "expected Slider nodes");

        // Verify events update color picker, geometry slider, and flag switch
        assert!(plugin.on_event(UiEvent::InputChange {
            id: "pick-accent".into(),
            value: "#ff5500".into(),
        }));
        assert_eq!(plugin.draft.accent, "#ff5500");

        assert!(plugin.on_event(UiEvent::InputChange {
            id: "num-radius_inner".into(),
            value: "12".into(),
        }));
        assert_eq!(plugin.draft.radius_inner, 12.0);

        assert!(plugin.on_event(UiEvent::InputChange {
            id: "flag-tab_pill_rounded".into(),
            value: "true".into(),
        }));
        assert!(plugin.draft.tab_pill_rounded);
    }

    #[test]
    fn old_v1_draft_deserializes_with_defaults() {
        let v1_json = r##"{"id":"legacy","name":"Legacy","accent":"#123456"}"##;
        let draft: DesignerDraft = serde_json::from_str(v1_json).expect("v1 draft must load");
        assert_eq!(draft.id, "legacy");
        assert_eq!(draft.accent, "#123456");
        assert_eq!(draft.radius_inner, 7.0);
        assert!(draft.tab_pill_rounded);
    }
}
