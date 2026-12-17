use std::collections::BTreeMap;

use gpui_kit::{px, rgba, Hsla, Rgba, Styled};
use tul_gpui::Theme;
use tul_style::{
    Align, Color, ComputedStyle, DisplayMode, FlexDir, Justify, Length, StyleEngine,
};

pub fn hsla_to_hex(color: Hsla) -> String {
    let r_col: Rgba = color.into();
    let r = (r_col.r.clamp(0.0, 1.0) * 255.0).round() as u8;
    let g = (r_col.g.clamp(0.0, 1.0) * 255.0).round() as u8;
    let b = (r_col.b.clamp(0.0, 1.0) * 255.0).round() as u8;
    let a = (r_col.a.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{r:02x}{g:02x}{b:02x}{a:02x}")
}

fn color_to_hsla(c: Color) -> Hsla {
    rgba(c.to_u32_rgba()).into()
}

pub fn theme_vars(theme: &Theme) -> BTreeMap<String, String> {
    let mut vars = BTreeMap::new();
    vars.insert("--bg-base".into(), hsla_to_hex(theme.bg_base));
    vars.insert("--bg-panel".into(), hsla_to_hex(theme.bg_panel));
    vars.insert("--bg-tab".into(), hsla_to_hex(theme.bg_tab));
    vars.insert("--bg-hover".into(), hsla_to_hex(theme.bg_hover));
    vars.insert("--bg-elevated".into(), hsla_to_hex(theme.bg_elevated));
    vars.insert("--border".into(), hsla_to_hex(theme.border));
    vars.insert("--accent".into(), hsla_to_hex(theme.accent));
    vars.insert("--success".into(), hsla_to_hex(theme.success));
    vars.insert("--warning".into(), hsla_to_hex(theme.warning));
    vars.insert("--danger".into(), hsla_to_hex(theme.danger));
    vars.insert("--info".into(), hsla_to_hex(theme.info));
    vars.insert("--text-primary".into(), hsla_to_hex(theme.text_primary));
    vars.insert("--text-secondary".into(), hsla_to_hex(theme.text_secondary));
    vars.insert("--text-muted".into(), hsla_to_hex(theme.text_muted));
    vars
}

pub fn apply_theme_vars(engine: &mut StyleEngine, theme: &Theme) {
    engine.set_vars(theme_vars(theme));
}

pub trait StyleExt: Styled + Sized {
    fn apply_style(mut self, style: &ComputedStyle) -> Self {
        if let Some(bg) = style.background {
            self = self.bg(color_to_hsla(bg));
        }
        if let Some(fg) = style.color {
            self = self.text_color(color_to_hsla(fg));
        }
        if let Some(bc) = style.border_color {
            self = self.border_color(color_to_hsla(bc));
        }
        if let Some(bw) = style.border_width {
            if bw >= 1.5 {
                self = self.border_2();
            } else if bw > 0.0 {
                self = self.border_1();
            }
        }
        if let Some(rad) = style.border_radius {
            self = self.rounded(px(rad));
        }
        if let Some(p) = style.padding {
            self = self.p(px(p));
        }
        if let Some(px_v) = style.padding_x {
            self = self.px(px(px_v));
        }
        if let Some(py_v) = style.padding_y {
            self = self.py(px(py_v));
        }
        if let Some(g) = style.gap {
            self = self.gap(px(g));
        }
        if let Some(w) = style.width {
            self = match w {
                Length::Px(v) => self.w(px(v)),
                Length::Percent(p) => self.w(gpui_kit::relative(p / 100.0)),
            };
        }
        if let Some(h) = style.height {
            self = match h {
                Length::Px(v) => self.h(px(v)),
                Length::Percent(p) => self.h(gpui_kit::relative(p / 100.0)),
            };
        }
        if let Some(mw) = style.min_width {
            self = match mw {
                Length::Px(v) => self.min_w(px(v)),
                Length::Percent(p) => self.min_w(gpui_kit::relative(p / 100.0)),
            };
        }
        if let Some(mh) = style.min_height {
            self = match mh {
                Length::Px(v) => self.min_h(px(v)),
                Length::Percent(p) => self.min_h(gpui_kit::relative(p / 100.0)),
            };
        }
        if let Some(fs) = style.font_size {
            self = self.text_size(px(fs));
        }
        if let Some(op) = style.opacity {
            self = self.opacity(op);
        }
        if let Some(DisplayMode::Flex) = style.display {
            self = self.flex();
        }
        if let Some(dir) = style.flex_direction {
            self = match dir {
                FlexDir::Row => self.flex_row(),
                FlexDir::Column => self.flex_col(),
            };
        }
        if let Some(al) = style.align_items {
            self = match al {
                Align::Start => self.items_start(),
                Align::Center => self.items_center(),
                Align::End => self.items_end(),
                Align::Stretch => self,
            };
        }
        if let Some(jc) = style.justify_content {
            self = match jc {
                Justify::Start => self.justify_start(),
                Justify::Center => self.justify_center(),
                Justify::End => self.justify_end(),
                Justify::Between => self.justify_between(),
            };
        }
        self
    }
}

impl<T: Styled + Sized> StyleExt for T {}
