use gpui_kit::{
    canvas, deferred, div, px, AnyElement, App, Context, CursorStyle, Entity, FocusHandle,
    Focusable, FontWeight, InteractiveElement, IntoElement, KeyDownEvent, MouseButton,
    MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Point, Render, SharedString,
    StatefulInteractiveElement, Styled, TestSupportExt as _, Window,
};
use tul_core::{DropEdge, FocusDirection, NodeId, ToastKind};

use crate::actions::{
    CancelOverlay, CloseActiveTab, FocusDown, FocusLeft, FocusRight, FocusUp, SaveLayout,
};
use crate::drag::{render_drag_ghost_pill, TulDragPayload};
use crate::model::{TabContextMenuItem, WorkspaceModel};
use crate::theme::{cached_installed_fonts, linux_glyph_fallbacks, Theme};
use crate::views::container::render_node;
use crate::views::splitter::bounds_to_rect;
use crate::views::stack::render_stack;

pub struct WorkspaceView {
    pub workspace: Entity<WorkspaceModel>,
    focus_handle: FocusHandle,
}

impl WorkspaceView {
    pub fn new(workspace: Entity<WorkspaceModel>, cx: &mut Context<Self>) -> Self {
        cx.observe(&workspace, |_, _, cx| cx.notify()).detach();
        Self {
            workspace,
            focus_handle: cx.focus_handle(),
        }
    }
}

impl Focusable for WorkspaceView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for WorkspaceView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let win_id = Some(window.window_handle().window_id());
        let (theme, root_id, maximized_stack, has_active_splitter, drop_preview, drag_cursor, context_menu, overflow_menu, toasts, bounds_cache) = {
            let ws = self.workspace.read(cx);
            (
                ws.theme(),
                ws.engine.root().cloned(),
                ws.engine.find_maximized_stack(),
                ws.active_splitter.is_some(),
                ws.active_drop_preview.clone(),
                ws.active_drag_cursor.clone(),
                ws.context_menu.clone(),
                ws.overflow_menu.clone(),
                ws.toasts.clone(),
                ws.bounds_cache.clone(),
            )
        };

        let glyph_fallbacks = linux_glyph_fallbacks(cached_installed_fonts(cx));
        let mut root = div()
            .id("tul-workspace-root")
            .size_full()
            .relative()
            .overflow_hidden()
            .bg(theme.bg_base)
            .text_color(theme.text_primary)
            .font_family(theme.font_family.clone());
        if let Some(fb) = glyph_fallbacks {
            root.text_style().font_fallbacks = Some(fb);
        }
        let mut root = root
            .key_context("TulWorkspace")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &CancelOverlay, _w, cx| {
                this.workspace
                    .update(cx, |ws, cx| ws.cancel_overlays_and_drags(cx));
            }))
            .on_action(cx.listener(|this, _: &SaveLayout, _w, cx| {
                this.workspace.update(cx, |ws, cx| ws.request_save(cx));
            }))
            .on_action(cx.listener(|this, _: &CloseActiveTab, _w, cx| {
                this.workspace.update(cx, |ws, cx| ws.close_active_tab(cx));
            }))
            .on_action(cx.listener(|this, _: &FocusLeft, _w, cx| {
                this.workspace
                    .update(cx, |ws, cx| ws.navigate_focus(FocusDirection::Left, cx));
            }))
            .on_action(cx.listener(|this, _: &FocusRight, _w, cx| {
                this.workspace
                    .update(cx, |ws, cx| ws.navigate_focus(FocusDirection::Right, cx));
            }))
            .on_action(cx.listener(|this, _: &FocusUp, _w, cx| {
                this.workspace
                    .update(cx, |ws, cx| ws.navigate_focus(FocusDirection::Up, cx));
            }))
            .on_action(cx.listener(|this, _: &FocusDown, _w, cx| {
                this.workspace
                    .update(cx, |ws, cx| ws.navigate_focus(FocusDirection::Down, cx));
            }))
            .capture_key_down(cx.listener(|this, ev: &KeyDownEvent, _w, cx| {
                if ev.keystroke.key == "escape" {
                    let has_overlay = {
                        let ws = this.workspace.read(cx);
                        ws.context_menu.is_some() || ws.overflow_menu.is_some()
                    };
                    if has_overlay {
                        this.workspace
                            .update(cx, |ws, cx| ws.cancel_overlays_and_drags(cx));
                        cx.stop_propagation();
                    }
                }
            }));

        // Global splitter mouse move & mouse up handling
        if has_active_splitter {
            root = root
                .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _w, cx| {
                    this.workspace
                        .update(cx, |ws, cx| ws.update_splitter_drag(ev.position, cx));
                }))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, _ev: &MouseUpEvent, _w, cx| {
                        this.workspace.update(cx, |ws, cx| ws.end_splitter_drag(cx));
                    }),
                );
        }

        // Handle mouse release outside source window (e.g. dropping onto a popout or cancelling)
        let ws_up_out = self.workspace.clone();
        root = root.on_mouse_up_out(MouseButton::Left, move |ev, window, cx| {
            if !ws_up_out.read(cx).has_active_drag_or_splitter() {
                return;
            }
            ws_up_out.update(cx, |ws, cx| ws.end_splitter_drag(cx));
            WorkspaceModel::finish_cross_window_drop(&ws_up_out, window, ev.position, None, cx);
        });

        // Global drag move & drop (including cross-window targeting)
        let ws_drag_move = self.workspace.clone();
        root = root.on_drag_move::<TulDragPayload>(move |ev, window, cx| {
            let payload = ev.drag(cx).clone();
            WorkspaceModel::handle_drag_move(
                &ws_drag_move,
                &payload,
                ev.event.position,
                window,
                cx,
            );
        });

        let ws_drop = self.workspace.clone();
        root = root.on_drop::<TulDragPayload>(move |payload, window, cx| {
            let pos = window.mouse_position();
            WorkspaceModel::finish_cross_window_drop(&ws_drop, window, pos, Some(payload), cx);
        });

        // Main layout content, Maximized stack, or Empty state
        if let Some(max_id) = maximized_stack {
            root = root.child(
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .p(px(6.0))
                    .bg(theme.bg_base)
                    .child(render_stack(
                        &max_id,
                        false,
                        true,
                        &theme,
                        &self.workspace,
                        window,
                        cx,
                    )),
            );
        } else if let Some(root_node_id) = root_id {
            root = root.child(
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .p(px(6.0))
                    .child(render_node(
                        &root_node_id,
                        false,
                        &theme,
                        &self.workspace,
                        window,
                        cx,
                    )),
            );
        } else {
            root = root.child(render_empty_state(&theme));
        }

        // Record root bounds
        let (ox, oy) = bounds_cache
            .borrow()
            .root_bounds
            .map(|r| (r.x, r.y))
            .unwrap_or((0.0, 0.0));
        let cache_root = bounds_cache;
        root = root.child(
            canvas(
                move |bounds, _w, _cx| {
                    cache_root.borrow_mut().root_bounds = Some(bounds_to_rect(bounds));
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        );

        // Drop indicator overlay
        if let Some(preview) = drop_preview
            && preview.window_id == win_id
        {
            root = root.child(render_drop_overlay(&preview, (ox, oy), &theme));
        }

        // Overflow dropdown overlay
        let vp = window.viewport_size();
        let viewport = (
            (f32::from(vp.width) - ox).max(1.0),
            (f32::from(vp.height) - oy).max(1.0),
        );
        if let Some(ov) = overflow_menu
            && ov.window_id == win_id
        {
            let mut anchor = ov.anchor_rect;
            anchor.x -= ox;
            anchor.y -= oy;
            root = root.child(render_overflow_overlay(
                &ov.stack_id,
                anchor,
                viewport,
                &theme,
                &self.workspace,
                cx,
            ));
        }

        // Context menu overlay
        if let Some(menu) = context_menu
            && menu.window_id == win_id
        {
            let pos = gpui_kit::point(menu.position.x - px(ox), menu.position.y - px(oy));
            root = root.child(render_context_menu_overlay(
                &menu.stack_id,
                &menu.component_id,
                pos,
                viewport,
                &theme,
                &self.workspace,
                cx,
            ));
        }

        // Toasts overlay (bottom-right)
        if !toasts.is_empty() {
            root = root.child(render_toasts_overlay(&toasts, &theme));
        }

        // Cross-window drag ghost pill
        if let Some(cursor) = drag_cursor
            && Some(cursor.window_id) == win_id
        {
            let pos = gpui_kit::point(cursor.position.x - px(ox), cursor.position.y - px(oy));
            root = root.child(render_drag_ghost_pill(cursor.title, pos, &theme));
        }

        root.into_any_element()
    }
}

pub struct PopoutWorkspaceView {
    pub workspace: Entity<WorkspaceModel>,
    pub popout_id: String,
    pub stack_id: NodeId,
    focus_handle: FocusHandle,
}

impl PopoutWorkspaceView {
    pub fn new(
        workspace: Entity<WorkspaceModel>,
        popout_id: String,
        stack_id: NodeId,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&workspace, |_, _, cx| cx.notify()).detach();
        Self {
            workspace,
            popout_id,
            stack_id,
            focus_handle: cx.focus_handle(),
        }
    }
}

impl Focusable for PopoutWorkspaceView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for PopoutWorkspaceView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let win_id = Some(window.window_handle().window_id());
        let (stack_exists, theme, drop_preview, drag_cursor, context_menu, overflow_menu) = {
            let ws = self.workspace.read(cx);
            (
                ws.engine.popouts().contains_key(&self.popout_id)
                    && ws.engine.get_stack_by_id(&self.stack_id).is_some(),
                ws.theme(),
                ws.active_drop_preview.clone(),
                ws.active_drag_cursor.clone(),
                ws.context_menu.clone(),
                ws.overflow_menu.clone(),
            )
        };

        if !stack_exists {
            window.defer(cx, |window, _cx| {
                window.remove_window();
            });
            return div().into_any_element();
        }

        let ws_move = self.workspace.clone();
        let ws_drop = self.workspace.clone();
        let ws_up_out = self.workspace.clone();

        let glyph_fallbacks = linux_glyph_fallbacks(cached_installed_fonts(cx));
        let mut root = div()
            .id(SharedString::from(format!("popout-root-{}", self.popout_id)))
            .size_full()
            .relative()
            .overflow_hidden()
            .bg(theme.bg_base)
            .text_color(theme.text_primary)
            .font_family(theme.font_family.clone());
        if let Some(fb) = glyph_fallbacks {
            root.text_style().font_fallbacks = Some(fb);
        }
        let mut root = root
            .key_context("TulWorkspace")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &CancelOverlay, _w, cx| {
                this.workspace
                    .update(cx, |ws, cx| ws.cancel_overlays_and_drags(cx));
            }))
            .on_action(cx.listener(|this, _: &SaveLayout, _w, cx| {
                this.workspace.update(cx, |ws, cx| ws.request_save(cx));
            }))
            .on_action(cx.listener(|this, _: &CloseActiveTab, _w, cx| {
                this.workspace.update(cx, |ws, cx| ws.close_active_tab(cx));
            }))
            .on_action(cx.listener(|this, _: &FocusLeft, _w, cx| {
                this.workspace
                    .update(cx, |ws, cx| ws.navigate_focus(FocusDirection::Left, cx));
            }))
            .on_action(cx.listener(|this, _: &FocusRight, _w, cx| {
                this.workspace
                    .update(cx, |ws, cx| ws.navigate_focus(FocusDirection::Right, cx));
            }))
            .on_action(cx.listener(|this, _: &FocusUp, _w, cx| {
                this.workspace
                    .update(cx, |ws, cx| ws.navigate_focus(FocusDirection::Up, cx));
            }))
            .on_action(cx.listener(|this, _: &FocusDown, _w, cx| {
                this.workspace
                    .update(cx, |ws, cx| ws.navigate_focus(FocusDirection::Down, cx));
            }))
            .capture_key_down(cx.listener(|this, ev: &KeyDownEvent, _w, cx| {
                if ev.keystroke.key == "escape" {
                    let has_overlay = {
                        let ws = this.workspace.read(cx);
                        ws.context_menu.is_some() || ws.overflow_menu.is_some()
                    };
                    if has_overlay {
                        this.workspace
                            .update(cx, |ws, cx| ws.cancel_overlays_and_drags(cx));
                        cx.stop_propagation();
                    }
                }
            }))
            .on_mouse_up_out(MouseButton::Left, move |ev, window, cx| {
                if !ws_up_out.read(cx).has_active_drag_or_splitter() {
                    return;
                }
                WorkspaceModel::finish_cross_window_drop(&ws_up_out, window, ev.position, None, cx);
            })
            .on_drag_move::<TulDragPayload>(move |ev, window, cx| {
                let payload = ev.drag(cx).clone();
                WorkspaceModel::handle_drag_move(
                    &ws_move,
                    &payload,
                    ev.event.position,
                    window,
                    cx,
                );
            })
            .on_drop::<TulDragPayload>(move |payload, window, cx| {
                let pos = window.mouse_position();
                WorkspaceModel::finish_cross_window_drop(&ws_drop, window, pos, Some(payload), cx);
            })
            .child(render_stack(
                &self.stack_id,
                true,
                true,
                &theme,
                &self.workspace,
                window,
                cx,
            ));

        if let Some(preview) = drop_preview
            && preview.window_id == win_id
        {
            root = root.child(render_drop_overlay(&preview, (0.0, 0.0), &theme));
        }

        let vp = window.viewport_size();
        let viewport = (f32::from(vp.width), f32::from(vp.height));
        if let Some(ov) = overflow_menu
            && ov.window_id == win_id
            && ov.stack_id == self.stack_id
        {
            root = root.child(render_overflow_overlay(
                &ov.stack_id,
                ov.anchor_rect,
                viewport,
                &theme,
                &self.workspace,
                cx,
            ));
        }

        if let Some(menu) = context_menu
            && menu.window_id == win_id
        {
            root = root.child(render_context_menu_overlay(
                &menu.stack_id,
                &menu.component_id,
                menu.position,
                viewport,
                &theme,
                &self.workspace,
                cx,
            ));
        }

        if let Some(cursor) = drag_cursor
            && Some(cursor.window_id) == win_id
        {
            root = root.child(render_drag_ghost_pill(
                cursor.title,
                cursor.position,
                &theme,
            ));
        }

        root.into_any_element()
    }
}

fn render_empty_state(theme: &Theme) -> AnyElement {
    div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(10.0))
        .text_color(theme.text_secondary)
        .child(
            div()
                .w(px(48.0))
                .h(px(48.0))
                .rounded(px(10.0))
                .border_2()
                .border_color(theme.border)
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(20.0))
                .child("◫"),
        )
        .child(
            div()
                .text_size(px(16.0))
                .font_weight(FontWeight::MEDIUM)
                .child("Workspace is empty"),
        )
        .child(
            div()
                .text_size(px(13.0))
                .child("Drag a component from the sidebar to get started"),
        )
        .into_any_element()
}

fn render_drop_overlay(
    preview: &crate::model::ActiveDropPreview,
    origin: (f32, f32),
    theme: &Theme,
) -> AnyElement {
    let r = preview.indicator_rect;
    let x = r.x - origin.0;
    let y = r.y - origin.1;
    let overlay = if preview.is_tab_insert {
        div()
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(r.width.max(2.0)))
            .h(px(r.height.max(2.0)))
            .bg(theme.accent)
    } else {
        div()
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(r.width))
            .h(px(r.height))
            .bg(theme.drop_zone)
            .border_2()
            .border_color(theme.accent)
            .rounded(px(theme.radius_inner))
    };

    deferred(overlay).with_priority(1).into_any_element()
}

const OVERFLOW_EDGE_MARGIN: f32 = 8.0;
const OVERFLOW_BOTTOM_MARGIN: f32 = 12.0;
const OVERFLOW_ANCHOR_GAP: f32 = 4.0;
const OVERFLOW_MIN_WIDTH: f32 = 160.0;
const OVERFLOW_PREFERRED_WIDTH: f32 = 200.0;
const OVERFLOW_MAX_WIDTH: f32 = 320.0;
const OVERFLOW_MIN_HEIGHT: f32 = 40.0;
const OVERFLOW_ITEM_HEIGHT: f32 = 30.0;
const OVERFLOW_VERTICAL_CHROME: f32 = 12.0;

#[derive(Clone, Copy, Debug, PartialEq)]
struct OverflowMenuLayout {
    left: f32,
    top: f32,
    min_width: f32,
    max_width: f32,
    max_height: f32,
}

fn compute_overflow_menu_layout(
    anchor: tul_core::Rect,
    viewport: (f32, f32),
    item_count: usize,
) -> OverflowMenuLayout {
    let vp_w = viewport.0.max(1.0);
    let vp_h = viewport.1.max(1.0);

    let usable_w = (vp_w - OVERFLOW_EDGE_MARGIN * 2.0).max(1.0);
    let min_width = OVERFLOW_MIN_WIDTH.min(usable_w);
    let preferred_w = OVERFLOW_PREFERRED_WIDTH.min(usable_w).max(min_width);
    let max_left = (vp_w - OVERFLOW_EDGE_MARGIN - preferred_w).max(OVERFLOW_EDGE_MARGIN);
    let left = (anchor.right() - preferred_w).clamp(OVERFLOW_EDGE_MARGIN, max_left);
    let max_width = (vp_w - OVERFLOW_EDGE_MARGIN - left)
        .min(OVERFLOW_MAX_WIDTH)
        .max(min_width);

    let est_h = (item_count as f32 * OVERFLOW_ITEM_HEIGHT + OVERFLOW_VERTICAL_CHROME)
        .max(OVERFLOW_MIN_HEIGHT);
    let below_top = anchor.bottom() + OVERFLOW_ANCHOR_GAP;
    let avail_below = (vp_h - OVERFLOW_BOTTOM_MARGIN - below_top).max(0.0);
    let avail_above = (anchor.y - OVERFLOW_ANCHOR_GAP - OVERFLOW_EDGE_MARGIN).max(0.0);
    let max_viewport_h = (vp_h - OVERFLOW_EDGE_MARGIN - OVERFLOW_BOTTOM_MARGIN).max(1.0);

    let (top, max_height) = if est_h <= avail_below {
        let top = below_top.max(OVERFLOW_EDGE_MARGIN);
        let max_h = (vp_h - OVERFLOW_BOTTOM_MARGIN - top)
            .min(max_viewport_h)
            .max(1.0);
        (top, max_h)
    } else if avail_above > avail_below {
        let max_h = avail_above.min(max_viewport_h).max(1.0);
        let actual_h = est_h.min(max_h);
        let top = (anchor.y - OVERFLOW_ANCHOR_GAP - actual_h).max(OVERFLOW_EDGE_MARGIN);
        (top, max_h)
    } else {
        let min_h = OVERFLOW_MIN_HEIGHT.min(max_viewport_h);
        let max_top = (vp_h - OVERFLOW_BOTTOM_MARGIN - min_h).max(OVERFLOW_EDGE_MARGIN);
        let top = below_top.clamp(OVERFLOW_EDGE_MARGIN, max_top);
        let max_h = (vp_h - OVERFLOW_BOTTOM_MARGIN - top).max(1.0);
        (top, max_h)
    };

    OverflowMenuLayout {
        left,
        top,
        min_width,
        max_width,
        max_height,
    }
}

fn render_overflow_overlay(
    stack_id: &NodeId,
    anchor: tul_core::Rect,
    viewport: (f32, f32),
    theme: &Theme,
    workspace: &Entity<WorkspaceModel>,
    cx: &App,
) -> AnyElement {
    let tabs: Vec<(usize, String, bool)> = {
        let ws = workspace.read(cx);
        let Some(stack) = ws.engine.get_stack_by_id(stack_id) else {
            return div().into_any_element();
        };
        let active_idx = stack
            .as_stack()
            .map(|s| s.active_child_index)
            .unwrap_or(0);
        stack
            .children
            .iter()
            .enumerate()
            .filter_map(|(i, cid)| {
                let title = ws
                    .engine
                    .get_component_by_id(cid)
                    .and_then(|n| n.as_component())
                    .map(|c| c.title.clone())?;
                Some((i, title, i == active_idx))
            })
            .collect()
    };

    let ws_bg = workspace.clone();
    let layout = compute_overflow_menu_layout(anchor, viewport, tabs.len());

    let mut list = div()
        .id("overflow-dropdown-scroll")
        .flex_1()
        .w_full()
        .min_h_0()
        .overflow_y_scroll()
        .overflow_x_hidden()
        .p(px(4.0))
        .flex()
        .flex_col()
        .gap(px(2.0));

    for (idx, title, is_active) in tabs {
        let ws_item = workspace.clone();
        let sid_item = stack_id.clone();
        let hover_bg = theme.bg_tab_active;
        let accent = theme.accent;
        list = list.child(
            div()
                .id(SharedString::from(format!("ov-item-{}-{}", stack_id, idx)))
                .flex_none()
                .w_full()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .truncate()
                .px(px(10.0))
                .py(px(6.0))
                .rounded(px(4.0))
                .text_size(px(13.0))
                .text_color(if is_active { accent } else { theme.text_primary })
                .cursor(CursorStyle::PointingHand)
                .hover(move |s| s.bg(hover_bg).text_color(accent))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |_, _, cx| {
                    ws_item.update(cx, |ws, cx| ws.set_active_tab(&sid_item, idx, cx));
                })
                .child(title),
        );
    }

    let menu = div()
        .id("overflow-dropdown-menu")
        .absolute()
        .left(px(layout.left))
        .top(px(layout.top))
        .min_w(px(layout.min_width))
        .max_w(px(layout.max_width))
        .max_h(px(layout.max_height))
        .overflow_hidden()
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .bg(theme.bg_panel)
        .border_1()
        .border_color(theme.border)
        .rounded(px(theme.radius_inner))
        .flex()
        .flex_col()
        .child(list);

    let backdrop = div()
        .id("overflow-backdrop")
        .absolute()
        .inset_0()
        .occlude()
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            ws_bg.update(cx, |ws, cx| {
                ws.overflow_menu = None;
                cx.notify();
                cx.refresh_windows();
            });
        })
        .child(menu);

    deferred(backdrop).with_priority(2).into_any_element()
}

fn render_context_menu_overlay(
    stack_id: &NodeId,
    comp_id: &NodeId,
    pos: Point<Pixels>,
    viewport: (f32, f32),
    theme: &Theme,
    workspace: &Entity<WorkspaceModel>,
    cx: &App,
) -> AnyElement {
    let (
        is_closeable,
        can_popout,
        can_split_right,
        can_split_down,
        has_right_tabs,
        is_maximized,
        contributor,
    ) = {
        let ws = workspace.read(cx);
        let closeable = ws
            .engine
            .get_component_by_id(comp_id)
            .and_then(|n| n.as_component())
            .is_some_and(|c| c.is_closeable);
        let stack_opt = ws.engine.get_stack_by_id(stack_id);
        let stack_data_opt = stack_opt.and_then(|n| n.as_stack());
        let popout = ws.engine.settings.enable_popout
            && stack_data_opt.is_some_and(|s| s.display_popout_button && !s.is_popout_child);
        let split_right = stack_data_opt.is_some_and(|s| s.is_edge_split_allowed(DropEdge::Right));
        let split_down = stack_data_opt.is_some_and(|s| s.is_edge_split_allowed(DropEdge::Bottom));
        let has_right = stack_opt.is_some_and(|n| {
            n.children
                .iter()
                .position(|c| c == comp_id)
                .is_some_and(|idx| idx + 1 < n.children.len())
        });
        let maximized = ws.engine.find_maximized_stack().as_ref() == Some(stack_id);
        let contributor = ws
            .tab_context_menu_contributor
            .as_ref()
            .map(|cb| cb(stack_id, comp_id, ws))
            .unwrap_or_default();
        (
            closeable,
            popout,
            split_right,
            split_down,
            has_right,
            maximized,
            contributor,
        )
    };

    let mut entries: Vec<TabContextMenuItem> = Vec::new();
    if is_closeable {
        let ws = workspace.clone();
        let cid = comp_id.clone();
        entries.push(TabContextMenuItem::Action {
            id: "ctx-close".into(),
            label: "Close Tab".into(),
            disabled: false,
            danger: false,
            on_select: std::rc::Rc::new(move |cx| {
                ws.update(cx, |ws, cx| ws.close_component(&cid, cx));
            }),
        });
    }
    {
        let ws = workspace.clone();
        let sid = stack_id.clone();
        let cid = comp_id.clone();
        entries.push(TabContextMenuItem::Action {
            id: "ctx-close-others".into(),
            label: "Close Other Tabs".into(),
            disabled: false,
            danger: false,
            on_select: std::rc::Rc::new(move |cx| {
                ws.update(cx, |ws, cx| ws.close_other_tabs(&sid, &cid, cx));
            }),
        });
    }
    {
        let ws = workspace.clone();
        let sid = stack_id.clone();
        let cid = comp_id.clone();
        entries.push(TabContextMenuItem::Action {
            id: "ctx-close-right".into(),
            label: "Close Tabs to the Right".into(),
            disabled: !has_right_tabs,
            danger: false,
            on_select: std::rc::Rc::new(move |cx| {
                ws.update(cx, |ws, cx| ws.close_tabs_to_right(&sid, &cid, cx));
            }),
        });
    }
    {
        let ws = workspace.clone();
        let sid = stack_id.clone();
        entries.push(TabContextMenuItem::Action {
            id: "ctx-close-all".into(),
            label: "Close All Tabs".into(),
            disabled: false,
            danger: false,
            on_select: std::rc::Rc::new(move |cx| {
                ws.update(cx, |ws, cx| ws.close_all_tabs(&sid, cx));
            }),
        });
    }

    if !contributor.is_empty() {
        entries.push(TabContextMenuItem::Separator);
        entries.extend(contributor);
    }

    entries.push(TabContextMenuItem::Separator);
    {
        let ws = workspace.clone();
        let sid = stack_id.clone();
        let cid = comp_id.clone();
        entries.push(TabContextMenuItem::Action {
            id: "ctx-split-right".into(),
            label: "Split Right".into(),
            disabled: !can_split_right,
            danger: false,
            on_select: std::rc::Rc::new(move |cx| {
                ws.update(cx, |ws, cx| ws.split_tab(&sid, &cid, DropEdge::Right, cx));
            }),
        });
    }
    {
        let ws = workspace.clone();
        let sid = stack_id.clone();
        let cid = comp_id.clone();
        entries.push(TabContextMenuItem::Action {
            id: "ctx-split-down".into(),
            label: "Split Down".into(),
            disabled: !can_split_down,
            danger: false,
            on_select: std::rc::Rc::new(move |cx| {
                ws.update(cx, |ws, cx| ws.split_tab(&sid, &cid, DropEdge::Bottom, cx));
            }),
        });
    }
    {
        let ws = workspace.clone();
        let sid = stack_id.clone();
        entries.push(TabContextMenuItem::Action {
            id: "ctx-toggle-maximize".into(),
            label: if is_maximized {
                "Restore Stack".into()
            } else {
                "Maximize Stack".into()
            },
            disabled: false,
            danger: false,
            on_select: std::rc::Rc::new(move |cx| {
                ws.update(cx, |ws, cx| {
                    ws.close_context_menu(cx);
                    ws.toggle_maximize(&sid, cx);
                });
            }),
        });
    }
    if can_popout {
        let ws = workspace.clone();
        let sid = stack_id.clone();
        entries.push(TabContextMenuItem::Action {
            id: "ctx-popout".into(),
            label: "Popout Stack".into(),
            disabled: false,
            danger: false,
            on_select: std::rc::Rc::new(move |cx| {
                ws.update(cx, |ws, cx| ws.close_context_menu(cx));
                WorkspaceModel::open_popout(&ws, &sid, cx);
            }),
        });
    }

    let vp_w = viewport.0.max(220.0);
    let vp_h = viewport.1.max(160.0);
    let menu_w = 216.0_f32;
    let est_h = entries
        .iter()
        .map(|e| match e {
            TabContextMenuItem::Action { .. } => 29.0_f32,
            TabContextMenuItem::Separator => 9.0_f32,
        })
        .sum::<f32>()
        + 10.0;
    let clamped_h = est_h.min((vp_h - 16.0).max(80.0));
    let raw_x = f32::from(pos.x);
    let raw_y = f32::from(pos.y);
    let clamped_x = if raw_x + menu_w > vp_w - 8.0 && raw_x - menu_w >= 8.0 {
        raw_x - menu_w
    } else {
        raw_x.clamp(8.0, (vp_w - menu_w - 8.0).max(8.0))
    };
    let clamped_y = if raw_y + clamped_h > vp_h - 8.0 && raw_y - clamped_h >= 8.0 {
        raw_y - clamped_h
    } else {
        raw_y.clamp(8.0, (vp_h - clamped_h - 8.0).max(8.0))
    };

    let mut menu = div()
        .id("tul-context-menu")
        .test_support()
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .absolute()
        .left(px(clamped_x))
        .top(px(clamped_y))
        .w(px(menu_w))
        .max_h(px(clamped_h))
        .overflow_y_scroll()
        .p(px(4.0))
        .bg(theme.bg_elevated)
        .border_1()
        .border_color(theme.border)
        .rounded(px(theme.radius_inner))
        .shadow_lg()
        .flex()
        .flex_col()
        .gap(px(1.0));

    for entry in entries {
        match entry {
            TabContextMenuItem::Separator => {
                menu = menu.child(
                    div()
                        .flex_none()
                        .w_full()
                        .h(px(1.0))
                        .my(px(4.0))
                        .bg(theme.border),
                );
            }
            TabContextMenuItem::Action {
                id,
                label,
                disabled,
                danger,
                on_select,
            } => {
                let ws_close = workspace.clone();
                menu = menu.child(tab_context_menu_item(
                    id,
                    label,
                    disabled,
                    danger,
                    theme,
                    move |cx| {
                        ws_close.update(cx, |ws, cx| ws.close_context_menu(cx));
                        on_select(cx);
                    },
                ));
            }
        }
    }

    let ws_close = workspace.clone();
    let ws_close_r = workspace.clone();
    let backdrop = div()
        .id("context-menu-backdrop")
        .test_support()
        .occlude()
        .absolute()
        .inset_0()
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            ws_close.update(cx, |ws, cx| ws.close_context_menu(cx));
        })
        .on_mouse_down(MouseButton::Right, move |_, _, cx| {
            ws_close_r.update(cx, |ws, cx| ws.close_context_menu(cx));
        })
        .child(menu);

    deferred(backdrop).with_priority(3).into_any_element()
}

fn tab_context_menu_item(
    id: SharedString,
    label: SharedString,
    disabled: bool,
    danger: bool,
    theme: &Theme,
    on_click: impl Fn(&mut App) + 'static,
) -> impl IntoElement {
    let hover_bg = theme.bg_hover;
    let text_col = if disabled {
        theme.text_muted
    } else if danger {
        theme.danger
    } else {
        theme.text_primary
    };
    let mut row = div()
        .id(id)
        .test_support()
        .flex_none()
        .px(px(10.0))
        .py(px(6.0))
        .rounded(px(4.0))
        .text_size(px(12.0))
        .text_color(text_col);
    if !disabled {
        row = row
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| s.bg(hover_bg))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(move |_, _, cx| on_click(cx));
    }
    row.child(label)
}

fn render_toasts_overlay(toasts: &[crate::model::ActiveToast], theme: &Theme) -> AnyElement {
    let mut stack = div()
        .absolute()
        .bottom(px(24.0))
        .right(px(24.0))
        .flex()
        .flex_col()
        .gap(px(10.0));

    for toast in toasts {
        let border_col = match toast.kind {
            ToastKind::Error => theme.danger,
            ToastKind::Success => theme.success,
            ToastKind::Warning => theme.warning,
            ToastKind::Info => theme.info,
        };
        let icon = match toast.kind {
            ToastKind::Error => "✕",
            ToastKind::Success => "✓",
            ToastKind::Warning => "!",
            ToastKind::Info => "i",
        };
        stack = stack.child(
            div()
                .bg(theme.bg_panel)
                .border_1()
                .border_color(theme.border)
                .rounded(px(theme.radius_inner))
                .overflow_hidden()
                .flex()
                .flex_row()
                .items_stretch()
                .child(div().w(px(4.0)).flex_none().bg(border_col))
                .child(
                    div()
                        .px(px(14.0))
                        .py(px(12.0))
                .text_color(theme.text_primary)
                .text_size(px(13.5))
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(
                    div()
                        .font_weight(FontWeight::BOLD)
                        .text_color(border_col)
                        .child(icon),
                )
                .child(toast.message.clone()),
            ),
        );
    }

    deferred(stack).with_priority(4).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overflow_menu_places_below_and_respects_bottom_margin() {
        let anchor = tul_core::Rect {
            x: 500.0,
            y: 40.0,
            width: 24.0,
            height: 24.0,
        };
        let layout = compute_overflow_menu_layout(anchor, (1280.0, 720.0), 6);
        assert_eq!(layout.top, anchor.bottom() + OVERFLOW_ANCHOR_GAP);
        assert!(layout.top + layout.max_height <= 720.0 - OVERFLOW_BOTTOM_MARGIN);
        assert!(layout.left >= OVERFLOW_EDGE_MARGIN);
        assert!(layout.left + layout.max_width <= 1280.0 - OVERFLOW_EDGE_MARGIN);
    }

    #[test]
    fn overflow_menu_constrains_tall_list_to_short_viewport_with_bottom_margin() {
        let anchor = tul_core::Rect {
            x: 600.0,
            y: 40.0,
            width: 24.0,
            height: 24.0,
        };
        let layout = compute_overflow_menu_layout(anchor, (800.0, 320.0), 40);
        assert!(layout.top >= OVERFLOW_EDGE_MARGIN);
        assert!(layout.top + layout.max_height <= 320.0 - OVERFLOW_BOTTOM_MARGIN);
        // 40 tabs (~1212px) must be constrained strictly below estimated height so inner list scrolls
        assert!(layout.max_height < 320.0);
    }

    #[test]
    fn overflow_menu_flips_above_when_anchor_is_near_bottom() {
        let anchor = tul_core::Rect {
            x: 700.0,
            y: 660.0,
            width: 24.0,
            height: 24.0,
        };
        let layout = compute_overflow_menu_layout(anchor, (1280.0, 720.0), 30);
        assert!(layout.top >= OVERFLOW_EDGE_MARGIN);
        assert!(layout.top + layout.max_height <= anchor.y);
        assert!(layout.top + layout.max_height <= 720.0 - OVERFLOW_BOTTOM_MARGIN);
    }

    #[test]
    fn overflow_menu_clamps_in_tiny_viewport() {
        let anchor = tul_core::Rect {
            x: 10.0,
            y: 20.0,
            width: 20.0,
            height: 20.0,
        };
        let layout = compute_overflow_menu_layout(anchor, (200.0, 140.0), 20);
        assert!(layout.left >= OVERFLOW_EDGE_MARGIN);
        assert!(layout.left + layout.min_width <= 200.0 - OVERFLOW_EDGE_MARGIN + 0.01);
        assert!(layout.top >= OVERFLOW_EDGE_MARGIN);
        assert!(layout.top + layout.max_height <= 140.0 - OVERFLOW_BOTTOM_MARGIN + 0.01);
    }
}

