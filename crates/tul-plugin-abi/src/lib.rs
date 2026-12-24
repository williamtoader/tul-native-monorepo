use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const MAX_UI_NODES: usize = 2_000;

/// Standard return codes for `tul_host` WASM imports.
pub mod host_error {
    pub const OK: i32 = 0;
    pub const PERMISSION_DENIED: i32 = -1;
    pub const INVALID_MEMORY: i32 = -2;
    pub const INVALID_ARGUMENT: i32 = -3;
    pub const BUFFER_TOO_SMALL: i32 = -4;
    pub const NOT_FOUND: i32 = -5;
    pub const TOOL_FAILED: i32 = -6;
    pub const QUOTA_EXCEEDED: i32 = -7;

    pub fn describe(code: i32) -> &'static str {
        match code {
            OK => "ok",
            PERMISSION_DENIED => "permission denied by plugin.toml",
            INVALID_MEMORY => "invalid guest memory pointer or length",
            INVALID_ARGUMENT => "invalid argument or malformed JSON payload",
            BUFFER_TOO_SMALL => "output buffer too small",
            NOT_FOUND => "requested key, setting, or tool handle not found",
            TOOL_FAILED => "tool process operation failed",
            QUOTA_EXCEEDED => "storage quota exceeded",
            _ => "unknown host error",
        }
    }
}

fn default_wasm_path() -> String {
    "plugin.wasm".to_string()
}

fn default_true() -> bool {
    true
}

fn default_stack() -> String {
    "right".to_string()
}

fn default_base_theme() -> String {
    "orbit".to_string()
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PluginPermissions {
    pub themes: bool,
    pub settings: bool,
    pub menus: bool,
    pub panels: bool,
    pub storage: bool,
    pub clipboard: bool,
    pub workspace_read: bool,
    pub editor_decorate: bool,
    pub devtools_read: bool,
    pub lsp: bool,
    pub dap: bool,
    pub tool_runners: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct EditorChromeContribution {
    pub gutter_bg: Option<String>,
    pub gutter_fg: Option<String>,
    pub gutter_active_fg: Option<String>,
    pub active_line_bg: Option<String>,
    pub selection_bg: Option<String>,
    pub cursor: Option<String>,
    pub matching_bracket_bg: Option<String>,
    pub indent_guide: Option<String>,
    pub inlay_hint_fg: Option<String>,
    pub blame_fg: Option<String>,
    pub diff_added_bg: Option<String>,
    pub diff_removed_bg: Option<String>,
    pub diff_modified_bg: Option<String>,
    pub diag_error: Option<String>,
    pub diag_warning: Option<String>,
    pub diag_info: Option<String>,
    pub diag_hint: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SyntaxPaletteContribution {
    pub comment: Option<String>,
    pub comment_doc: Option<String>,
    pub keyword: Option<String>,
    pub string: Option<String>,
    pub string_escape: Option<String>,
    pub number: Option<String>,
    pub boolean: Option<String>,
    pub constant: Option<String>,
    pub function: Option<String>,
    pub method: Option<String>,
    pub type_name: Option<String>,
    pub type_builtin: Option<String>,
    pub variable: Option<String>,
    pub parameter: Option<String>,
    pub property: Option<String>,
    pub field: Option<String>,
    pub operator: Option<String>,
    pub punctuation: Option<String>,
    pub attribute: Option<String>,
    pub macro_name: Option<String>,
    pub tag: Option<String>,
    pub namespace: Option<String>,
    pub lifetime: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ThemeLayoutContribution {
    pub tab_height: Option<f32>,
    pub splitter_size: Option<f32>,
    pub radius_panel: Option<f32>,
    pub radius_inner: Option<f32>,
    pub stack_border_width: Option<f32>,
    pub tab_gap: Option<f32>,
    pub tab_pill_rounded: Option<bool>,
    pub tab_show_active_bar: Option<bool>,
    pub header_highlight_active: Option<bool>,
    pub font_family: Option<String>,
    pub mono_font_family: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ThemeContribution {
    pub id: String,
    pub name: String,
    #[serde(default = "default_base_theme")]
    pub base: String,
    #[serde(default)]
    pub bg_base: Option<String>,
    #[serde(default)]
    pub bg_panel: Option<String>,
    #[serde(default)]
    pub bg_tab: Option<String>,
    #[serde(default)]
    pub bg_tab_active: Option<String>,
    #[serde(default)]
    pub bg_header: Option<String>,
    #[serde(default)]
    pub bg_header_active: Option<String>,
    #[serde(default)]
    pub bg_hover: Option<String>,
    #[serde(default)]
    pub bg_elevated: Option<String>,
    #[serde(default)]
    pub bg_editor: Option<String>,
    #[serde(default)]
    pub bg_console: Option<String>,
    #[serde(default)]
    pub accent: Option<String>,
    #[serde(default)]
    pub accent_hover: Option<String>,
    #[serde(default)]
    pub border_active_stack: Option<String>,
    #[serde(default)]
    pub text_primary: Option<String>,
    #[serde(default)]
    pub text_secondary: Option<String>,
    #[serde(default)]
    pub text_muted: Option<String>,
    #[serde(default)]
    pub text_header_active: Option<String>,
    #[serde(default)]
    pub text_editor: Option<String>,
    #[serde(default)]
    pub text_console: Option<String>,
    #[serde(default)]
    pub border: Option<String>,
    #[serde(default)]
    pub success: Option<String>,
    #[serde(default)]
    pub warning: Option<String>,
    #[serde(default)]
    pub danger: Option<String>,
    #[serde(default)]
    pub info: Option<String>,
    #[serde(default)]
    pub drop_zone: Option<String>,
    #[serde(default)]
    pub close_hover: Option<String>,
    #[serde(default)]
    pub splitter_grip: Option<String>,
    #[serde(default)]
    pub layout: Option<ThemeLayoutContribution>,
    #[serde(default)]
    pub editor: Option<EditorChromeContribution>,
    #[serde(default)]
    pub syntax: Option<SyntaxPaletteContribution>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SettingKind {
    String,
    Bool,
    Number,
    Select { options: Vec<String> },
    Secret,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SettingSchema {
    pub key: String,
    pub label: String,
    #[serde(default)]
    pub description: String,
    pub kind: SettingKind,
    #[serde(default)]
    pub default: Value,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MenuContribution {
    pub menu: String,
    pub label: String,
    pub command: String,
    #[serde(default)]
    pub shortcut: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanelContribution {
    pub id: String,
    pub title: String,
    #[serde(default = "default_stack")]
    pub default_stack: String,
    #[serde(default = "default_true")]
    pub closeable: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LspContribution {
    pub id: String,
    pub language_id: String,
    #[serde(default)]
    pub extensions: Vec<String>,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub fallback_paths: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DapContribution {
    pub id: String,
    pub name: String,
    pub language_id: String,
    #[serde(default)]
    pub extensions: Vec<String>,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub fallback_paths: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LanguageContribution {
    pub id: String,
    #[serde(default)]
    pub extensions: Vec<String>,
    #[serde(default)]
    pub syntax: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PluginManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_wasm_path")]
    pub wasm_path: String,
    #[serde(default)]
    pub permissions: PluginPermissions,
    #[serde(default)]
    pub themes: Vec<ThemeContribution>,
    #[serde(default)]
    pub settings: Vec<SettingSchema>,
    #[serde(default)]
    pub menus: Vec<MenuContribution>,
    #[serde(default)]
    pub panels: Vec<PanelContribution>,
    #[serde(default)]
    pub lsp_servers: Vec<LspContribution>,
    #[serde(default)]
    pub dap_adapters: Vec<DapContribution>,
    #[serde(default)]
    pub languages: Vec<LanguageContribution>,
}

fn validate_hex_color(field: &str, raw: Option<&str>) -> Result<(), String> {
    let Some(val) = raw else {
        return Ok(());
    };
    let hex = val.strip_prefix('#').unwrap_or(val);
    let valid_len = matches!(hex.len(), 6 | 8);
    if !valid_len || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(format!("Invalid hex color for `{field}`: {val:?}"));
    }
    Ok(())
}

fn validate_layout_bound(field: &str, raw: Option<f32>, min: f32, max: f32) -> Result<(), String> {
    let Some(val) = raw else {
        return Ok(());
    };
    if !val.is_finite() || val < min || val > max {
        return Err(format!(
            "Invalid layout value for `{field}`: {val} (expected {min}..={max})"
        ));
    }
    Ok(())
}

impl PluginManifest {
    #[cfg(feature = "manifest-toml")]
    pub fn from_toml(raw: &str) -> Result<Self, String> {
        let manifest: Self =
            toml::from_str(raw).map_err(|e| format!("Invalid plugin.toml: {e}"))?;
        manifest.validate()?;
        Ok(manifest)
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.id.trim().is_empty() {
            return Err("Plugin manifest `id` must not be empty".into());
        }
        if self.id.contains("..") || self.id.contains('/') || self.id.contains('\\') {
            return Err("Plugin manifest `id` must not contain path separators or `..`".into());
        }
        if self.wasm_path.contains("..") || std::path::Path::new(&self.wasm_path).is_absolute() {
            return Err("Plugin manifest `wasm_path` must be a relative path without `..`".into());
        }
        if self.name.trim().is_empty() {
            return Err("Plugin manifest `name` must not be empty".into());
        }
        for theme in &self.themes {
            validate_hex_color("bg_base", theme.bg_base.as_deref())?;
            validate_hex_color("bg_panel", theme.bg_panel.as_deref())?;
            validate_hex_color("bg_tab", theme.bg_tab.as_deref())?;
            validate_hex_color("bg_tab_active", theme.bg_tab_active.as_deref())?;
            validate_hex_color("bg_header", theme.bg_header.as_deref())?;
            validate_hex_color("bg_header_active", theme.bg_header_active.as_deref())?;
            validate_hex_color("bg_hover", theme.bg_hover.as_deref())?;
            validate_hex_color("bg_elevated", theme.bg_elevated.as_deref())?;
            validate_hex_color("bg_editor", theme.bg_editor.as_deref())?;
            validate_hex_color("bg_console", theme.bg_console.as_deref())?;
            validate_hex_color("accent", theme.accent.as_deref())?;
            validate_hex_color("accent_hover", theme.accent_hover.as_deref())?;
            validate_hex_color("border_active_stack", theme.border_active_stack.as_deref())?;
            validate_hex_color("text_primary", theme.text_primary.as_deref())?;
            validate_hex_color("text_secondary", theme.text_secondary.as_deref())?;
            validate_hex_color("text_muted", theme.text_muted.as_deref())?;
            validate_hex_color("text_header_active", theme.text_header_active.as_deref())?;
            validate_hex_color("text_editor", theme.text_editor.as_deref())?;
            validate_hex_color("text_console", theme.text_console.as_deref())?;
            validate_hex_color("border", theme.border.as_deref())?;
            validate_hex_color("success", theme.success.as_deref())?;
            validate_hex_color("warning", theme.warning.as_deref())?;
            validate_hex_color("danger", theme.danger.as_deref())?;
            validate_hex_color("info", theme.info.as_deref())?;
            validate_hex_color("drop_zone", theme.drop_zone.as_deref())?;
            validate_hex_color("close_hover", theme.close_hover.as_deref())?;
            validate_hex_color("splitter_grip", theme.splitter_grip.as_deref())?;
            if let Some(ref lay) = theme.layout {
                validate_layout_bound("layout.tab_height", lay.tab_height, 20.0, 72.0)?;
                validate_layout_bound("layout.splitter_size", lay.splitter_size, 1.0, 20.0)?;
                validate_layout_bound("layout.radius_panel", lay.radius_panel, 0.0, 32.0)?;
                validate_layout_bound("layout.radius_inner", lay.radius_inner, 0.0, 28.0)?;
                validate_layout_bound(
                    "layout.stack_border_width",
                    lay.stack_border_width,
                    0.0,
                    6.0,
                )?;
                validate_layout_bound("layout.tab_gap", lay.tab_gap, 0.0, 24.0)?;
            }
            if let Some(ref ed) = theme.editor {
                for (name, val) in [
                    ("editor.gutter_bg", ed.gutter_bg.as_deref()),
                    ("editor.gutter_fg", ed.gutter_fg.as_deref()),
                    ("editor.gutter_active_fg", ed.gutter_active_fg.as_deref()),
                    ("editor.active_line_bg", ed.active_line_bg.as_deref()),
                    ("editor.selection_bg", ed.selection_bg.as_deref()),
                    ("editor.cursor", ed.cursor.as_deref()),
                    ("editor.matching_bracket_bg", ed.matching_bracket_bg.as_deref()),
                    ("editor.indent_guide", ed.indent_guide.as_deref()),
                    ("editor.inlay_hint_fg", ed.inlay_hint_fg.as_deref()),
                    ("editor.blame_fg", ed.blame_fg.as_deref()),
                    ("editor.diff_added_bg", ed.diff_added_bg.as_deref()),
                    ("editor.diff_removed_bg", ed.diff_removed_bg.as_deref()),
                    ("editor.diff_modified_bg", ed.diff_modified_bg.as_deref()),
                    ("editor.diag_error", ed.diag_error.as_deref()),
                    ("editor.diag_warning", ed.diag_warning.as_deref()),
                    ("editor.diag_info", ed.diag_info.as_deref()),
                    ("editor.diag_hint", ed.diag_hint.as_deref()),
                ] {
                    validate_hex_color(name, val)?;
                }
            }
            if let Some(ref syn) = theme.syntax {
                for (name, val) in [
                    ("syntax.comment", syn.comment.as_deref()),
                    ("syntax.comment_doc", syn.comment_doc.as_deref()),
                    ("syntax.keyword", syn.keyword.as_deref()),
                    ("syntax.string", syn.string.as_deref()),
                    ("syntax.string_escape", syn.string_escape.as_deref()),
                    ("syntax.number", syn.number.as_deref()),
                    ("syntax.boolean", syn.boolean.as_deref()),
                    ("syntax.constant", syn.constant.as_deref()),
                    ("syntax.function", syn.function.as_deref()),
                    ("syntax.method", syn.method.as_deref()),
                    ("syntax.type_name", syn.type_name.as_deref()),
                    ("syntax.type_builtin", syn.type_builtin.as_deref()),
                    ("syntax.variable", syn.variable.as_deref()),
                    ("syntax.parameter", syn.parameter.as_deref()),
                    ("syntax.property", syn.property.as_deref()),
                    ("syntax.field", syn.field.as_deref()),
                    ("syntax.operator", syn.operator.as_deref()),
                    ("syntax.punctuation", syn.punctuation.as_deref()),
                    ("syntax.attribute", syn.attribute.as_deref()),
                    ("syntax.macro_name", syn.macro_name.as_deref()),
                    ("syntax.tag", syn.tag.as_deref()),
                    ("syntax.namespace", syn.namespace.as_deref()),
                    ("syntax.lifetime", syn.lifetime.as_deref()),
                ] {
                    validate_hex_color(name, val)?;
                }
            }
        }
        for lsp in &self.lsp_servers {
            if lsp.id.trim().is_empty()
                || lsp.language_id.trim().is_empty()
                || lsp.command.trim().is_empty()
            {
                return Err("LSP server entry must specify non-empty id, language_id, and command".into());
            }
        }
        for dap in &self.dap_adapters {
            if dap.id.trim().is_empty()
                || dap.language_id.trim().is_empty()
                || dap.command.trim().is_empty()
            {
                return Err("DAP adapter entry must specify non-empty id, language_id, and command".into());
            }
        }
        for lang in &self.languages {
            if lang.id.trim().is_empty() || lang.extensions.is_empty() {
                return Err("Language entry must specify non-empty id and at least one extension".into());
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tone {
    #[default]
    Neutral,
    Accent,
    Success,
    Warning,
    Danger,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SegmentedOption {
    pub id: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum UiNode {
    Column {
        #[serde(default)]
        gap: Option<f32>,
        #[serde(default)]
        pad: Option<f32>,
        #[serde(default)]
        children: Vec<UiNode>,
    },
    Row {
        #[serde(default)]
        gap: Option<f32>,
        #[serde(default)]
        pad: Option<f32>,
        #[serde(default)]
        justify: Option<String>,
        #[serde(default)]
        children: Vec<UiNode>,
    },
    ScrollColumn {
        id: String,
        #[serde(default)]
        gap: Option<f32>,
        #[serde(default)]
        pad: Option<f32>,
        #[serde(default)]
        children: Vec<UiNode>,
    },
    Toolbar {
        #[serde(default)]
        children: Vec<UiNode>,
    },
    Section {
        title: String,
        #[serde(default)]
        children: Vec<UiNode>,
    },
    Text {
        text: String,
        #[serde(default)]
        muted: bool,
        #[serde(default)]
        bold: bool,
        #[serde(default)]
        mono: bool,
    },
    Markdown {
        id: String,
        content: String,
    },
    CodeBlock {
        #[serde(default)]
        id: Option<String>,
        code: String,
        #[serde(default)]
        language: Option<String>,
        #[serde(default)]
        copyable: bool,
    },
    Card {
        #[serde(default)]
        tone: Option<String>,
        #[serde(default)]
        pad: Option<f32>,
        #[serde(default)]
        gap: Option<f32>,
        #[serde(default)]
        children: Vec<UiNode>,
    },
    Collapsible {
        id: String,
        title: String,
        #[serde(default)]
        badge: Option<String>,
        #[serde(default)]
        open: bool,
        #[serde(default)]
        children: Vec<UiNode>,
    },
    Button {
        id: String,
        label: String,
        #[serde(default)]
        primary: bool,
        #[serde(default)]
        disabled: bool,
        #[serde(default)]
        tone: Tone,
        #[serde(default)]
        tooltip: Option<String>,
    },
    TextInput {
        id: String,
        #[serde(default)]
        value: String,
        #[serde(default)]
        placeholder: String,
        #[serde(default)]
        submit_label: Option<String>,
        #[serde(default)]
        style: Option<String>,
        #[serde(default)]
        clear_on_submit: Option<bool>,
    },
    TextArea {
        id: String,
        #[serde(default)]
        value: String,
        #[serde(default)]
        placeholder: String,
        #[serde(default)]
        submit_label: Option<String>,
        #[serde(default)]
        style: Option<String>,
        #[serde(default)]
        clear_on_submit: Option<bool>,
        #[serde(default)]
        min_rows: Option<u32>,
        #[serde(default)]
        max_rows: Option<u32>,
        #[serde(default)]
        submit_on_enter: Option<bool>,
    },
    ColorPicker {
        id: String,
        #[serde(default)]
        value: String,
        #[serde(default)]
        label: Option<String>,
        #[serde(default)]
        tooltip: Option<String>,
    },
    FontPicker {
        id: String,
        #[serde(default)]
        value: String,
        #[serde(default)]
        label: Option<String>,
        #[serde(default)]
        placeholder: Option<String>,
        #[serde(default)]
        tooltip: Option<String>,
    },
    Switch {
        id: String,
        label: String,
        #[serde(default)]
        checked: bool,
        #[serde(default)]
        tooltip: Option<String>,
    },
    Slider {
        id: String,
        value: f32,
        min: f32,
        max: f32,
        #[serde(default)]
        step: Option<f32>,
        #[serde(default)]
        label: Option<String>,
        #[serde(default)]
        unit: Option<String>,
    },
    Badge {
        text: String,
        #[serde(default)]
        tone: Tone,
    },
    Kbd {
        keys: String,
    },
    SelectableRow {
        id: String,
        label: String,
        #[serde(default)]
        selected: bool,
    },
    Segmented {
        id: String,
        #[serde(default)]
        items: Vec<SegmentedOption>,
        #[serde(default)]
        active: String,
    },
    Spacer,
    Divider {
        #[serde(default)]
        vertical: bool,
    },
    EmptyState {
        title: String,
        #[serde(default)]
        subtitle: String,
        #[serde(default)]
        icon: Option<String>,
        #[serde(default)]
        action_id: Option<String>,
        #[serde(default)]
        action_label: Option<String>,
    },
    StatusBar {
        left: String,
        #[serde(default)]
        right: String,
    },
}

impl UiNode {
    pub fn column(gap: f32, pad: f32, children: Vec<UiNode>) -> Self {
        Self::Column {
            gap: Some(gap),
            pad: Some(pad),
            children,
        }
    }

    pub fn row(gap: f32, children: Vec<UiNode>) -> Self {
        Self::Row {
            gap: Some(gap),
            pad: None,
            justify: None,
            children,
        }
    }

    pub fn scroll_column(id: impl Into<String>, gap: f32, children: Vec<UiNode>) -> Self {
        Self::ScrollColumn {
            id: id.into(),
            gap: Some(gap),
            pad: None,
            children,
        }
    }

    pub fn toolbar(children: Vec<UiNode>) -> Self {
        Self::Toolbar { children }
    }

    pub fn section(title: impl Into<String>, children: Vec<UiNode>) -> Self {
        Self::Section {
            title: title.into(),
            children,
        }
    }

    pub fn card(pad: f32, gap: f32, children: Vec<UiNode>) -> Self {
        Self::Card {
            tone: None,
            pad: Some(pad),
            gap: Some(gap),
            children,
        }
    }

    pub fn text(text: impl Into<String>) -> Self {
        Self::Text {
            text: text.into(),
            muted: false,
            bold: false,
            mono: false,
        }
    }

    pub fn muted_text(text: impl Into<String>) -> Self {
        Self::Text {
            text: text.into(),
            muted: true,
            bold: false,
            mono: false,
        }
    }

    pub fn bold_text(text: impl Into<String>) -> Self {
        Self::Text {
            text: text.into(),
            muted: false,
            bold: true,
            mono: false,
        }
    }

    pub fn mono_text(text: impl Into<String>) -> Self {
        Self::Text {
            text: text.into(),
            muted: false,
            bold: false,
            mono: true,
        }
    }

    pub fn markdown(id: impl Into<String>, content: impl Into<String>) -> Self {
        Self::Markdown {
            id: id.into(),
            content: content.into(),
        }
    }

    pub fn code_block(
        id: impl Into<String>,
        code: impl Into<String>,
        language: impl Into<String>,
    ) -> Self {
        Self::CodeBlock {
            id: Some(id.into()),
            code: code.into(),
            language: Some(language.into()),
            copyable: true,
        }
    }

    pub fn button(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self::Button {
            id: id.into(),
            label: label.into(),
            primary: false,
            disabled: false,
            tone: Tone::Neutral,
            tooltip: None,
        }
    }

    pub fn primary_button(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self::Button {
            id: id.into(),
            label: label.into(),
            primary: true,
            disabled: false,
            tone: Tone::Accent,
            tooltip: None,
        }
    }

    pub fn button_tone(id: impl Into<String>, label: impl Into<String>, tone: Tone) -> Self {
        Self::Button {
            id: id.into(),
            label: label.into(),
            primary: tone == Tone::Accent,
            disabled: false,
            tone,
            tooltip: None,
        }
    }

    pub fn with_tooltip(mut self, tip: impl Into<String>) -> Self {
        if let Self::Button { tooltip, .. } = &mut self {
            *tooltip = Some(tip.into());
        }
        self
    }

    pub fn badge(text: impl Into<String>) -> Self {
        Self::Badge {
            text: text.into(),
            tone: Tone::Neutral,
        }
    }

    pub fn badge_tone(text: impl Into<String>, tone: Tone) -> Self {
        Self::Badge {
            text: text.into(),
            tone,
        }
    }

    pub fn segmented(
        id: impl Into<String>,
        items: Vec<SegmentedOption>,
        active: impl Into<String>,
    ) -> Self {
        Self::Segmented {
            id: id.into(),
            items,
            active: active.into(),
        }
    }

    pub fn spacer() -> Self {
        Self::Spacer
    }

    pub fn text_input(
        id: impl Into<String>,
        value: impl Into<String>,
        placeholder: impl Into<String>,
        submit_label: Option<&str>,
    ) -> Self {
        Self::TextInput {
            id: id.into(),
            value: value.into(),
            placeholder: placeholder.into(),
            submit_label: submit_label.map(ToString::to_string),
            style: None,
            clear_on_submit: None,
        }
    }

    pub fn inline_input(
        id: impl Into<String>,
        value: impl Into<String>,
        placeholder: impl Into<String>,
    ) -> Self {
        Self::TextInput {
            id: id.into(),
            value: value.into(),
            placeholder: placeholder.into(),
            submit_label: None,
            style: Some("inline".to_string()),
            clear_on_submit: Some(false),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn text_area(
        id: impl Into<String>,
        value: impl Into<String>,
        placeholder: impl Into<String>,
        submit_label: Option<&str>,
        style: Option<&str>,
        clear_on_submit: Option<bool>,
        min_rows: Option<u32>,
        max_rows: Option<u32>,
        submit_on_enter: Option<bool>,
    ) -> Self {
        Self::TextArea {
            id: id.into(),
            value: value.into(),
            placeholder: placeholder.into(),
            submit_label: submit_label.map(ToString::to_string),
            style: style.map(ToString::to_string),
            clear_on_submit,
            min_rows,
            max_rows,
            submit_on_enter,
        }
    }

    pub fn color_picker(
        id: impl Into<String>,
        value: impl Into<String>,
        label: Option<&str>,
    ) -> Self {
        Self::ColorPicker {
            id: id.into(),
            value: value.into(),
            label: label.map(ToString::to_string),
            tooltip: None,
        }
    }

    pub fn font_picker(
        id: impl Into<String>,
        value: impl Into<String>,
        label: Option<&str>,
        placeholder: Option<&str>,
    ) -> Self {
        Self::FontPicker {
            id: id.into(),
            value: value.into(),
            label: label.map(ToString::to_string),
            placeholder: placeholder.map(ToString::to_string),
            tooltip: None,
        }
    }

    pub fn switch(id: impl Into<String>, label: impl Into<String>, checked: bool) -> Self {
        Self::Switch {
            id: id.into(),
            label: label.into(),
            checked,
            tooltip: None,
        }
    }

    pub fn slider(
        id: impl Into<String>,
        value: f32,
        min: f32,
        max: f32,
        step: Option<f32>,
        label: Option<&str>,
        unit: Option<&str>,
    ) -> Self {
        Self::Slider {
            id: id.into(),
            value,
            min,
            max,
            step,
            label: label.map(ToString::to_string),
            unit: unit.map(ToString::to_string),
        }
    }

    pub fn selectable_row(id: impl Into<String>, label: impl Into<String>, selected: bool) -> Self {
        Self::SelectableRow {
            id: id.into(),
            label: label.into(),
            selected,
        }
    }

    pub fn divider(vertical: bool) -> Self {
        Self::Divider { vertical }
    }

    pub fn empty_state(title: impl Into<String>, subtitle: impl Into<String>) -> Self {
        Self::EmptyState {
            title: title.into(),
            subtitle: subtitle.into(),
            icon: None,
            action_id: None,
            action_label: None,
        }
    }

    pub fn empty_state_with_icon(
        icon: impl Into<String>,
        title: impl Into<String>,
        subtitle: impl Into<String>,
        action_id: Option<&str>,
        action_label: Option<&str>,
    ) -> Self {
        Self::EmptyState {
            title: title.into(),
            subtitle: subtitle.into(),
            icon: Some(icon.into()),
            action_id: action_id.map(ToString::to_string),
            action_label: action_label.map(ToString::to_string),
        }
    }

    pub fn status_bar(left: impl Into<String>, right: impl Into<String>) -> Self {
        Self::StatusBar {
            left: left.into(),
            right: right.into(),
        }
    }

    pub fn count_nodes(&self) -> usize {
        let child_sum: usize = match self {
            Self::Column { children, .. }
            | Self::Row { children, .. }
            | Self::ScrollColumn { children, .. }
            | Self::Toolbar { children }
            | Self::Section { children, .. }
            | Self::Card { children, .. }
            | Self::Collapsible { children, .. } => children.iter().map(Self::count_nodes).sum(),
            _ => 0,
        };
        1 + child_sum
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum UiEvent {
    Click { id: String },
    InputChange { id: String, value: String },
    InputSubmit { id: String, value: String },
    SelectRow { id: String },
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpEnvVar {
    pub name: String,
    pub value: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpServerSpec {
    pub name: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: Vec<McpEnvVar>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveContext {
    pub workspace_root: String,
    #[serde(default)]
    pub active_file: Option<String>,
    #[serde(default)]
    pub mcp_servers: Vec<McpServerSpec>,
    #[serde(default)]
    pub cursor_line: Option<u32>,
    #[serde(default)]
    pub cursor_col: Option<u32>,
    #[serde(default)]
    pub selection_snippet: Option<String>,
    #[serde(default)]
    pub active_panel: Option<String>,
    #[serde(default)]
    pub active_theme: Option<String>,
    #[serde(default)]
    pub latest_layout_snapshot: Option<String>,
    #[serde(default)]
    pub latest_screenshot: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentHandoffRequest {
    pub prompt: String,
    #[serde(default)]
    pub open_agent_panel: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolSpawnRequest {
    pub program: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub cwd: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum InlineUiNode {
    Text {
        text: String,
        #[serde(default)]
        muted: bool,
        #[serde(default)]
        bold: bool,
    },
    Badge {
        text: String,
    },
    Button {
        id: String,
        label: String,
    },
    Row {
        #[serde(default)]
        children: Vec<InlineUiNode>,
    },
    CodeBlock {
        code: String,
        #[serde(default)]
        language: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EditorDecoration {
    GutterBar {
        line: u32,
        tone: String,
        #[serde(default)]
        tooltip: Option<String>,
    },
    LineHighlight {
        line: u32,
        tone: String,
    },
    InlineText {
        line: u32,
        text: String,
        #[serde(default)]
        tone: String,
    },
    VirtualBlock {
        after_line: u32,
        id: String,
        title: String,
        #[serde(default)]
        tone: String,
        #[serde(default)]
        content: Vec<InlineUiNode>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditorUiEvent {
    pub file_path: String,
    pub layer_id: String,
    pub item_id: String,
    pub base_rev: u64,
    pub action_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileTextEdit {
    pub file_path: String,
    pub start_line: u32,
    pub end_line: u32,
    pub new_text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceEditProposal {
    pub base_rev: u64,
    pub label: String,
    pub gesture_token: String,
    #[serde(default)]
    pub edits: Vec<FileTextEdit>,
}

/// Host-side secret denylist for `editor_read` / `editor_decorate` / `open_file`.
pub fn is_secret_path(path: &str) -> bool {
    let normalized = path.replace('\\', "/").to_ascii_lowercase();
    let file_name = normalized.rsplit('/').next().unwrap_or(&normalized);
    file_name == ".env"
        || file_name.starts_with(".env.")
        || file_name.ends_with(".pem")
        || file_name.ends_with(".key")
        || file_name == "credentials.json"
        || file_name.contains("secret")
        || normalized.ends_with("/.git/config")
        || normalized == ".git/config"
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditorLayerUpdate {
    pub file_path: String,
    pub layer_id: String,
    #[serde(default)]
    pub decorations: Vec<EditorDecoration>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenFileRequest {
    pub path: String,
    #[serde(default)]
    pub line: Option<u32>,
    #[serde(default)]
    pub content: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_toml_roundtrip_and_validation() {
        let raw = r##"
id = "acp-chat-go"
name = "ACP AI Chat"
version = "0.1.0"

[permissions]
themes = true
settings = true
menus = true
panels = true
tool_runners = ["agy"]

[[themes]]
id = "acp-midnight"
name = "ACP Midnight"
base = "orbit"
accent = "#38bdf8"

[[settings]]
key = "agent_model"
label = "Model"
kind = { type = "string" }
default = "default"

[[menus]]
menu = "Tools"
label = "Open ACP AI Chat"
command = "acp.open_chat"
shortcut = "Cmd+Shift+A"

[[panels]]
id = "acp-chat"
title = "AI Chat (ACP)"
default_stack = "right"
"##;
        let m = PluginManifest::from_toml(raw).unwrap();
        assert_eq!(m.id, "acp-chat-go");
        assert_eq!(m.wasm_path, "plugin.wasm");
        assert_eq!(m.permissions.tool_runners, vec!["agy"]);
        assert_eq!(m.themes.len(), 1);
        assert_eq!(m.panels[0].closeable, true);

        let bad = raw.replace("#38bdf8", "not-a-color");
        assert!(PluginManifest::from_toml(&bad).is_err());
    }

    #[test]
    fn ui_node_json_and_node_count() {
        let tree = UiNode::Column {
            gap: Some(8.0),
            pad: Some(10.0),
            children: vec![
                UiNode::Toolbar {
                    children: vec![
                        UiNode::Badge {
                            text: "ACP".into(),
                            tone: Tone::Neutral,
                        },
                        UiNode::Button {
                            id: "send".into(),
                            label: "Send".into(),
                            primary: true,
                            disabled: false,
                            tone: Tone::Accent,
                            tooltip: None,
                        },
                    ],
                },
                UiNode::StatusBar {
                    left: "Connected".into(),
                    right: "agy acp".into(),
                },
            ],
        };
        assert_eq!(tree.count_nodes(), 5);
        let json = serde_json::to_string(&tree).unwrap();
        let decoded: UiNode = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, tree);
    }

    #[test]
    fn ui_node_builders_and_lsp_dap_language_validation() {
        let built = UiNode::column(
            8.0,
            10.0,
            vec![
                UiNode::toolbar(vec![
                    UiNode::badge("Go"),
                    UiNode::primary_button("run", "Run"),
                ]),
                UiNode::status_bar("Ready", "gopls"),
            ],
        );
        assert_eq!(built.count_nodes(), 5);
        assert_eq!(host_error::describe(host_error::PERMISSION_DENIED), "permission denied by plugin.toml");

        let bad_lsp = r#"
id = "bad-lsp"
name = "Bad LSP"
version = "0.1.0"
[[lsp_servers]]
id = ""
language_id = "go"
command = "gopls"
"#;
        assert!(PluginManifest::from_toml(bad_lsp).is_err());

        let bad_lang = r#"
id = "bad-lang"
name = "Bad Lang"
version = "0.1.0"
[[languages]]
id = "go"
extensions = []
"#;
        assert!(PluginManifest::from_toml(bad_lang).is_err());
    }

    #[test]
    fn theme_layout_bevels_and_new_ui_nodes_validate_and_roundtrip() {
        let raw = r##"
id = "full-theme-test"
name = "Full Theme Test"
version = "0.1.0"
[permissions]
themes = true
[[themes]]
id = "retro-custom"
name = "Retro Custom"
base = "retro"
bg_header_active = "#000080"
bg_hover = "#d4d4d4"
bg_elevated = "#e0e0e0"
bg_console = "#000000"
text_muted = "#444444"
text_header_active = "#ffffff"
text_editor = "#000000"
text_console = "#00ff00"
success = "#006400"
warning = "#804000"
danger = "#aa0000"
info = "#000080"
drop_zone = "#00008033"
close_hover = "#ff0000"
splitter_grip = "#333333aa"
[themes.layout]
tab_height = 34.0
splitter_size = 6.0
radius_panel = 0.0
radius_inner = 2.0
stack_border_width = 2.0
tab_gap = 2.0
tab_pill_rounded = false
tab_show_active_bar = true
header_highlight_active = true
font_family = "Courier New"
mono_font_family = "Menlo"
"##;
        let m = PluginManifest::from_toml(raw).expect("valid full theme manifest");
        let lay = m.themes[0].layout.as_ref().expect("layout present");
        assert_eq!(lay.radius_inner, Some(2.0));
        assert_eq!(lay.header_highlight_active, Some(true));

        let bad_radius = raw.replace("radius_inner = 2.0", "radius_inner = 99.0");
        assert!(PluginManifest::from_toml(&bad_radius).is_err());

        let tree = UiNode::column(
            6.0,
            8.0,
            vec![
                UiNode::color_picker("pick-accent", "#7c9cff", Some("Accent")),
                UiNode::switch("flag-pill", "Rounded Pill Tabs", true),
                UiNode::slider("num-radius", 8.0, 0.0, 28.0, Some(1.0), Some("Inner Radius"), Some("px")),
                UiNode::text_area(
                    "notes-area",
                    "hello",
                    "Write notes...",
                    Some("Save"),
                    Some("composer"),
                    Some(true),
                    Some(2),
                    Some(6),
                    Some(true),
                ),
            ],
        );
        assert_eq!(tree.count_nodes(), 5);
        let json = serde_json::to_string(&tree).unwrap();
        assert!(json.contains("\"type\":\"text_area\""));
        let decoded: UiNode = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, tree);
    }

    #[test]
    fn active_context_backward_compat_and_agent_handoff_roundtrip() {
        let legacy = r#"{"workspace_root":"/tmp/ws","active_file":"/tmp/ws/a.rs"}"#;
        let decoded: ActiveContext = serde_json::from_str(legacy).expect("legacy ActiveContext");
        assert_eq!(decoded.workspace_root, "/tmp/ws");
        assert_eq!(decoded.active_file.as_deref(), Some("/tmp/ws/a.rs"));
        assert!(decoded.cursor_line.is_none());
        assert!(decoded.cursor_col.is_none());
        assert!(decoded.selection_snippet.is_none());
        assert!(decoded.active_panel.is_none());
        assert!(decoded.active_theme.is_none());
        assert!(decoded.latest_layout_snapshot.is_none());
        assert!(decoded.latest_screenshot.is_none());

        let rich = ActiveContext {
            workspace_root: "/tmp/ws".into(),
            active_file: Some("/tmp/ws/src/main.rs".into()),
            mcp_servers: Vec::new(),
            cursor_line: Some(42),
            cursor_col: Some(7),
            selection_snippet: Some("let x = 1;".into()),
            active_panel: Some("Code View (file_editor)".into()),
            active_theme: Some("Orbit (orbit)".into()),
            latest_layout_snapshot: Some(".tul-plan/snapshots/layout-123.json".into()),
            latest_screenshot: Some(".tul-plan/snapshots/screenshot-123.png".into()),
        };
        let rich_json = serde_json::to_string(&rich).unwrap();
        let rich_back: ActiveContext = serde_json::from_str(&rich_json).unwrap();
        assert_eq!(rich_back, rich);

        let handoff = AgentHandoffRequest {
            prompt: "Investigate T-178".into(),
            open_agent_panel: true,
        };
        let h_json = serde_json::to_string(&handoff).unwrap();
        let h_back: AgentHandoffRequest = serde_json::from_str(&h_json).unwrap();
        assert_eq!(h_back, handoff);

        let fp = UiNode::font_picker("tok-mono", "JetBrains Mono", Some("Mono"), Some("Menlo"));
        let fp_json = serde_json::to_string(&fp).unwrap();
        assert!(fp_json.contains("\"type\":\"font_picker\""));
        let fp_back: UiNode = serde_json::from_str(&fp_json).unwrap();
        assert_eq!(fp_back, fp);
    }
}
