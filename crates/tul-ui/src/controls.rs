use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::label::Label;
use gpui_kit::component::{Icon, Sizable as _};
use gpui_kit::{
    div, px, Div, FontWeight, ParentElement, SharedString, Styled,
};
use tul_gpui::Theme;

use crate::tokens::{GAP_M, MIN_HIT_TARGET_PX, PAD_L, RADIUS_MD, RADIUS_SM};

pub fn icon_button(
    id: impl Into<SharedString>,
    icon: IconName,
    tooltip: impl Into<SharedString>,
    active: bool,
) -> Button {
    let btn = Button::new(id.into());
    let styled = if active { btn.primary() } else { btn.ghost() };
    styled
        .xsmall()
        .min_w(px(MIN_HIT_TARGET_PX))
        .min_h(px(MIN_HIT_TARGET_PX))
        .icon(icon)
        .tooltip(tooltip.into())
}

pub fn segmented_track(theme: &Theme) -> Div {
    div()
        .p(px(2.0))
        .rounded(px(RADIUS_MD))
        .bg(theme.bg_base)
        .border_1()
        .border_color(theme.border)
        .flex()
        .flex_row()
        .items_center()
        .gap(px(2.0))
}

pub fn segmented_item(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    icon: Option<IconName>,
    active: bool,
) -> Button {
    let btn = Button::new(id.into()).xsmall().label(label.into());
    let btn = if let Some(ic) = icon {
        btn.icon(ic)
    } else {
        btn
    };
    if active {
        btn.secondary()
    } else {
        btn.ghost()
    }
}

pub fn kbd_shortcut(keys: impl Into<SharedString>, theme: &Theme) -> Div {
    div()
        .flex_none()
        .px(px(5.0))
        .py(px(1.0))
        .rounded(px(RADIUS_SM))
        .bg(theme.bg_base)
        .border_1()
        .border_color(theme.border)
        .text_size(px(10.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.text_secondary)
        .child(keys.into())
}

pub fn badge_pill(text: impl Into<SharedString>, theme: &Theme) -> Div {
    div()
        .flex_none()
        .px(px(6.0))
        .py(px(1.5))
        .rounded(px(RADIUS_SM))
        .bg(theme.bg_tab)
        .border_1()
        .border_color(theme.border)
        .text_size(px(10.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.text_secondary)
        .child(text.into())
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
        .p(px(PAD_L))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(GAP_M))
        .child(
            div()
                .flex_none()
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
                .max_w(px(360.0))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(4.0))
                .child(Label::new(title.into()).text_sm())
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(theme.text_secondary)
                        .text_center()
                        .child(subtitle.into()),
                ),
        );
    if let Some(btn) = action {
        container = container.child(btn);
    }
    container
}
