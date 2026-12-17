use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, Sizable as _};
use gpui_kit::{
    deferred, div, px, AnyElement, App, CursorStyle, FontWeight, InteractiveElement,
    IntoElement, MouseButton, ParentElement, Pixels, Point, SharedString,
    StatefulInteractiveElement, Styled, TestSupportExt as _, Window,
};
use tul_gpui::Theme;

use crate::tokens::{FONT_S, FONT_XS, GAP_M, GAP_S, RADIUS_LG, RADIUS_SM};

const CONTEXT_MENU_MARGIN_PX: f32 = 8.0;
const CONTEXT_MENU_ROW_H_PX: f32 = 28.0;
const CONTEXT_MENU_SEP_H_PX: f32 = 9.0;
const CONTEXT_MENU_HEADER_H_PX: f32 = 22.0;
const CONTEXT_MENU_PAD_PX: f32 = 8.0;

#[derive(Clone)]
pub enum ContextMenuItem {
    Action {
        id: SharedString,
        label: SharedString,
        icon: Option<IconName>,
        shortcut: Option<SharedString>,
        disabled: bool,
        danger: bool,
        on_select: Rc<dyn Fn(&mut Window, &mut App)>,
    },
    Separator,
    SectionHeader(SharedString),
}

impl ContextMenuItem {
    pub fn action(
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        on_select: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self::Action {
            id: id.into(),
            label: label.into(),
            icon: None,
            shortcut: None,
            disabled: false,
            danger: false,
            on_select: Rc::new(on_select),
        }
    }

    pub fn with_icon(mut self, icon: IconName) -> Self {
        if let Self::Action { icon: slot, .. } = &mut self {
            *slot = Some(icon);
        }
        self
    }

    pub fn with_shortcut(mut self, shortcut: impl Into<SharedString>) -> Self {
        if let Self::Action { shortcut: slot, .. } = &mut self {
            let s: SharedString = shortcut.into();
            if !s.is_empty() {
                *slot = Some(s);
            }
        }
        self
    }

    pub fn with_optional_shortcut(mut self, shortcut: Option<SharedString>) -> Self {
        if let Self::Action { shortcut: slot, .. } = &mut self {
            *slot = shortcut.filter(|s| !s.is_empty());
        }
        self
    }

    pub fn with_disabled(mut self, disabled: bool) -> Self {
        if let Self::Action { disabled: slot, .. } = &mut self {
            *slot = disabled;
        }
        self
    }

    pub fn with_danger(mut self, danger: bool) -> Self {
        if let Self::Action { danger: slot, .. } = &mut self {
            *slot = danger;
        }
        self
    }

    pub fn is_enabled_action(&self) -> bool {
        matches!(self, Self::Action { disabled: false, .. })
    }
}

#[derive(Clone)]
pub struct ContextMenuState {
    pub anchor: Point<Pixels>,
    pub items: Vec<ContextMenuItem>,
    pub focused_index: Option<usize>,
}

impl ContextMenuState {
    pub fn new(anchor: Point<Pixels>, items: Vec<ContextMenuItem>) -> Self {
        Self {
            anchor,
            items,
            focused_index: None,
        }
    }

    pub fn move_focus(&mut self, delta: isize) {
        if self.items.is_empty() || delta == 0 {
            return;
        }
        let len = self.items.len() as isize;
        let step = if delta > 0 { 1 } else { -1 };
        let start = match self.focused_index {
            Some(idx) => idx as isize,
            None if step > 0 => -1,
            None => 0,
        };
        for offset in 1..=len {
            let candidate = (start + step * offset).rem_euclid(len) as usize;
            if self.items[candidate].is_enabled_action() {
                self.focused_index = Some(candidate);
                return;
            }
        }
        self.focused_index = None;
    }

    pub fn active_action(&self) -> Option<Rc<dyn Fn(&mut Window, &mut App)>> {
        let idx = self.focused_index?;
        match self.items.get(idx) {
            Some(ContextMenuItem::Action {
                disabled: false,
                on_select,
                ..
            }) => Some(on_select.clone()),
            _ => None,
        }
    }
}

pub fn estimate_context_menu_size(items: &[ContextMenuItem], viewport_h: f32) -> (f32, f32) {
    let mut max_chars = 16usize;
    let mut total_h = CONTEXT_MENU_PAD_PX;
    for item in items {
        match item {
            ContextMenuItem::Action {
                label, shortcut, ..
            } => {
                let sc_len = shortcut.as_ref().map(|s| s.len() + 4).unwrap_or(0);
                max_chars = max_chars.max(label.len() + sc_len);
                total_h += CONTEXT_MENU_ROW_H_PX + 1.0;
            }
            ContextMenuItem::Separator => total_h += CONTEXT_MENU_SEP_H_PX,
            ContextMenuItem::SectionHeader(title) => {
                max_chars = max_chars.max(title.len());
                total_h += CONTEXT_MENU_HEADER_H_PX;
            }
        }
    }
    let width = ((max_chars as f32) * 7.2 + 54.0).clamp(210.0, 320.0);
    let max_allowed_h = (viewport_h - CONTEXT_MENU_MARGIN_PX * 2.0).max(80.0);
    (width, total_h.min(max_allowed_h))
}

pub fn compute_context_menu_origin(
    anchor_x: f32,
    anchor_y: f32,
    viewport_w: f32,
    viewport_h: f32,
    menu_w: f32,
    menu_h: f32,
) -> (f32, f32) {
    let max_x = (viewport_w - menu_w - CONTEXT_MENU_MARGIN_PX).max(CONTEXT_MENU_MARGIN_PX);
    let max_y = (viewport_h - menu_h - CONTEXT_MENU_MARGIN_PX).max(CONTEXT_MENU_MARGIN_PX);

    let x = if anchor_x + menu_w > viewport_w - CONTEXT_MENU_MARGIN_PX
        && anchor_x - menu_w >= CONTEXT_MENU_MARGIN_PX
    {
        anchor_x - menu_w
    } else {
        anchor_x.clamp(CONTEXT_MENU_MARGIN_PX, max_x)
    };

    let y = if anchor_y + menu_h > viewport_h - CONTEXT_MENU_MARGIN_PX
        && anchor_y - menu_h >= CONTEXT_MENU_MARGIN_PX
    {
        anchor_y - menu_h
    } else {
        anchor_y.clamp(CONTEXT_MENU_MARGIN_PX, max_y)
    };

    (x, y)
}

pub fn render_context_menu(
    state: &ContextMenuState,
    viewport: (f32, f32),
    theme: &Theme,
    on_close: Rc<dyn Fn(&mut Window, &mut App)>,
) -> AnyElement {
    let (vp_w, vp_h) = (viewport.0.max(120.0), viewport.1.max(120.0));
    let (menu_w, menu_h) = estimate_context_menu_size(&state.items, vp_h);
    let (x, y) = compute_context_menu_origin(
        f32::from(state.anchor.x),
        f32::from(state.anchor.y),
        vp_w,
        vp_h,
        menu_w,
        menu_h,
    );

    let mut card = div()
        .id("tul-context-menu")
        .test_support()
        .occlude()
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .absolute()
        .left(px(x))
        .top(px(y))
        .w(px(menu_w))
        .max_h(px(menu_h))
        .overflow_y_scroll()
        .p(px(4.0))
        .bg(theme.bg_elevated)
        .border_1()
        .border_color(theme.border)
        .rounded(px(RADIUS_LG))
        .shadow_lg()
        .flex()
        .flex_col()
        .gap(px(1.0));

    let hover_bg = theme.bg_hover;
    let active_bg = theme.bg_tab_active;

    for (idx, item) in state.items.iter().enumerate() {
        match item {
            ContextMenuItem::Separator => {
                card = card.child(
                    div()
                        .flex_none()
                        .w_full()
                        .h(px(1.0))
                        .my(px(4.0))
                        .bg(theme.border),
                );
            }
            ContextMenuItem::SectionHeader(title) => {
                card = card.child(
                    div()
                        .flex_none()
                        .h(px(CONTEXT_MENU_HEADER_H_PX))
                        .px(px(8.0))
                        .flex()
                        .items_center()
                        .text_size(px(FONT_XS))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text_muted)
                        .child(title.clone()),
                );
            }
            ContextMenuItem::Action {
                id,
                label,
                icon,
                shortcut,
                disabled,
                danger,
                on_select,
            } => {
                let is_focused = state.focused_index == Some(idx) && !*disabled;
                let text_col = if *disabled {
                    theme.text_muted
                } else if *danger {
                    theme.danger
                } else {
                    theme.text_primary
                };

                let mut row = div()
                    .id(SharedString::from(format!("ctx-menu-item-{id}")))
                    .test_support()
                    .flex_none()
                    .h(px(CONTEXT_MENU_ROW_H_PX))
                    .px(px(8.0))
                    .rounded(px(RADIUS_SM))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(GAP_M))
                    .text_size(px(FONT_S))
                    .text_color(text_col);

                if is_focused {
                    row = row.bg(active_bg);
                }

                if !*disabled {
                    let close_cb = on_close.clone();
                    let select_cb = on_select.clone();
                    row = row
                        .cursor(CursorStyle::PointingHand)
                        .hover(move |s| s.bg(hover_bg))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(move |_, window, cx| {
                            close_cb(window, cx);
                            select_cb(window, cx);
                        });
                }

                let mut left = div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(GAP_S));
                if let Some(ic) = icon {
                    left = left.child(
                        div()
                            .flex_none()
                            .w(px(14.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(Icon::new(*ic).xsmall().text_color(text_col)),
                    );
                }
                left = left.child(div().min_w_0().truncate().child(label.clone()));

                row = row.child(left);
                if let Some(sc) = shortcut {
                    row = row.child(
                        div()
                            .flex_none()
                            .text_size(px(FONT_XS))
                            .text_color(theme.text_muted)
                            .child(sc.clone()),
                    );
                }

                card = card.child(row);
            }
        }
    }

    let close_l = on_close.clone();
    let close_r = on_close;
    let backdrop = div()
        .id("tul-context-menu-backdrop")
        .test_support()
        .occlude()
        .absolute()
        .inset_0()
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            cx.stop_propagation();
            close_l(window, cx);
        })
        .on_mouse_down(MouseButton::Right, move |_, window, cx| {
            cx.stop_propagation();
            close_r(window, cx);
        })
        .child(card);

    deferred(backdrop).with_priority(5).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noop_action(id: &'static str, disabled: bool) -> ContextMenuItem {
        ContextMenuItem::action(id, id, |_, _| {}).with_disabled(disabled)
    }

    #[test]
    fn origin_clamps_within_bottom_right_viewport() {
        let (x, y) = compute_context_menu_origin(1240.0, 700.0, 1280.0, 720.0, 240.0, 220.0);
        assert!(x >= CONTEXT_MENU_MARGIN_PX);
        assert!(y >= CONTEXT_MENU_MARGIN_PX);
        assert!(x + 240.0 <= 1280.0 - CONTEXT_MENU_MARGIN_PX);
        assert!(y + 220.0 <= 720.0 - CONTEXT_MENU_MARGIN_PX);
    }

    #[test]
    fn origin_clamps_in_tiny_viewport() {
        let (x, y) = compute_context_menu_origin(180.0, 150.0, 220.0, 180.0, 210.0, 200.0);
        assert_eq!(x, CONTEXT_MENU_MARGIN_PX);
        assert_eq!(y, CONTEXT_MENU_MARGIN_PX);
    }

    #[test]
    fn move_focus_skips_separators_headers_and_disabled_items() {
        let mut state = ContextMenuState::new(
            gpui_kit::point(px(10.0), px(10.0)),
            vec![
                ContextMenuItem::SectionHeader("File".into()),
                noop_action("open", false),
                ContextMenuItem::Separator,
                noop_action("rename", true),
                noop_action("delete", false),
            ],
        );

        state.move_focus(1);
        assert_eq!(state.focused_index, Some(1));
        state.move_focus(1);
        assert_eq!(state.focused_index, Some(4));
        state.move_focus(1);
        assert_eq!(state.focused_index, Some(1));
        state.move_focus(-1);
        assert_eq!(state.focused_index, Some(4));
    }
}
