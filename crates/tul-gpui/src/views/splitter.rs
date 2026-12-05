use gpui_kit::{
    div, point, px, Bounds, CursorStyle, Entity, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Pixels, SharedString, StatefulInteractiveElement, Styled, TestSupportExt as _,
};
use tul_core::NodeId;

use crate::model::WorkspaceModel;
use crate::theme::Theme;

pub struct SplitterProps {
    pub parent_id: NodeId,
    pub prev_id: NodeId,
    pub next_id: NodeId,
    pub is_row: bool,
    pub adjacent_minimized: bool,
    pub is_active: bool,
}

pub fn render_splitter(
    props: SplitterProps,
    theme: &Theme,
    workspace: Entity<WorkspaceModel>,
) -> impl IntoElement {
    let SplitterProps {
        parent_id,
        prev_id,
        next_id,
        is_row,
        adjacent_minimized,
        is_active,
    } = props;
    let splitter_id: SharedString = format!("splitter-{}-{}", prev_id, next_id).into();
    let size_px = px(theme.splitter_size);
    let hover_bg = theme.drop_zone;
    let accent = theme.accent;
    let grip_color = if is_active {
        theme.accent
    } else {
        theme.splitter_grip
    };

    let mut el = div()
        .id(splitter_id)
        .test_support()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .focusable();

    if is_row {
        el = el.w(size_px).h_full();
    } else {
        el = el.h(size_px).w_full();
    }

    if is_active {
        el = el.bg(hover_bg);
    }

    if !adjacent_minimized {
        let cursor = if is_row {
            CursorStyle::ResizeColumn
        } else {
            CursorStyle::ResizeRow
        };
        el = el
            .cursor(cursor)
            .hover(move |s| s.bg(hover_bg));

        let ws_down = workspace.clone();
        let p_down = parent_id.clone();
        let prev_down = prev_id.clone();
        let next_down = next_id.clone();
        el = el.on_mouse_down(MouseButton::Left, move |ev, _window, cx| {
            if ev.click_count >= 2 {
                ws_down.update(cx, |ws, cx| {
                    ws.reset_splitter(&p_down, &prev_down, &next_down, cx);
                });
            } else {
                ws_down.update(cx, |ws, cx| {
                    ws.start_splitter_drag(
                        p_down.clone(),
                        prev_down.clone(),
                        next_down.clone(),
                        ev.position,
                        cx,
                    );
                });
            }
            cx.stop_propagation();
        });

        let ws_key = workspace;
        let p_key = parent_id;
        let prev_key = prev_id;
        let next_key = next_id;
        el = el.on_key_down(move |ev, _window, cx| {
            if ev.keystroke.modifiers.alt
                || ev.keystroke.modifiers.control
                || ev.keystroke.modifiers.platform
            {
                return;
            }
            let step = if ev.keystroke.modifiers.shift { 15.0 } else { 4.0 };
            let diff = match (is_row, ev.keystroke.key.as_str()) {
                (true, "left") => -step,
                (true, "right") => step,
                (false, "up") => -step,
                (false, "down") => step,
                _ => 0.0,
            };
            if diff != 0.0 {
                ws_key.update(cx, |ws, cx| {
                    let fake_origin = point(px(0.0), px(0.0));
                    ws.start_splitter_drag(
                        p_key.clone(),
                        prev_key.clone(),
                        next_key.clone(),
                        fake_origin,
                        cx,
                    );
                    let delta_pt = if is_row {
                        point(px(diff as f32), px(0.0))
                    } else {
                        point(px(0.0), px(diff as f32))
                    };
                    ws.update_splitter_drag(delta_pt, cx);
                    ws.end_splitter_drag(cx);
                });
                cx.stop_propagation();
            }
        });
    }

    if !adjacent_minimized {
        let grip = if is_row {
            div().w(px(2.0)).h(px(24.0)).rounded(px(1.0)).bg(grip_color)
        } else {
            div().h(px(2.0)).w(px(24.0)).rounded(px(1.0)).bg(grip_color)
        };
        el = el.child(if is_active {
            grip.bg(accent)
        } else {
            grip
        });
    }

    el
}

pub fn bounds_to_rect(bounds: Bounds<Pixels>) -> tul_core::Rect {
    tul_core::Rect::new(
        f32::from(bounds.origin.x),
        f32::from(bounds.origin.y),
        f32::from(bounds.size.width),
        f32::from(bounds.size.height),
    )
}
