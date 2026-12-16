use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, Sizable as _};
use gpui_kit::{
    div, px, CursorStyle, Div, Hsla, InteractiveElement, ParentElement, SharedString, Stateful,
    Styled,
};
use tul_gpui::Theme;

use crate::theme_sync::contrast_text_color;
use crate::tokens::{Density, RADIUS_SM};

/// Selectable row with `.flex_none()` baked in so scroll columns never collapse row heights to zero.
pub fn selectable_row(
    id: impl Into<SharedString>,
    selected: bool,
    density: Density,
    theme: &Theme,
) -> Stateful<Div> {
    let mut row = div()
        .id(id.into())
        .flex_none()
        .w_full()
        .min_h(px(density.row_height()))
        .px(px(density.pad_x()))
        .py(px(density.pad_y()))
        .rounded(px(RADIUS_SM))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(density.gap()))
        .cursor(CursorStyle::PointingHand);
    if selected {
        row = row.bg(theme.bg_tab).border_1().border_color(theme.accent);
    } else {
        let hover_bg = theme.bg_tab;
        row = row.hover(move |s| s.bg(hover_bg));
    }
    row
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
                .text_color(contrast_text_color(color)),
        );
    }
    tile
}
