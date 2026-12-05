use gpui_kit::{
    deferred, div, px, AnyElement, App, AppContext, Context, FontWeight, IntoElement,
    ParentElement, Pixels, Point, Render, SharedString, Styled, Window,
};
use tul_core::{ItemConfig, NodeId};

use crate::theme::Theme;

#[derive(Clone, Debug)]
pub enum TulDragPayload {
    ExistingTab {
        component_id: NodeId,
        source_stack_id: NodeId,
        title: SharedString,
    },
    External {
        config: ItemConfig,
        title: SharedString,
    },
}

impl TulDragPayload {
    pub fn title(&self) -> &SharedString {
        match self {
            Self::ExistingTab { title, .. } => title,
            Self::External { title, .. } => title,
        }
    }
}

pub struct DragGhostView;

impl Render for DragGhostView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        // Rendered via cross-window `render_drag_ghost_pill` overlay in the hovered window.
        div()
    }
}

pub fn drag_ghost(_payload: &TulDragPayload, _theme: Theme, cx: &mut App) -> gpui_kit::Entity<DragGhostView> {
    cx.new(|_| DragGhostView)
}

pub fn render_drag_ghost_pill(
    title: SharedString,
    pos: Point<Pixels>,
    theme: &Theme,
) -> AnyElement {
    let pill = div()
        .absolute()
        .left(pos.x + px(12.0))
        .top(pos.y + px(12.0))
        .px(px(14.0))
        .py(px(7.0))
        .bg(theme.bg_panel)
        .border_1()
        .border_color(theme.accent)
        .rounded(px(theme.radius_inner))
        .text_color(theme.accent)
        .text_size(px(13.0))
        .font_weight(FontWeight::MEDIUM)
        .font_family(theme.font_family.clone())
        .opacity(0.92)
        .flex()
        .items_center()
        .gap(px(8.0))
        .child("≡")
        .child(title);

    deferred(pill).with_priority(5).into_any_element()
}
