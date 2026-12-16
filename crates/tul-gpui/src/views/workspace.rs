use gpui_kit::{
    canvas, deferred, div, px, rgb, AnyElement, App, Context, CursorStyle, Entity, FocusHandle,
    Focusable, FontWeight, InteractiveElement, IntoElement, MouseButton, MouseMoveEvent,
    MouseUpEvent, ParentElement, Pixels, Point, Render, SharedString, StatefulInteractiveElement,
    Styled, Window,
};
use tul_core::{FocusDirection, NodeId, ToastKind};

use crate::actions::{
    CancelOverlay, CloseActiveTab, FocusDown, FocusLeft, FocusRight, FocusUp, SaveLayout,
};
use crate::drag::{render_drag_ghost_pill, TulDragPayload};
use crate::model::WorkspaceModel;
use crate::theme::Theme;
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

        let mut root = div()
            .id("tul-workspace-root")
            .size_full()
            .relative()
            .overflow_hidden()
            .bg(theme.bg_base)
            .text_color(theme.text_primary)
            .font_family(theme.font_family.clone())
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

        let mut root = div()
            .id(SharedString::from(format!("popout-root-{}", self.popout_id)))
            .size_full()
            .relative()
            .overflow_hidden()
            .bg(theme.bg_base)
            .text_color(theme.text_primary)
            .font_family(theme.font_family.clone())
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
    let vp_w = viewport.0.max(200.0);
    let vp_h = viewport.1.max(160.0);
    let est_h = (tabs.len() as f32 * 30.0 + 16.0).min(320.0);
    let left_x = (anchor.right() - 170.0).clamp(8.0, (vp_w - 176.0).max(8.0));
    let raw_top = anchor.bottom() + 4.0;
    let top_y = if raw_top + est_h > vp_h - 8.0 && anchor.y > est_h + 8.0 {
        (anchor.y - est_h - 4.0).max(8.0)
    } else {
        raw_top.clamp(8.0, (vp_h - est_h - 8.0).max(8.0))
    };

    let mut menu = div()
        .id("overflow-dropdown-menu")
        .absolute()
        .left(px(left_x))
        .top(px(top_y))
        .min_w(px(160.0))
        .p(px(4.0))
        .bg(theme.bg_panel)
        .border_1()
        .border_color(theme.border)
        .rounded(px(theme.radius_inner))
        .flex()
        .flex_col()
        .gap(px(2.0));

    for (idx, title, is_active) in tabs {
        let ws_item = workspace.clone();
        let sid_item = stack_id.clone();
        let hover_bg = theme.bg_tab_active;
        let accent = theme.accent;
        menu = menu.child(
            div()
                .id(SharedString::from(format!("ov-item-{}-{}", stack_id, idx)))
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

    let backdrop = div()
        .id("overflow-backdrop")
        .absolute()
        .inset_0()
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
    let (is_closeable, can_popout) = {
        let ws = workspace.read(cx);
        let closeable = ws
            .engine
            .get_component_by_id(comp_id)
            .and_then(|n| n.as_component())
            .is_some_and(|c| c.is_closeable);
        let popout = ws.engine.settings.enable_popout
            && ws
                .engine
                .get_stack_by_id(stack_id)
                .and_then(|n| n.as_stack())
                .is_some_and(|s| s.display_popout_button && !s.is_popout_child);
        (closeable, popout)
    };

    let vp_w = viewport.0.max(200.0);
    let vp_h = viewport.1.max(160.0);
    let clamped_x = f32::from(pos.x).clamp(8.0, (vp_w - 176.0).max(8.0));
    let clamped_y = f32::from(pos.y).clamp(8.0, (vp_h - 140.0).max(8.0));

    let mut menu = div()
        .id("tul-context-menu")
        .absolute()
        .left(px(clamped_x))
        .top(px(clamped_y))
        .min_w(px(160.0))
        .p(px(4.0))
        .bg(theme.bg_panel)
        .border_1()
        .border_color(theme.border)
        .rounded(px(theme.radius_inner))
        .flex()
        .flex_col()
        .gap(px(2.0));

    if is_closeable {
        let ws = workspace.clone();
        let cid = comp_id.clone();
        menu = menu.child(context_menu_item("ctx-close", "Close Tab", theme, move |cx| {
            ws.update(cx, |ws, cx| ws.close_component(&cid, cx));
        }));
    }

    {
        let ws = workspace.clone();
        let sid = stack_id.clone();
        let cid = comp_id.clone();
        menu = menu.child(context_menu_item(
            "ctx-close-others",
            "Close Other Tabs",
            theme,
            move |cx| {
                ws.update(cx, |ws, cx| ws.close_other_tabs(&sid, &cid, cx));
            },
        ));
    }

    {
        let ws = workspace.clone();
        let sid = stack_id.clone();
        menu = menu.child(context_menu_item(
            "ctx-close-all",
            "Close All Tabs",
            theme,
            move |cx| {
                ws.update(cx, |ws, cx| ws.close_all_tabs(&sid, cx));
            },
        ));
    }

    if can_popout {
        let ws = workspace.clone();
        let sid = stack_id.clone();
        menu = menu.child(context_menu_item(
            "ctx-popout",
            "Popout Stack",
            theme,
            move |cx| {
                ws.update(cx, |ws, cx| ws.close_context_menu(cx));
                WorkspaceModel::open_popout(&ws, &sid, cx);
            },
        ));
    }

    let ws_close = workspace.clone();
    let ws_close_r = workspace.clone();
    let backdrop = div()
        .id("context-menu-backdrop")
        .absolute()
        .inset_0()
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            ws_close.update(cx, |ws, cx| ws.close_context_menu(cx));
        })
        .on_mouse_down(MouseButton::Right, move |_, _, cx| {
            ws_close_r.update(cx, |ws, cx| ws.close_context_menu(cx));
        })
        .child(menu);

    deferred(backdrop).with_priority(3).into_any_element()
}

fn context_menu_item(
    id: &'static str,
    label: &'static str,
    theme: &Theme,
    on_click: impl Fn(&mut App) + 'static,
) -> impl IntoElement {
    let hover_bg = theme.bg_tab_active;
    let accent = theme.accent;
    div()
        .id(id)
        .px(px(12.0))
        .py(px(7.0))
        .rounded(px(4.0))
        .text_size(px(13.0))
        .text_color(theme.text_primary)
        .cursor(CursorStyle::PointingHand)
        .hover(move |s| {
            s.bg(hover_bg)
                .text_color(accent)
                .font_weight(FontWeight::SEMIBOLD)
        })
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_, _, cx| on_click(cx))
        .child(label)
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
            ToastKind::Error => theme.close_hover,
            ToastKind::Success => rgb(0x50fa7b).into(),
            ToastKind::Warning => rgb(0xf1fa8c).into(),
            ToastKind::Info => theme.accent,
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

