use gpui_kit::{rgba, Hsla, SharedString};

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
    pub retro_bevel_light: Option<Hsla>,
    pub retro_bevel_dark: Option<Hsla>,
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
                retro_bevel_light: None,
                retro_bevel_dark: None,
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
                retro_bevel_light: None,
                retro_bevel_dark: None,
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
                retro_bevel_light: None,
                retro_bevel_dark: None,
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
                retro_bevel_light: None,
                retro_bevel_dark: None,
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
                retro_bevel_light: None,
                retro_bevel_dark: None,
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
                text_editor: rgba(0x334155ff).into(),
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
                retro_bevel_light: Some(rgba(0xffffffff).into()),
                retro_bevel_dark: Some(rgba(0x404040ff).into()),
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
}

