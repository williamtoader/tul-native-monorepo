use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::label::Label;
use gpui_kit::component::{Icon, Sizable as _};
use gpui_kit::{
    div, px, rgb, CursorStyle, Div, FontWeight, Hsla, InteractiveElement, IntoElement,
    ParentElement, Rgba, SharedString, Stateful, Styled,
};
use tul_gpui::Theme;

pub const GAP_XS: f32 = 4.0;
pub const GAP_S: f32 = 6.0;
pub const GAP_M: f32 = 8.0;
pub const PAD: f32 = 10.0;

pub fn section(
    title: impl Into<SharedString>,
    theme: &Theme,
    body: impl IntoElement,
) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(GAP_S))
        .child(
            div()
                .text_size(px(11.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text_secondary)
                .child(title.into()),
        )
        .child(body)
}

pub fn icon_button(
    id: impl Into<SharedString>,
    icon: IconName,
    tooltip: impl Into<SharedString>,
    active: bool,
) -> Button {
    let btn = Button::new(id.into());
    let styled = if active { btn.primary() } else { btn.ghost() };
    styled.xsmall().icon(icon).tooltip(tooltip.into())
}

pub fn contrast_check_color(color: Hsla) -> Hsla {
    let rgba: Rgba = color.into();
    if 0.299 * rgba.r + 0.587 * rgba.g + 0.114 * rgba.b > 0.6 {
        rgb(0x111827).into()
    } else {
        rgb(0xffffff).into()
    }
}

pub fn swatch_tile(
    id: impl Into<SharedString>,
    color: Hsla,
    selected: bool,
    height_px: f32,
    theme: &Theme,
) -> Stateful<Div> {
    let mut tile = div()
        .id(id.into())
        .h(px(height_px))
        .rounded(px(5.0))
        .bg(color)
        .border_2()
        .border_color(if selected { theme.accent } else { theme.border })
        .flex()
        .items_center()
        .justify_center()
        .cursor(CursorStyle::PointingHand);
    if selected {
        tile = tile.child(
            Icon::new(IconName::Check)
                .xsmall()
                .text_color(contrast_check_color(color)),
        );
    }
    tile
}

pub fn v_divider(theme: &Theme) -> Div {
    div().w(px(1.0)).h(px(16.0)).bg(theme.border).flex_none()
}

pub fn h_divider(theme: &Theme) -> Div {
    div().h(px(1.0)).w_full().bg(theme.border).flex_none()
}

pub fn empty_state(
    icon: IconName,
    title: impl Into<SharedString>,
    subtitle: impl Into<SharedString>,
    action: Option<Button>,
    theme: &Theme,
) -> Div {
    let mut container = div()
        .size_full()
        .bg(theme.bg_panel)
        .p(px(16.0))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(GAP_M))
        .child(
            div()
                .w(px(36.0))
                .h(px(36.0))
                .rounded(px(18.0))
                .bg(theme.bg_tab)
                .border_1()
                .border_color(theme.border)
                .flex()
                .items_center()
                .justify_center()
                .child(Icon::new(icon).small().text_color(theme.text_secondary)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(2.0))
                .child(Label::new(title.into()).text_sm())
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(theme.text_secondary)
                        .child(subtitle.into()),
                ),
        );
    if let Some(btn) = action {
        container = container.child(btn);
    }
    container
}
