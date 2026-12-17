use gpui_kit::{
    div, px, rgba, Div, InteractiveElement, MouseButton, SharedString, Stateful, Styled,
};
use tul_gpui::Theme;

use crate::tokens::RADIUS_LG;

pub fn modal_backdrop(id: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id.into())
        .occlude()
        .absolute()
        .inset_0()
        .bg(rgba(0x0000007a))
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .flex()
        .items_center()
        .justify_center()
}

pub fn modal_shell(width_px: f32, theme: &Theme) -> Div {
    div()
        .occlude()
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .w(px(width_px))
        .max_w_full()
        .rounded(px(RADIUS_LG))
        .bg(theme.bg_panel)
        .border_1()
        .border_color(theme.border)
        .flex()
        .flex_col()
        .overflow_hidden()
}

pub fn palette_shell(width_px: f32, theme: &Theme) -> Div {
    div()
        .occlude()
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .w(px(width_px))
        .max_w_full()
        .rounded(px(RADIUS_LG))
        .bg(theme.bg_panel)
        .border_1()
        .border_color(theme.accent)
        .flex()
        .flex_col()
        .overflow_hidden()
}
