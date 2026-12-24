use std::sync::OnceLock;

use gpui_kit::{rgba, App, FontFallbacks, Hsla, SharedString};

/// Ordered UI font fallback chain tuned for Linux desktops (Ubuntu, GNOME/Fedora, Arch, KDE)
/// as well as cross-platform environments when a theme's primary UI font is unavailable.
pub const LINUX_UI_FONT_FALLBACKS: &[&str] = &[
    "Inter",
    "Ubuntu",
    "Cantarell",
    "Adwaita Sans",
    "Noto Sans",
    "DejaVu Sans",
    "Liberation Sans",
    "IBM Plex Sans",
    "Roboto",
    ".SystemUIFont",
];

/// Ordered monospace font fallback chain tuned for Linux desktops and developer setups
/// when a theme's primary monospace font (e.g. macOS Menlo) is unavailable.
pub const LINUX_MONO_FONT_FALLBACKS: &[&str] = &[
    "JetBrains Mono",
    "Fira Code",
    "Ubuntu Mono",
    "Adwaita Mono",
    "Noto Sans Mono",
    "DejaVu Sans Mono",
    "Liberation Mono",
    "Hack",
    "Source Code Pro",
    "IBM Plex Mono",
    "Cascadia Mono",
    "Droid Sans Mono",
    "Menlo",
    "Monaco",
    "Courier New",
];

/// Ordered glyph/symbol/emoji fallback fonts for Linux to prevent missing-glyph boxes
/// (Nerd Font / Powerline PUA icons, Unicode symbols, and color emoji).
pub const LINUX_GLYPH_FALLBACKS: &[&str] = &[
    "Symbols Nerd Font Mono",
    "Symbols Nerd Font",
    "Noto Sans Symbols 2",
    "Noto Sans Symbols",
    "DejaVu Sans Mono",
    "DejaVu Sans",
    "Noto Color Emoji",
];

/// Platform-appropriate ultimate UI font fallback when no installed font list is available.
pub fn default_ui_font_fallback() -> &'static str {
    if cfg!(target_os = "linux") {
        "DejaVu Sans"
    } else {
        ".SystemUIFont"
    }
}

/// Platform-appropriate ultimate monospace font fallback when no installed font list is available.
pub fn default_mono_font_fallback() -> &'static str {
    if cfg!(target_os = "linux") {
        "DejaVu Sans Mono"
    } else {
        "Menlo"
    }
}

/// Process-wide cached list of installed system font family names.
pub fn cached_installed_fonts(cx: &App) -> &'static [String] {
    static INSTALLED_FONTS: OnceLock<Vec<String>> = OnceLock::new();
    INSTALLED_FONTS
        .get_or_init(|| cx.text_system().all_font_names())
        .as_slice()
}

/// Resolve `configured` against `available` system font families, falling back through
/// `fallbacks` in order before returning `ultimate_default`.
pub fn resolve_installed_font(
    configured: &str,
    fallbacks: &[&str],
    available: &[String],
    ultimate_default: &str,
) -> String {
    let trimmed = configured.trim();
    if available.is_empty() {
        return if trimmed.is_empty() {
            ultimate_default.to_string()
        } else {
            trimmed.to_string()
        };
    }
    if !trimmed.is_empty()
        && let Some(exact) = available.iter().find(|f| f.eq_ignore_ascii_case(trimmed))
    {
        return exact.clone();
    }
    for cand in fallbacks {
        if let Some(found) = available.iter().find(|f| f.eq_ignore_ascii_case(cand)) {
            return found.clone();
        }
    }
    if !trimmed.is_empty() {
        trimmed.to_string()
    } else {
        ultimate_default.to_string()
    }
}

/// Resolve a UI font family against installed system fonts with Linux-friendly fallbacks.
pub fn resolve_ui_font(configured: &str, available: &[String]) -> String {
    resolve_installed_font(
        configured,
        LINUX_UI_FONT_FALLBACKS,
        available,
        default_ui_font_fallback(),
    )
}

/// Resolve a monospace font family against installed system fonts with Linux-friendly fallbacks.
pub fn resolve_mono_font(configured: &str, available: &[String]) -> String {
    resolve_installed_font(
        configured,
        LINUX_MONO_FONT_FALLBACKS,
        available,
        default_mono_font_fallback(),
    )
}

/// Build a [`FontFallbacks`] chain containing installed Linux glyph, symbol, and emoji fonts.
pub fn linux_glyph_fallbacks(available: &[String]) -> Option<FontFallbacks> {
    if available.is_empty() {
        if cfg!(target_os = "linux") {
            return Some(FontFallbacks::from_fonts(
                LINUX_GLYPH_FALLBACKS
                    .iter()
                    .map(|s| (*s).to_string())
                    .collect(),
            ));
        }
        return None;
    }
    let mut matched = Vec::new();
    for cand in LINUX_GLYPH_FALLBACKS {
        if let Some(found) = available.iter().find(|f| f.eq_ignore_ascii_case(cand))
            && !matched.iter().any(|m: &String| m.eq_ignore_ascii_case(found))
        {
            matched.push(found.clone());
        }
    }
    if matched.is_empty() {
        None
    } else {
        Some(FontFallbacks::from_fonts(matched))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ThemeId {
    #[default]
    Orbit,
    Executive,
    Nordic,
    Cyber,
    Light,
    Retro,
}

impl ThemeId {
    pub const ALL: [ThemeId; 6] = [
        ThemeId::Orbit,
        ThemeId::Executive,
        ThemeId::Nordic,
        ThemeId::Cyber,
        ThemeId::Light,
        ThemeId::Retro,
    ];

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Orbit => "Orbit Workstation",
            Self::Executive => "Executive Workstation",
            Self::Nordic => "Industrial Graphite",
            Self::Cyber => "Phosphor Terminal",
            Self::Light => "Pro Light",
            Self::Retro => "90's Workstation",
        }
    }

    pub fn css_class(self) -> &'static str {
        match self {
            Self::Orbit => "theme-orbit",
            Self::Executive => "theme-executive",
            Self::Nordic => "theme-nordic",
            Self::Cyber => "theme-cyber",
            Self::Light => "theme-light",
            Self::Retro => "theme-retro",
        }
    }

    pub fn is_light(self) -> bool {
        matches!(self, Self::Light | Self::Retro)
    }
}

#[derive(Clone, Debug)]
pub struct EditorChromeTheme {
    pub gutter_bg: Hsla,
    pub gutter_fg: Hsla,
    pub gutter_active_fg: Hsla,
    pub active_line_bg: Hsla,
    pub selection_bg: Hsla,
    pub cursor: Hsla,
    pub matching_bracket_bg: Hsla,
    pub indent_guide: Hsla,
    pub inlay_hint_fg: Hsla,
    pub blame_fg: Hsla,
    pub diff_added_bg: Hsla,
    pub diff_removed_bg: Hsla,
    pub diff_modified_bg: Hsla,
    pub diag_error: Hsla,
    pub diag_warning: Hsla,
    pub diag_info: Hsla,
    pub diag_hint: Hsla,
}

impl EditorChromeTheme {
    pub fn from_id(id: ThemeId) -> Self {
        match id {
            ThemeId::Orbit => Self {
                gutter_bg: rgba(0x070a10ff).into(),
                gutter_fg: rgba(0x5b6782ff).into(),
                gutter_active_fg: rgba(0xcbd5e1ff).into(),
                active_line_bg: rgba(0x131a28ff).into(),
                selection_bg: rgba(0x7c9cff44).into(),
                cursor: rgba(0x7c9cffff).into(),
                matching_bracket_bg: rgba(0x7c9cff33).into(),
                indent_guide: rgba(0xffffff14).into(),
                inlay_hint_fg: rgba(0x78849eff).into(),
                blame_fg: rgba(0x64748bff).into(),
                diff_added_bg: rgba(0x22c55e24).into(),
                diff_removed_bg: rgba(0xef444424).into(),
                diff_modified_bg: rgba(0x60a5fa22).into(),
                diag_error: rgba(0xf87171ff).into(),
                diag_warning: rgba(0xfbbf24ff).into(),
                diag_info: rgba(0x60a5faff).into(),
                diag_hint: rgba(0x34d399ff).into(),
            },
            ThemeId::Executive => Self {
                gutter_bg: rgba(0x1c2028ff).into(),
                gutter_fg: rgba(0x6b7688ff).into(),
                gutter_active_fg: rgba(0xd8e0ecff).into(),
                active_line_bg: rgba(0x2a303cff).into(),
                selection_bg: rgba(0x5b8def44).into(),
                cursor: rgba(0x5b8defff).into(),
                matching_bracket_bg: rgba(0x5b8def33).into(),
                indent_guide: rgba(0xffffff14).into(),
                inlay_hint_fg: rgba(0x7c879bff).into(),
                blame_fg: rgba(0x6e788aff).into(),
                diff_added_bg: rgba(0x22c55e22).into(),
                diff_removed_bg: rgba(0xef444422).into(),
                diff_modified_bg: rgba(0x5b8def22).into(),
                diag_error: rgba(0xf87171ff).into(),
                diag_warning: rgba(0xfbbf24ff).into(),
                diag_info: rgba(0x60a5faff).into(),
                diag_hint: rgba(0x34d399ff).into(),
            },
            ThemeId::Nordic => Self {
                gutter_bg: rgba(0x0a0b0eff).into(),
                gutter_fg: rgba(0x5a6370ff).into(),
                gutter_active_fg: rgba(0xcfd6e0ff).into(),
                active_line_bg: rgba(0x14181eff).into(),
                selection_bg: rgba(0x0cbaba3d).into(),
                cursor: rgba(0x0cbabaff).into(),
                matching_bracket_bg: rgba(0x0cbaba33).into(),
                indent_guide: rgba(0xffffff14).into(),
                inlay_hint_fg: rgba(0x6b7585ff).into(),
                blame_fg: rgba(0x5e6775ff).into(),
                diff_added_bg: rgba(0x22c55e22).into(),
                diff_removed_bg: rgba(0xef444422).into(),
                diff_modified_bg: rgba(0x0cbaba22).into(),
                diag_error: rgba(0xf87171ff).into(),
                diag_warning: rgba(0xfbbf24ff).into(),
                diag_info: rgba(0x38bdf8ff).into(),
                diag_hint: rgba(0x34d399ff).into(),
            },
            ThemeId::Cyber => Self {
                gutter_bg: rgba(0x020202ff).into(),
                gutter_fg: rgba(0xb4691eff).into(),
                gutter_active_fg: rgba(0xfcd34dff).into(),
                active_line_bg: rgba(0x1a1204ff).into(),
                selection_bg: rgba(0xf59e0b44).into(),
                cursor: rgba(0xfbbf24ff).into(),
                matching_bracket_bg: rgba(0xf59e0b33).into(),
                indent_guide: rgba(0xf59e0b24).into(),
                inlay_hint_fg: rgba(0xc97b24ff).into(),
                blame_fg: rgba(0xb4691eff).into(),
                diff_added_bg: rgba(0x4ade8026).into(),
                diff_removed_bg: rgba(0xf8717126).into(),
                diff_modified_bg: rgba(0xf59e0b26).into(),
                diag_error: rgba(0xf87171ff).into(),
                diag_warning: rgba(0xfbbf24ff).into(),
                diag_info: rgba(0x38bdf8ff).into(),
                diag_hint: rgba(0x4ade80ff).into(),
            },
            ThemeId::Light => Self {
                gutter_bg: rgba(0xf8fafcff).into(),
                gutter_fg: rgba(0x94a3b8ff).into(),
                gutter_active_fg: rgba(0x334155ff).into(),
                active_line_bg: rgba(0xf1f5f9ff).into(),
                selection_bg: rgba(0x2563eb2e).into(),
                cursor: rgba(0x2563ebff).into(),
                matching_bracket_bg: rgba(0x2563eb26).into(),
                indent_guide: rgba(0x0f172a14).into(),
                inlay_hint_fg: rgba(0x64748bff).into(),
                blame_fg: rgba(0x94a3b8ff).into(),
                diff_added_bg: rgba(0x16a34a20).into(),
                diff_removed_bg: rgba(0xdc262620).into(),
                diff_modified_bg: rgba(0x2563eb1e).into(),
                diag_error: rgba(0xb91c1cff).into(),
                diag_warning: rgba(0xb45309ff).into(),
                diag_info: rgba(0x1d4ed8ff).into(),
                diag_hint: rgba(0x15803dff).into(),
            },
            ThemeId::Retro => Self {
                gutter_bg: rgba(0xe8e8e8ff).into(),
                gutter_fg: rgba(0x606060ff).into(),
                gutter_active_fg: rgba(0x000000ff).into(),
                active_line_bg: rgba(0xe8eef8ff).into(),
                selection_bg: rgba(0x00008033).into(),
                cursor: rgba(0x000000ff).into(),
                matching_bracket_bg: rgba(0x00008026).into(),
                indent_guide: rgba(0x80808040).into(),
                inlay_hint_fg: rgba(0x555555ff).into(),
                blame_fg: rgba(0x666666ff).into(),
                diff_added_bg: rgba(0x00800022).into(),
                diff_removed_bg: rgba(0xaa000022).into(),
                diff_modified_bg: rgba(0x00008022).into(),
                diag_error: rgba(0xaa0000ff).into(),
                diag_warning: rgba(0x804000ff).into(),
                diag_info: rgba(0x000080ff).into(),
                diag_hint: rgba(0x006400ff).into(),
            },
        }
    }
}

#[derive(Clone, Debug)]
pub struct SyntaxPalette {
    pub comment: Hsla,
    pub comment_doc: Hsla,
    pub keyword: Hsla,
    pub string: Hsla,
    pub string_escape: Hsla,
    pub number: Hsla,
    pub boolean: Hsla,
    pub constant: Hsla,
    pub function: Hsla,
    pub method: Hsla,
    pub type_name: Hsla,
    pub type_builtin: Hsla,
    pub variable: Hsla,
    pub parameter: Hsla,
    pub property: Hsla,
    pub field: Hsla,
    pub operator: Hsla,
    pub punctuation: Hsla,
    pub attribute: Hsla,
    pub macro_name: Hsla,
    pub tag: Hsla,
    pub namespace: Hsla,
    pub lifetime: Hsla,
}

impl SyntaxPalette {
    pub fn from_id(id: ThemeId) -> Self {
        match id {
            ThemeId::Orbit => Self {
                comment: rgba(0x7886a3ff).into(),
                comment_doc: rgba(0x8fa0bfff).into(),
                keyword: rgba(0xc792eaff).into(),
                string: rgba(0x86efacff).into(),
                string_escape: rgba(0x38bdf8ff).into(),
                number: rgba(0xfb923cff).into(),
                boolean: rgba(0xf97316ff).into(),
                constant: rgba(0xfbbf24ff).into(),
                function: rgba(0x7aa2f7ff).into(),
                method: rgba(0x5ccfe6ff).into(),
                type_name: rgba(0x2dd4bfff).into(),
                type_builtin: rgba(0x5eead4ff).into(),
                variable: rgba(0xe6edf7ff).into(),
                parameter: rgba(0xfda4afff).into(),
                property: rgba(0xa5b4fcff).into(),
                field: rgba(0x93c5fdff).into(),
                operator: rgba(0x7dd3fcff).into(),
                punctuation: rgba(0x8b9bb4ff).into(),
                attribute: rgba(0xfde047ff).into(),
                macro_name: rgba(0xf472b6ff).into(),
                tag: rgba(0xf87171ff).into(),
                namespace: rgba(0xb4befeff).into(),
                lifetime: rgba(0xfb7185ff).into(),
            },
            ThemeId::Executive => Self {
                comment: rgba(0x8492a8ff).into(),
                comment_doc: rgba(0x9aa8beff).into(),
                keyword: rgba(0xc49bffff).into(),
                string: rgba(0x7bd88fff).into(),
                string_escape: rgba(0x56c8e8ff).into(),
                number: rgba(0xf0a462ff).into(),
                boolean: rgba(0xed8954ff).into(),
                constant: rgba(0xe8c66bff).into(),
                function: rgba(0x6cb2ffff).into(),
                method: rgba(0x5cc8e6ff).into(),
                type_name: rgba(0x4fd1c5ff).into(),
                type_builtin: rgba(0x76e0d6ff).into(),
                variable: rgba(0xedf2f7ff).into(),
                parameter: rgba(0xf2a2a2ff).into(),
                property: rgba(0x98c6f2ff).into(),
                field: rgba(0xa8d0f5ff).into(),
                operator: rgba(0x84d4f0ff).into(),
                punctuation: rgba(0x9aa5b8ff).into(),
                attribute: rgba(0xebd06eff).into(),
                macro_name: rgba(0xf07eb8ff).into(),
                tag: rgba(0xf07c7cff).into(),
                namespace: rgba(0xa9b4f5ff).into(),
                lifetime: rgba(0xf290a0ff).into(),
            },
            ThemeId::Nordic => Self {
                comment: rgba(0x738096ff).into(),
                comment_doc: rgba(0x8b9ab2ff).into(),
                keyword: rgba(0x88a8d8ff).into(),
                string: rgba(0xa3be8cff).into(),
                string_escape: rgba(0x0cbabaff).into(),
                number: rgba(0xc49bc4ff).into(),
                boolean: rgba(0xdf8d72ff).into(),
                constant: rgba(0xebcb8bff).into(),
                function: rgba(0x7dc4e4ff).into(),
                method: rgba(0x22d3eeff).into(),
                type_name: rgba(0x4fd1c5ff).into(),
                type_builtin: rgba(0x76e0d6ff).into(),
                variable: rgba(0xe2e8f0ff).into(),
                parameter: rgba(0xf0b899ff).into(),
                property: rgba(0x9bb8e0ff).into(),
                field: rgba(0xb0c4deff).into(),
                operator: rgba(0x67e8f9ff).into(),
                punctuation: rgba(0x8896abff).into(),
                attribute: rgba(0xf0d399ff).into(),
                macro_name: rgba(0xd08770ff).into(),
                tag: rgba(0xd96b75ff).into(),
                namespace: rgba(0xa5b4fcff).into(),
                lifetime: rgba(0xe88c7dff).into(),
            },
            ThemeId::Cyber => Self {
                comment: rgba(0xb8732aff).into(),
                comment_doc: rgba(0xd48d3bff).into(),
                keyword: rgba(0xff6b35ff).into(),
                string: rgba(0x4ade80ff).into(),
                string_escape: rgba(0x22d3eeff).into(),
                number: rgba(0xc084fcff).into(),
                boolean: rgba(0xe879f9ff).into(),
                constant: rgba(0xfef08aff).into(),
                function: rgba(0x38bdf8ff).into(),
                method: rgba(0x67e8f9ff).into(),
                type_name: rgba(0x2dd4bfff).into(),
                type_builtin: rgba(0x5eead4ff).into(),
                variable: rgba(0xfde68aff).into(),
                parameter: rgba(0xfdba74ff).into(),
                property: rgba(0xfacc15ff).into(),
                field: rgba(0xfbbf24ff).into(),
                operator: rgba(0xfb7185ff).into(),
                punctuation: rgba(0xd99b38ff).into(),
                attribute: rgba(0xf472b6ff).into(),
                macro_name: rgba(0xe879f9ff).into(),
                tag: rgba(0xf87171ff).into(),
                namespace: rgba(0xa5b4fcff).into(),
                lifetime: rgba(0xfb7185ff).into(),
            },
            ThemeId::Light => Self {
                comment: rgba(0x64748bff).into(),
                comment_doc: rgba(0x475569ff).into(),
                keyword: rgba(0x7c3aedff).into(),
                string: rgba(0x15803dff).into(),
                string_escape: rgba(0x0284c7ff).into(),
                number: rgba(0xc2410cff).into(),
                boolean: rgba(0xb45309ff).into(),
                constant: rgba(0x9a3412ff).into(),
                function: rgba(0x1d4ed8ff).into(),
                method: rgba(0x0369a1ff).into(),
                type_name: rgba(0x0f766eff).into(),
                type_builtin: rgba(0x0e7490ff).into(),
                variable: rgba(0x0f172aff).into(),
                parameter: rgba(0x9333eaff).into(),
                property: rgba(0x0284c7ff).into(),
                field: rgba(0x0369a1ff).into(),
                operator: rgba(0x334155ff).into(),
                punctuation: rgba(0x64748bff).into(),
                attribute: rgba(0xa16207ff).into(),
                macro_name: rgba(0xbe185dff).into(),
                tag: rgba(0xb91c1cff).into(),
                namespace: rgba(0x4338caff).into(),
                lifetime: rgba(0xbe123cff).into(),
            },
            ThemeId::Retro => Self {
                comment: rgba(0x008000ff).into(),
                comment_doc: rgba(0x006400ff).into(),
                keyword: rgba(0x0000b8ff).into(),
                string: rgba(0xa31515ff).into(),
                string_escape: rgba(0x800080ff).into(),
                number: rgba(0x007070ff).into(),
                boolean: rgba(0x0000ffff).into(),
                constant: rgba(0x804000ff).into(),
                function: rgba(0x5c2d91ff).into(),
                method: rgba(0x6f2da8ff).into(),
                type_name: rgba(0x006b6bff).into(),
                type_builtin: rgba(0x005080ff).into(),
                variable: rgba(0x000000ff).into(),
                parameter: rgba(0x333333ff).into(),
                property: rgba(0x7a3e00ff).into(),
                field: rgba(0x5c3317ff).into(),
                operator: rgba(0x333333ff).into(),
                punctuation: rgba(0x4d4d4dff).into(),
                attribute: rgba(0x805000ff).into(),
                macro_name: rgba(0x990066ff).into(),
                tag: rgba(0x800000ff).into(),
                namespace: rgba(0x3b4c6bff).into(),
                lifetime: rgba(0xb00020ff).into(),
            },
        }
    }
}

#[derive(Clone, Debug)]
pub struct Theme {
    pub id: ThemeId,
    pub bg_base: Hsla,
    pub bg_panel: Hsla,
    pub bg_tab: Hsla,
    pub bg_tab_active: Hsla,
    pub bg_header: Hsla,
    pub bg_header_active: Hsla,
    pub bg_hover: Hsla,
    pub bg_elevated: Hsla,
    pub border: Hsla,
    pub border_active_stack: Hsla,
    pub text_primary: Hsla,
    pub text_secondary: Hsla,
    pub text_muted: Hsla,
    pub text_header_active: Hsla,
    pub accent: Hsla,
    pub accent_hover: Hsla,
    pub success: Hsla,
    pub warning: Hsla,
    pub danger: Hsla,
    pub info: Hsla,
    pub drop_zone: Hsla,
    pub close_hover: Hsla,
    pub bg_editor: Hsla,
    pub text_editor: Hsla,
    pub bg_console: Hsla,
    pub text_console: Hsla,
    pub splitter_grip: Hsla,
    pub tab_height: f32,
    pub splitter_size: f32,
    pub radius_panel: f32,
    pub radius_inner: f32,
    pub stack_border_width: f32,
    pub tab_gap: f32,
    pub tab_pill_rounded: bool,
    pub tab_show_active_bar: bool,
    pub header_highlight_active: bool,
    pub font_family: SharedString,
    pub mono_font_family: SharedString,
    pub editor_chrome: EditorChromeTheme,
    pub syntax: SyntaxPalette,
}

impl Theme {
    pub fn from_id(id: ThemeId) -> Self {
        match id {
            ThemeId::Orbit => Self {
                id,
                bg_base: rgba(0x070b14ff).into(),
                bg_panel: rgba(0x111622eb).into(),
                bg_tab: rgba(0xffffff09).into(),
                bg_tab_active: rgba(0xffffff1a).into(),
                bg_header: rgba(0x0a0e16c8).into(),
                bg_header_active: rgba(0x0e1420d8).into(),
                bg_hover: rgba(0xffffff12).into(),
                bg_elevated: rgba(0x181f2ef5).into(),
                border: rgba(0xffffff14).into(),
                border_active_stack: rgba(0x7c9cff40).into(),
                text_primary: rgba(0xffffffef).into(),
                text_secondary: rgba(0xb4bed29e).into(),
                text_muted: rgba(0x8b95a8cc).into(),
                text_header_active: rgba(0xffffffef).into(),
                accent: rgba(0x7c9cffff).into(),
                accent_hover: rgba(0xa8beffff).into(),
                success: rgba(0x34d399ff).into(),
                warning: rgba(0xfbbf24ff).into(),
                danger: rgba(0xf87171ff).into(),
                info: rgba(0x60a5faff).into(),
                drop_zone: rgba(0x7c9cff2e).into(),
                close_hover: rgba(0xff5a78eb).into(),
                bg_editor: rgba(0x080b12eb).into(),
                text_editor: rgba(0xffffffeb).into(),
                bg_console: rgba(0x05070cf5).into(),
                text_console: rgba(0xbed2ffd1).into(),
                splitter_grip: rgba(0xffffff26).into(),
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
                editor_chrome: EditorChromeTheme::from_id(id),
                syntax: SyntaxPalette::from_id(id),
            },
            ThemeId::Executive => Self {
                id,
                bg_base: rgba(0x1b1f26ff).into(),
                bg_panel: rgba(0x282e3af8).into(),
                bg_tab: rgba(0xffffff08).into(),
                bg_tab_active: rgba(0x424856ff).into(),
                bg_header: rgba(0x303642f5).into(),
                bg_header_active: rgba(0x363d4bf5).into(),
                bg_hover: rgba(0xffffff12).into(),
                bg_elevated: rgba(0x323947ff).into(),
                border: rgba(0xffffff10).into(),
                border_active_stack: rgba(0x5b8def55).into(),
                text_primary: rgba(0xedf2f7ff).into(),
                text_secondary: rgba(0x9aa4b2ff).into(),
                text_muted: rgba(0x7c8696ff).into(),
                text_header_active: rgba(0xedf2f7ff).into(),
                accent: rgba(0x5b8defff).into(),
                accent_hover: rgba(0x79a3ffff).into(),
                success: rgba(0x34d399ff).into(),
                warning: rgba(0xfbbf24ff).into(),
                danger: rgba(0xf87171ff).into(),
                info: rgba(0x60a5faff).into(),
                drop_zone: rgba(0x5b8def29).into(),
                close_hover: rgba(0xd64545ff).into(),
                bg_editor: rgba(0x20242dff).into(),
                text_editor: rgba(0xe8edf5ff).into(),
                bg_console: rgba(0x181c24ff).into(),
                text_console: rgba(0xc7d2e0ff).into(),
                splitter_grip: rgba(0x9aa4b255).into(),
                tab_height: 38.0,
                splitter_size: 6.0,
                radius_panel: 10.0,
                radius_inner: 7.0,
                stack_border_width: 1.0,
                tab_gap: 2.0,
                tab_pill_rounded: false,
                tab_show_active_bar: true,
                header_highlight_active: false,
                font_family: "Inter".into(),
                mono_font_family: "Menlo".into(),
                editor_chrome: EditorChromeTheme::from_id(id),
                syntax: SyntaxPalette::from_id(id),
            },
            ThemeId::Nordic => Self {
                id,
                bg_base: rgba(0x0f1115ff).into(),
                bg_panel: rgba(0x16191ee6).into(),
                bg_tab: rgba(0x12141899).into(),
                bg_tab_active: rgba(0x1e2228f0).into(),
                bg_header: rgba(0x101216d9).into(),
                bg_header_active: rgba(0x13161be0).into(),
                bg_hover: rgba(0xffffff12).into(),
                bg_elevated: rgba(0x1e232bf0).into(),
                border: rgba(0xffffff14).into(),
                border_active_stack: rgba(0x0cbabaff).into(),
                text_primary: rgba(0xe6e8ecff).into(),
                text_secondary: rgba(0x9ca3afff).into(),
                text_muted: rgba(0x6b7280ff).into(),
                text_header_active: rgba(0xe6e8ecff).into(),
                accent: rgba(0x0cbabaff).into(),
                accent_hover: rgba(0x15f0f0ff).into(),
                success: rgba(0x34d399ff).into(),
                warning: rgba(0xfbbf24ff).into(),
                danger: rgba(0xf87171ff).into(),
                info: rgba(0x38bdf8ff).into(),
                drop_zone: rgba(0x0cbaba33).into(),
                close_hover: rgba(0xf43f5ee6).into(),
                bg_editor: rgba(0x0c0d10ee).into(),
                text_editor: rgba(0xe2e8f0ff).into(),
                bg_console: rgba(0x07080af0).into(),
                text_console: rgba(0x94a3b8ff).into(),
                splitter_grip: rgba(0x9ca3af55).into(),
                tab_height: 40.0,
                splitter_size: 6.0,
                radius_panel: 12.0,
                radius_inner: 8.0,
                stack_border_width: 1.0,
                tab_gap: 2.0,
                tab_pill_rounded: false,
                tab_show_active_bar: true,
                header_highlight_active: false,
                font_family: "Inter".into(),
                mono_font_family: "Menlo".into(),
                editor_chrome: EditorChromeTheme::from_id(id),
                syntax: SyntaxPalette::from_id(id),
            },
            ThemeId::Cyber => Self {
                id,
                bg_base: rgba(0x020202ff).into(),
                bg_panel: rgba(0x080808f0).into(),
                bg_tab: rgba(0x040404f0).into(),
                bg_tab_active: rgba(0x141414ff).into(),
                bg_header: rgba(0x050505f0).into(),
                bg_header_active: rgba(0x090909ff).into(),
                bg_hover: rgba(0xf59e0b1f).into(),
                bg_elevated: rgba(0x121212ff).into(),
                border: rgba(0xf59e0b4d).into(),
                border_active_stack: rgba(0xf59e0bff).into(),
                text_primary: rgba(0xfcd34dff).into(),
                text_secondary: rgba(0xd97706ff).into(),
                text_muted: rgba(0xb45309ff).into(),
                text_header_active: rgba(0xfcd34dff).into(),
                accent: rgba(0xf59e0bff).into(),
                accent_hover: rgba(0xfbbf24ff).into(),
                success: rgba(0x4ade80ff).into(),
                warning: rgba(0xfbbf24ff).into(),
                danger: rgba(0xf87171ff).into(),
                info: rgba(0x38bdf8ff).into(),
                drop_zone: rgba(0xf59e0b40).into(),
                close_hover: rgba(0xef4444e6).into(),
                bg_editor: rgba(0x000000f0).into(),
                text_editor: rgba(0xfacc15ff).into(),
                bg_console: rgba(0x000000f5).into(),
                text_console: rgba(0xfbbf24ff).into(),
                splitter_grip: rgba(0xf59e0b66).into(),
                tab_height: 36.0,
                splitter_size: 4.0,
                radius_panel: 0.0,
                radius_inner: 0.0,
                stack_border_width: 1.0,
                tab_gap: 2.0,
                tab_pill_rounded: false,
                tab_show_active_bar: true,
                header_highlight_active: false,
                font_family: "Menlo".into(),
                mono_font_family: "Menlo".into(),
                editor_chrome: EditorChromeTheme::from_id(id),
                syntax: SyntaxPalette::from_id(id),
            },
            ThemeId::Light => Self {
                id,
                bg_base: rgba(0xf1f5f9ff).into(),
                bg_panel: rgba(0xffffffea).into(),
                bg_tab: rgba(0xf8fafcb0).into(),
                bg_tab_active: rgba(0xffffffff).into(),
                bg_header: rgba(0xffffffe0).into(),
                bg_header_active: rgba(0xffffffff).into(),
                bg_hover: rgba(0x0f172a0d).into(),
                bg_elevated: rgba(0xffffffff).into(),
                border: rgba(0x0f172a14).into(),
                border_active_stack: rgba(0x2563ebff).into(),
                text_primary: rgba(0x0f172aff).into(),
                text_secondary: rgba(0x475569ff).into(),
                text_muted: rgba(0x64748bff).into(),
                text_header_active: rgba(0x0f172aff).into(),
                accent: rgba(0x2563ebff).into(),
                accent_hover: rgba(0x1d4ed8ff).into(),
                success: rgba(0x15803dff).into(),
                warning: rgba(0xb45309ff).into(),
                danger: rgba(0xb91c1cff).into(),
                info: rgba(0x1d4ed8ff).into(),
                drop_zone: rgba(0x2563eb26).into(),
                close_hover: rgba(0xef4444ff).into(),
                bg_editor: rgba(0xfffffff2).into(),
                text_editor: rgba(0x1e293bff).into(),
                bg_console: rgba(0x1e293bf5).into(),
                text_console: rgba(0xe2e8f0ff).into(),
                splitter_grip: rgba(0x47556955).into(),
                tab_height: 44.0,
                splitter_size: 8.0,
                radius_panel: 14.0,
                radius_inner: 10.0,
                stack_border_width: 1.0,
                tab_gap: 2.0,
                tab_pill_rounded: false,
                tab_show_active_bar: true,
                header_highlight_active: false,
                font_family: "Inter".into(),
                mono_font_family: "Menlo".into(),
                editor_chrome: EditorChromeTheme::from_id(id),
                syntax: SyntaxPalette::from_id(id),
            },
            ThemeId::Retro => Self {
                id,
                bg_base: rgba(0x909090ff).into(),
                bg_panel: rgba(0xc0c0c0ff).into(),
                bg_tab: rgba(0xb0b0b0ff).into(),
                bg_tab_active: rgba(0xc0c0c0ff).into(),
                bg_header: rgba(0xb8b8b8ff).into(),
                bg_header_active: rgba(0x000080ff).into(),
                bg_hover: rgba(0xd4d4d4ff).into(),
                bg_elevated: rgba(0xd0d0d0ff).into(),
                border: rgba(0x404040ff).into(),
                border_active_stack: rgba(0x000080ff).into(),
                text_primary: rgba(0x000000ff).into(),
                text_secondary: rgba(0x222222ff).into(),
                text_muted: rgba(0x444444ff).into(),
                text_header_active: rgba(0xffffffff).into(),
                accent: rgba(0x000080ff).into(),
                accent_hover: rgba(0x0000ffff).into(),
                success: rgba(0x006400ff).into(),
                warning: rgba(0x804000ff).into(),
                danger: rgba(0xaa0000ff).into(),
                info: rgba(0x000080ff).into(),
                drop_zone: rgba(0x00008033).into(),
                close_hover: rgba(0xff0000ff).into(),
                bg_editor: rgba(0xffffffff).into(),
                text_editor: rgba(0x000000ff).into(),
                bg_console: rgba(0x000000ff).into(),
                text_console: rgba(0x00ff00ff).into(),
                splitter_grip: rgba(0x333333aa).into(),
                tab_height: 32.0,
                splitter_size: 8.0,
                radius_panel: 0.0,
                radius_inner: 0.0,
                stack_border_width: 2.0,
                tab_gap: 2.0,
                tab_pill_rounded: false,
                tab_show_active_bar: false,
                header_highlight_active: true,
                font_family: "Courier New".into(),
                mono_font_family: "Courier New".into(),
                editor_chrome: EditorChromeTheme::from_id(id),
                syntax: SyntaxPalette::from_id(id),
            },
        }
    }

    pub fn with_accent(mut self, accent: Hsla, accent_hover: Hsla) -> Self {
        self.accent = accent;
        self.accent_hover = accent_hover;
        self
    }

    pub fn with_surfaces(mut self, bg_base: Hsla, bg_panel: Hsla, border: Hsla) -> Self {
        self.bg_base = bg_base;
        self.bg_panel = bg_panel;
        self.border = border;
        self
    }

    pub fn with_fonts(
        mut self,
        font_family: impl Into<SharedString>,
        mono_font_family: impl Into<SharedString>,
    ) -> Self {
        self.font_family = font_family.into();
        self.mono_font_family = mono_font_family.into();
        self
    }

    /// Resolve the theme's UI and monospace font families against `available` system fonts.
    pub fn with_resolved_fonts(mut self, available: &[String]) -> Self {
        self.font_family = resolve_ui_font(self.font_family.as_ref(), available).into();
        self.mono_font_family = resolve_mono_font(self.mono_font_family.as_ref(), available).into();
        self
    }

    pub fn override_tokens(mut self, f: impl FnOnce(&mut Self)) -> Self {
        f(&mut self);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_theme_overrides_preserve_preset_and_apply_tokens() {
        let custom = Theme::from_id(ThemeId::Orbit)
            .with_accent(rgba(0xff6b00ff).into(), rgba(0xff8c33ff).into())
            .with_fonts("IBM Plex Sans", "JetBrains Mono")
            .override_tokens(|t| {
                t.tab_height = 38.0;
            });
        assert_eq!(custom.id, ThemeId::Orbit);
        assert_eq!(custom.tab_height, 38.0);
        assert_eq!(custom.font_family.as_ref(), "IBM Plex Sans");
        assert_eq!(custom.mono_font_family.as_ref(), "JetBrains Mono");
    }

    #[test]
    fn resolves_missing_macos_fonts_to_linux_fallbacks() {
        let ubuntu_fonts = vec![
            "Ubuntu".to_string(),
            "Ubuntu Mono".to_string(),
            "DejaVu Sans".to_string(),
            "DejaVu Sans Mono".to_string(),
        ];
        assert_eq!(resolve_ui_font("Inter", &ubuntu_fonts), "Ubuntu");
        assert_eq!(resolve_mono_font("Menlo", &ubuntu_fonts), "Ubuntu Mono");
        assert_eq!(
            resolve_mono_font("Courier New", &ubuntu_fonts),
            "Ubuntu Mono"
        );

        let fedora_fonts = vec![
            "Cantarell".to_string(),
            "Noto Sans".to_string(),
            "Liberation Mono".to_string(),
        ];
        assert_eq!(resolve_ui_font("Inter", &fedora_fonts), "Cantarell");
        assert_eq!(resolve_mono_font("Menlo", &fedora_fonts), "Liberation Mono");
    }

    #[test]
    fn preserves_exact_installed_font_with_canonical_casing() {
        let available = vec![
            "JetBrains Mono".to_string(),
            "Ubuntu".to_string(),
            "Noto Sans".to_string(),
        ];
        assert_eq!(
            resolve_mono_font("jetbrains mono", &available),
            "JetBrains Mono"
        );
        assert_eq!(resolve_ui_font("noto sans", &available), "Noto Sans");
    }

    #[test]
    fn theme_with_resolved_fonts_updates_both_ui_and_mono() {
        let available = vec!["Noto Sans".to_string(), "DejaVu Sans Mono".to_string()];
        let theme = Theme::from_id(ThemeId::Orbit).with_resolved_fonts(&available);
        assert_eq!(theme.font_family.as_ref(), "Noto Sans");
        assert_eq!(theme.mono_font_family.as_ref(), "DejaVu Sans Mono");
    }

    #[test]
    fn linux_glyph_fallbacks_filters_to_installed_symbol_and_emoji_fonts() {
        let available = vec![
            "Ubuntu".to_string(),
            "Noto Color Emoji".to_string(),
            "DejaVu Sans Mono".to_string(),
            "Symbols Nerd Font".to_string(),
        ];
        let fb = linux_glyph_fallbacks(&available).expect("expected matching fallbacks");
        assert_eq!(
            fb.fallback_list(),
            &[
                "Symbols Nerd Font".to_string(),
                "DejaVu Sans Mono".to_string(),
                "Noto Color Emoji".to_string(),
            ]
        );
    }
}

