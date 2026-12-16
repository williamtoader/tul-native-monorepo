use gpui_kit::{
    div, px, Div, FontWeight, IntoElement, ParentElement, SharedString, Styled,
};
use tul_gpui::Theme;

use crate::tokens::{GAP_M, GAP_S, PAD};

pub fn v_divider(theme: &Theme) -> Div {
    div().w(px(1.0)).h(px(16.0)).bg(theme.border).flex_none()
}

pub fn h_divider(theme: &Theme) -> Div {
    div().h(px(1.0)).w_full().bg(theme.border).flex_none()
}

pub fn section_heading(title: impl Into<SharedString>, theme: &Theme) -> Div {
    div()
        .text_size(px(11.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.text_secondary)
        .child(title.into())
}

pub fn section(
    title: impl Into<SharedString>,
    theme: &Theme,
    body: impl IntoElement,
) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(GAP_S))
        .child(section_heading(title, theme))
        .child(body)
}

pub fn panel_toolbar(theme: &Theme) -> Div {
    div()
        .flex_none()
        .px(px(PAD))
        .py(px(6.0))
        .bg(theme.bg_tab)
        .border_b_1()
        .border_color(theme.border)
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(GAP_M))
}

pub fn status_bar(theme: &Theme) -> Div {
    div()
        .flex_none()
        .h(px(24.0))
        .px(px(PAD))
        .bg(theme.bg_tab)
        .border_t_1()
        .border_color(theme.border)
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(GAP_M))
        .text_size(px(11.0))
        .text_color(theme.text_secondary)
}

/// Horizontal key-value row with `.flex_none()` to prevent Taffy zero-height collapse in scroll columns.
pub fn inspector_row(
    label: impl Into<SharedString>,
    value: impl IntoElement,
    theme: &Theme,
) -> Div {
    div()
        .flex_none()
        .w_full()
        .min_h(px(24.0))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(GAP_M))
        .child(
            div()
                .text_size(px(11.5))
                .text_color(theme.text_secondary)
                .child(label.into()),
        )
        .child(value)
}
