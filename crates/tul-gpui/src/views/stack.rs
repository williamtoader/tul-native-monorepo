use std::cell::RefCell;
use std::collections::HashMap;

use gpui_kit::base::TestTextExt as _;
use gpui_kit::{
    canvas, div, point, px, quad, size, svg, AnyElement, AnyView, App, AppContext,
    BorderStyle, Bounds, ContentMask, Context, Corners, CursorStyle, Edges, Entity, FontWeight,
    Hsla, InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels, Render, SharedString,
    StatefulInteractiveElement, Styled, SvgTextFont, TestSupportExt as _, Window,
};
use tul_core::{NodeId, TabPosition};

use crate::drag::{drag_ghost, TulDragPayload};
use crate::model::WorkspaceModel;
use crate::theme::Theme;
use crate::views::container::{
    apply_resolved_sizing, effective_header_is_vertical, resolve_node_sizing,
};
use crate::views::splitter::bounds_to_rect;

pub fn render_stack(
    stack_id: &NodeId,
    is_popout_window: bool,
    parent_is_row: bool,
    theme: &Theme,
    workspace: &Entity<WorkspaceModel>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (stack_node, stack_data, is_active_stack, settings, has_overflow, bounds_cache, tab_scroll_handle) = {
        let ws = workspace.read(cx);
        let Some(node) = ws.engine.node(stack_id).cloned() else {
            return div().into_any_element();
        };
        let Some(sdata) = node.as_stack().cloned() else {
            return div().into_any_element();
        };
        let is_active = ws.engine.active_stack() == Some(stack_id);
        let scroll_handle = ws.tab_scroll_handle(stack_id);

        // Compute tab overflow from ScrollHandle max_offset OR previous frame's measured bounds
        let max_off = scroll_handle.max_offset();
        let is_vert = effective_header_is_vertical(
            sdata.tab_position,
            sdata.is_minimized && !is_popout_window,
            parent_is_row,
        );
        let overflow_by_scroll = if is_vert {
            max_off.y > px(1.0)
        } else {
            max_off.x > px(1.0)
        };
        let overflow_by_bounds = {
            let cache = ws.bounds_cache.borrow();
            if let Some(tabs_rect) = cache.tabs_container_bounds.get(stack_id)
                && let Some(tabs_map) = cache.tab_bounds.get(stack_id)
                && !node.children.is_empty()
            {
                let total_tabs_extent: f32 = node
                    .children
                    .iter()
                    .filter_map(|cid| tabs_map.get(cid))
                    .map(|r| if is_vert { r.height } else { r.width })
                    .sum();
                let available = if is_vert {
                    tabs_rect.height
                } else {
                    tabs_rect.width
                };
                total_tabs_extent > available + 2.0
            } else {
                false
            }
        };

        (
            node,
            sdata,
            is_active,
            ws.engine.settings.clone(),
            overflow_by_scroll || overflow_by_bounds,
            ws.bounds_cache.clone(),
            scroll_handle,
        )
    };

    let tab_pos = stack_data.tab_position;
    let is_minimized = stack_data.is_minimized && !is_popout_window;
    let is_maximized = stack_data.is_maximized && !is_popout_window;
    let header_is_vertical = effective_header_is_vertical(tab_pos, is_minimized, parent_is_row);
    let effective_tab_pos = if is_minimized && header_is_vertical != tab_pos.is_vertical() {
        if header_is_vertical {
            TabPosition::Left
        } else {
            TabPosition::Top
        }
    } else {
        tab_pos
    };

    let panel_radius = if is_popout_window {
        0.0
    } else {
        theme.radius_panel
    };
    let border_width = if is_popout_window {
        0.0
    } else {
        theme.stack_border_width
    };
    let inner_radius = (panel_radius - border_width).max(0.0);
    let (header_corners, content_corners) =
        stack_child_corner_radii(effective_tab_pos, is_minimized, inner_radius);

    let mut stack_el = div()
        .id(SharedString::from(format!("stack-{}", stack_id)))
        .test_support()
        .relative()
        .overflow_hidden()
        .bg(theme.bg_panel)
        .rounded(px(panel_radius))
        .flex();

    stack_el = match effective_tab_pos {
        TabPosition::Top | TabPosition::Headless => stack_el.flex_col(),
        TabPosition::Bottom => stack_el.flex_col_reverse(),
        TabPosition::Left => stack_el.flex_row(),
        TabPosition::Right => stack_el.flex_row_reverse(),
    };

    if is_popout_window || is_maximized {
        stack_el = stack_el.size_full().min_w_0().min_h_0();
    } else {
        let is_root = stack_node.parent.is_none();
        let sizing = resolve_node_sizing(
            if is_root { None } else { stack_node.size },
            stack_node.min_width,
            stack_node.min_height,
            is_minimized,
            theme.tab_height + 2.0,
            parent_is_row,
            is_root,
        );
        stack_el = apply_resolved_sizing(stack_el, sizing);
    }

    if !is_popout_window {
        let border_col = if is_active_stack {
            if theme.stack_border_width >= 2.0 {
                theme.accent
            } else {
                theme.border_active_stack
            }
        } else {
            theme.border
        };
        stack_el = if theme.stack_border_width >= 2.0 {
            stack_el.border_2().border_color(border_col)
        } else if theme.stack_border_width > 0.0 {
            stack_el.border_1().border_color(border_col)
        } else {
            stack_el
        };
    }

    // Focus stack on mousedown
    let ws_focus = workspace.clone();
    let sid_focus = stack_id.clone();
    stack_el = stack_el.on_mouse_down(MouseButton::Left, move |_ev, _w, cx| {
        ws_focus.update(cx, |ws, cx| {
            ws.set_active_stack(Some(sid_focus.clone()), cx);
        });
    });

    // Header (unless headless)
    if tab_pos != TabPosition::Headless {
        let header_bg = if theme.header_highlight_active && is_active_stack {
            theme.bg_header_active
        } else {
            theme.bg_header
        };

        let mut header = apply_corner_radii(
            div()
                .id(SharedString::from(format!("header-{}", stack_id)))
                .relative()
                .flex_none()
                .flex()
                .bg(header_bg),
            header_corners,
        );

        if header_is_vertical {
            header = header
                .flex_col()
                .w(px(theme.tab_height))
                .h_full()
                .items_center();
            if !is_minimized {
                if effective_tab_pos == TabPosition::Left {
                    header = header.border_r_1().border_color(theme.border);
                } else {
                    header = header.border_l_1().border_color(theme.border);
                }
            }
        } else {
            header = header
                .flex_row()
                .h(px(theme.tab_height))
                .w_full()
                .items_center();
            if !is_minimized {
                if effective_tab_pos == TabPosition::Bottom {
                    header = header.border_t_1().border_color(theme.border);
                } else {
                    header = header.border_b_1().border_color(theme.border);
                }
            }
        }
        

        // Tabs scrollable strip wrapped inside a measured non-scrolling flex-1 container
        // so `tabs_el` children are strictly the tab elements [0..N] for `ScrollHandle::scroll_to_item`.
        let mut tabs_el = div()
            .id(SharedString::from(format!("tabs-{}", stack_id)))
            .size_full()
            .min_w_0()
            .min_h_0()
            .flex()
            .overflow_hidden()
            .track_scroll(&tab_scroll_handle);

        if header_is_vertical {
            tabs_el = tabs_el
                .flex_col()
                .overflow_y_scroll()
                .py(px(6.0))
                .gap(px(4.0));
            if theme.tab_pill_rounded {
                tabs_el = tabs_el.px(px(4.0)).items_center();
            } else if effective_tab_pos == TabPosition::Left {
                tabs_el = tabs_el.pl(px(4.0)).pr(px(0.0)).items_end();
            } else {
                tabs_el = tabs_el.pl(px(0.0)).pr(px(4.0)).items_start();
            }
        } else {
            tabs_el = tabs_el
                .flex_row()
                .overflow_x_scroll()
                .px(px(8.0))
                .gap(px(theme.tab_gap));
            if theme.tab_pill_rounded {
                tabs_el = tabs_el.items_center();
            } else if effective_tab_pos == TabPosition::Bottom {
                tabs_el = tabs_el.items_start();
            } else {
                tabs_el = tabs_el.items_end();
            }
        }

        // Build tab elements
        for (idx, comp_id) in stack_node.children.iter().enumerate() {
            let comp_info = {
                let ws = workspace.read(cx);
                ws.engine
                    .get_component_by_id(comp_id)
                    .and_then(|n| n.as_component())
                    .map(|c| (c.title.clone(), c.is_closeable))
            };
            let Some((title, is_closeable)) = comp_info else {
                continue;
            };
            let is_tab_active = idx == stack_data.active_child_index;
            let tab_el = render_tab(
                stack_id,
                comp_id,
                idx,
                title,
                is_tab_active,
                is_closeable,
                effective_tab_pos,
                theme,
                workspace,
                bounds_cache.clone(),
                cx,
            );
            tabs_el = tabs_el.child(tab_el);
        }

        // Outer tabs wrapper records tabs_container_bounds without interfering with scroll children
        let cache_tabs = bounds_cache.clone();
        let sid_tabs = stack_id.clone();
        let mut tabs_wrapper = div()
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden();
        if header_is_vertical {
            tabs_wrapper = tabs_wrapper.w_full();
        } else {
            tabs_wrapper = tabs_wrapper.h_full();
        }
        tabs_wrapper = tabs_wrapper.child(tabs_el).child(
            canvas(
                move |bounds, _w, _cx| {
                    let mut c = cache_tabs.borrow_mut();
                    c.tabs_container_bounds
                        .insert(sid_tabs.clone(), bounds_to_rect(bounds));
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        );

        header = header.child(tabs_wrapper);

        // Overflow button `‹›`
        if has_overflow {
            let ws_ov = workspace.clone();
            let sid_ov = stack_id.clone();
            let cache_ov = bounds_cache.clone();
            let sid_ov_bounds = stack_id.clone();
            let hover_ov = theme.bg_tab_active;
            let accent_ov = theme.accent;

            let ov_tip_theme = theme.clone();
            let ov_btn = div()
                .id(SharedString::from(format!("overflow-{}", stack_id)))
                .test_support()
                .tooltip(move |_w, cx| build_simple_tooltip("Switch Tab…", &ov_tip_theme, cx))
                .flex_none()
                .w(px(24.0))
                .h(px(24.0))
                .mx(px(4.0))
                .rounded(px(4.0))
                .bg(theme.bg_tab)
                .text_color(theme.text_primary)
                .text_size(px(14.0))
                .font_weight(FontWeight::BOLD)
                .flex()
                .items_center()
                .justify_center()
                .cursor(CursorStyle::PointingHand)
                .hover(move |s| s.bg(hover_ov).text_color(accent_ov))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |_ev, w, cx| {
                    let anchor = cache_ov
                        .borrow()
                        .header_bounds
                        .get(&sid_ov_bounds)
                        .copied()
                        .unwrap_or(tul_core::Rect::new(0.0, 0.0, 200.0, 40.0));
                    let win_id = Some(w.window_handle().window_id());
                    ws_ov.update(cx, |ws, cx| {
                        ws.toggle_overflow_menu(sid_ov.clone(), anchor, win_id, cx);
                    });
                })
                .child("‹›");

            header = header.child(ov_btn);
        }

        // Controls (Popout, Minimize, Maximize, Close)
        let show_min =
            stack_data.display_minimize_button && settings.enable_minimize && !is_popout_window;
        let show_max = stack_data.display_maximize_button && !is_popout_window;
        let show_close = stack_data.display_close_button && !is_popout_window;
        let show_popout =
            stack_data.display_popout_button && settings.enable_popout && !is_popout_window;

        if show_min || show_max || show_close || show_popout {
            let mut controls = div().flex_none().flex().items_center().gap(px(4.0));
            if header_is_vertical {
                controls = controls
                    .flex_row()
                    .flex_wrap()
                    .justify_center()
                    .py(px(6.0))
                    .px(px(2.0))
                    .border_t_1()
                    .border_color(theme.border);
            } else {
                controls = controls
                    .flex_row()
                    .px(px(8.0))
                    .border_l_1()
                    .border_color(theme.border);
            }

            let control_fg = if theme.header_highlight_active && is_active_stack {
                theme.text_header_active
            } else {
                theme.text_secondary
            };

            if show_popout {
                let ws_pop = workspace.clone();
                let sid_pop = stack_id.clone();
                controls = controls.child(render_control_btn(
                    format!("popout-{}", stack_id),
                    "↗",
                    "Popout Stack into Floating Window",
                    control_fg,
                    theme.accent,
                    theme.bg_base,
                    theme,
                    move |cx| {
                        WorkspaceModel::open_popout(&ws_pop, &sid_pop, cx);
                    },
                ));
            }

            if show_min {
                let ws_min = workspace.clone();
                let sid_min = stack_id.clone();
                controls = controls.child(render_control_btn(
                    format!("min-{}", stack_id),
                    "—",
                    if is_minimized {
                        "Restore Dock Stack"
                    } else {
                        "Minimize Dock Stack"
                    },
                    control_fg,
                    theme.bg_tab_active,
                    theme.text_primary,
                    theme,
                    move |cx| {
                        ws_min.update(cx, |ws, cx| ws.toggle_minimize(&sid_min, cx));
                    },
                ));
            }

            if show_max {
                let ws_max = workspace.clone();
                let sid_max = stack_id.clone();
                let icon = if is_maximized { "❐" } else { "□" };
                controls = controls.child(render_control_btn(
                    format!("max-{}", stack_id),
                    icon,
                    if is_maximized {
                        "Restore Stack Size"
                    } else {
                        "Maximize Stack"
                    },
                    control_fg,
                    theme.bg_tab_active,
                    theme.text_primary,
                    theme,
                    move |cx| {
                        ws_max.update(cx, |ws, cx| ws.toggle_maximize(&sid_max, cx));
                    },
                ));
            }

            if show_close {
                let ws_cls = workspace.clone();
                let sid_cls = stack_id.clone();
                controls = controls.child(render_control_btn(
                    format!("close-{}", stack_id),
                    "×",
                    "Close Stack and Its Closeable Tabs",
                    control_fg,
                    theme.bg_tab_active,
                    theme.text_primary,
                    theme,
                    move |cx| {
                        ws_cls.update(cx, |ws, cx| ws.close_stack(&sid_cls, cx));
                    },
                ));
            }

            header = header.child(controls);
        }

        // Record header bounds
        let cache_hdr = bounds_cache.clone();
        let sid_hdr = stack_id.clone();
        header = header.child(
            canvas(
                move |bounds, _w, _cx| {
                    cache_hdr
                        .borrow_mut()
                        .header_bounds
                        .insert(sid_hdr, bounds_to_rect(bounds));
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        );

        stack_el = stack_el.child(header);
    }

    // Content area (hidden when minimized)
    if !is_minimized {
        let active_comp_id = stack_node.children.get(stack_data.active_child_index).cloned();
        let mut content_area = apply_corner_radii(
            div()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .size_full()
                .bg(theme.bg_panel)
                .overflow_hidden()
                .relative(),
            content_corners,
        );

        if let Some(comp_id) = active_comp_id {
            let mounted = WorkspaceModel::get_or_mount_component(workspace, &comp_id, window, cx);
            if let Some(view) = mounted {
                let cache_comp = bounds_cache.clone();
                let cid_capture = comp_id.clone();
                content_area = content_area.child(
                    div()
                        .size_full()
                        .relative()
                        .child(view)
                        .child(
                            canvas(
                                move |bounds, _w, _cx| {
                                    cache_comp
                                        .borrow_mut()
                                        .node_bounds
                                        .insert(cid_capture, bounds_to_rect(bounds));
                                },
                                |_, _, _, _| {},
                            )
                            .absolute()
                            .inset_0(),
                        ),
                );
            }
        }

        stack_el = stack_el.child(content_area);
    }

    // Record stack bounds and mask child spandrels to the rounded panel outline
    let cache_stk = bounds_cache;
    let sid_stk = stack_id.clone();
    let backdrop_color = theme.bg_base;
    let border_underlay_color = theme.bg_base.blend(theme.bg_panel);
    stack_el
        .child(
            canvas(
                move |bounds, _w, _cx| {
                    let mut c = cache_stk.borrow_mut();
                    c.node_bounds
                        .insert(sid_stk.clone(), bounds_to_rect(bounds));
                },
                move |bounds, _, window, _| {
                    paint_stack_corner_mask(
                        bounds,
                        panel_radius,
                        border_width,
                        backdrop_color,
                        border_underlay_color,
                        window,
                    );
                },
            )
            .absolute()
            .inset_0(),
        )
        .into_any_element()
}

fn apply_corner_radii<E: Styled>(el: E, radii: Corners<Pixels>) -> E {
    el.rounded_tl(radii.top_left)
        .rounded_tr(radii.top_right)
        .rounded_br(radii.bottom_right)
        .rounded_bl(radii.bottom_left)
}

fn stack_child_corner_radii(
    effective_tab_pos: TabPosition,
    is_minimized: bool,
    inner_radius: f32,
) -> (Corners<Pixels>, Corners<Pixels>) {
    let zero = Corners::all(px(0.0));
    if inner_radius <= 0.0 {
        return (zero, zero);
    }
    let r = px(inner_radius);
    if is_minimized {
        return (Corners::all(r), zero);
    }
    match effective_tab_pos {
        TabPosition::Top => (
            Corners {
                top_left: r,
                top_right: r,
                bottom_right: px(0.0),
                bottom_left: px(0.0),
            },
            Corners {
                top_left: px(0.0),
                top_right: px(0.0),
                bottom_right: r,
                bottom_left: r,
            },
        ),
        TabPosition::Bottom => (
            Corners {
                top_left: px(0.0),
                top_right: px(0.0),
                bottom_right: r,
                bottom_left: r,
            },
            Corners {
                top_left: r,
                top_right: r,
                bottom_right: px(0.0),
                bottom_left: px(0.0),
            },
        ),
        TabPosition::Left => (
            Corners {
                top_left: r,
                top_right: px(0.0),
                bottom_right: px(0.0),
                bottom_left: r,
            },
            Corners {
                top_left: px(0.0),
                top_right: r,
                bottom_right: r,
                bottom_left: px(0.0),
            },
        ),
        TabPosition::Right => (
            Corners {
                top_left: px(0.0),
                top_right: r,
                bottom_right: r,
                bottom_left: px(0.0),
            },
            Corners {
                top_left: r,
                top_right: px(0.0),
                bottom_right: px(0.0),
                bottom_left: r,
            },
        ),
        TabPosition::Headless => (zero, Corners::all(r)),
    }
}

fn expand_bounds(bounds: Bounds<Pixels>, amount: Pixels) -> Bounds<Pixels> {
    Bounds::from_corners(
        point(bounds.origin.x - amount, bounds.origin.y - amount),
        point(
            bounds.bottom_right().x + amount,
            bounds.bottom_right().y + amount,
        ),
    )
}

/// Overpaints the four rectangular corner spandrels left inside `overflow_hidden()`
/// because GPUI only clips children to rectangular `ContentMask`s.
fn paint_stack_corner_mask(
    inner_bounds: Bounds<Pixels>,
    panel_radius: f32,
    border_width: f32,
    backdrop_color: Hsla,
    border_underlay_color: Hsla,
    window: &mut Window,
) {
    if panel_radius <= 0.0
        || inner_bounds.size.width <= px(0.0)
        || inner_bounds.size.height <= px(0.0)
    {
        return;
    }

    let bw = px(border_width.max(0.0));
    let outer_bounds = expand_bounds(inner_bounds, bw);
    let clamped_outer_r = Corners::all(px(panel_radius))
        .clamp_radii_for_quad_size(outer_bounds.size)
        .top_left;
    if clamped_outer_r <= px(0.0) {
        return;
    }

    let inner_r = (clamped_outer_r - bw).max(px(0.0));
    let clip_extent = if inner_r > px(0.0) {
        inner_r
    } else {
        clamped_outer_r
    };
    let clip_w = clip_extent.min(inner_bounds.size.width / 2.0);
    let clip_h = clip_extent.min(inner_bounds.size.height / 2.0);
    if clip_w <= px(0.0) || clip_h <= px(0.0) {
        return;
    }

    let pad = px(f32::from(clamped_outer_r).ceil() + 2.0);
    let clip_size = size(clip_w, clip_h);
    let left = inner_bounds.origin.x;
    let top = inner_bounds.origin.y;
    let right = inner_bounds.bottom_right().x;
    let bottom = inner_bounds.bottom_right().y;
    let corner_rects = [
        Bounds::new(point(left, top), clip_size),
        Bounds::new(point(right - clip_w, top), clip_size),
        Bounds::new(point(left, bottom - clip_h), clip_size),
        Bounds::new(point(right - clip_w, bottom - clip_h), clip_size),
    ];

    let inner_mask_quad = if bw > px(0.0) && inner_r > px(0.0) {
        let mut transparent_fill = border_underlay_color;
        transparent_fill.a = 0.0;
        Some(quad(
            expand_bounds(inner_bounds, pad),
            Corners::all(inner_r + pad),
            transparent_fill,
            Edges::all(pad),
            border_underlay_color,
            BorderStyle::Solid,
        ))
    } else {
        None
    };

    let mut transparent_backdrop = backdrop_color;
    transparent_backdrop.a = 0.0;
    let outer_mask_quad = quad(
        expand_bounds(outer_bounds, pad),
        Corners::all(clamped_outer_r + pad),
        transparent_backdrop,
        Edges::all(pad),
        backdrop_color,
        BorderStyle::Solid,
    );

    for corner_rect in corner_rects {
        window.with_content_mask(Some(ContentMask { bounds: corner_rect }), |window| {
            if let Some(ref inner_quad) = inner_mask_quad {
                window.paint_quad(inner_quad.clone());
            }
            window.paint_quad(outer_mask_quad.clone());
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn render_tab(
    stack_id: &NodeId,
    comp_id: &NodeId,
    idx: usize,
    title: String,
    is_active: bool,
    is_closeable: bool,
    tab_pos: TabPosition,
    theme: &Theme,
    workspace: &Entity<WorkspaceModel>,
    bounds_cache: std::rc::Rc<std::cell::RefCell<crate::model::BoundsCache>>,
    cx: &App,
) -> AnyElement {
    let is_vertical = tab_pos.is_vertical();
    let tab_id: SharedString = format!("tab-{}-{}", stack_id, comp_id).into();

    let bg = if is_active {
        theme.bg_tab_active
    } else {
        theme.bg_tab
    };
    let fg = if is_active {
        if theme.id == crate::theme::ThemeId::Cyber {
            theme.accent
        } else {
            theme.text_primary
        }
    } else {
        theme.text_secondary
    };
    let hover_bg = theme.bg_tab_active;
    let hover_fg = theme.text_primary;

    let tab_tip: SharedString = workspace
        .read(cx)
        .engine
        .get_component_by_id(comp_id)
        .and_then(|n| n.as_component())
        .and_then(|c| c.component_state.get("path").and_then(|v| v.as_str()))
        .map(|p| SharedString::from(format!("{title} — {p}")))
        .unwrap_or_else(|| SharedString::from(title.clone()));
    let tab_tip_theme = theme.clone();

    let mut tab = div()
        .id(tab_id.clone())
        .test_support()
        .tooltip(move |_w, cx| build_simple_tooltip(tab_tip.clone(), &tab_tip_theme, cx))
        .group(tab_id.clone())
        .relative()
        .flex_none()
        .bg(bg)
        .text_color(fg)
        .text_size(px(12.5))
        .font_weight(if is_active {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        })
        .flex()
        .items_center()
        .justify_center()
        .cursor(CursorStyle::PointingHand)
        .hover(move |s| s.bg(hover_bg).text_color(hover_fg));

    if is_vertical {
        // Vertical stack pill matching TulWEB's vertical tab header strip
        tab = tab
            .w_full()
            .min_h(px(40.0))
            .py(px(10.0))
            .px(px(2.0))
            .flex_col()
            .gap(px(6.0));
    } else {
        tab = tab
            .h(px((theme.tab_height - 10.0).max(26.0)))
            .pl(px(10.0))
            .pr(if is_closeable { px(5.0) } else { px(10.0) })
            .flex_row()
            .gap(px(4.0));
    }
    
    if theme.tab_pill_rounded {
        tab = tab.rounded(px(theme.radius_inner));
    } else {
        tab = match tab_pos {
            TabPosition::Bottom => tab
                .rounded_b(px(theme.radius_inner))
                .rounded_t(px(0.0)),
            TabPosition::Top => tab
                .rounded_t(px(theme.radius_inner))
                .rounded_b(px(0.0)),
            TabPosition::Right => tab
                .rounded_r(px(theme.radius_inner))
                .rounded_l(px(0.0)),
            TabPosition::Left => tab
                .rounded_l(px(theme.radius_inner))
                .rounded_r(px(0.0)),
            TabPosition::Headless => tab.rounded(px(theme.radius_inner))
        };
    }

    if is_active {
        if theme.tab_pill_rounded {
            tab = tab.border_1().border_color(theme.border);
        } else {
            tab = match tab_pos {
                TabPosition::Top => tab.border_t_1().border_l_1().border_r_1(),
                TabPosition::Bottom => tab.border_b_1().border_l_1().border_r_1(),
                TabPosition::Left => tab.border_t_1().border_b_1().border_l_1(),
                TabPosition::Right => tab.border_t_1().border_b_1().border_r_1(),
                TabPosition::Headless => tab.border_1(),
            }
            .border_color(theme.border);
        }
    }
    
    // Active accent indicator bar (2px)
    if is_active && theme.tab_show_active_bar {
        let mut bar = match tab_pos {
            TabPosition::Bottom => div()
                .absolute()
                .bottom(px(1.0))
                .left(px(theme.radius_inner - 1.0))
                .right(px(theme.radius_inner - 1.0))
                .h(px(1.0))
                .bg(theme.accent),
            TabPosition::Left => div()
                .absolute()
                .left(px(1.0))
                .top(px(theme.radius_inner - 1.0))
                .bottom(px(theme.radius_inner - 1.0))
                .w(px(1.0))
                .bg(theme.accent),
            TabPosition::Right => div()
                .absolute()
                .right(px(1.0))
                .top(px(theme.radius_inner - 1.0))
                .bottom(px(theme.radius_inner - 1.0))
                .w(px(1.0))
                .bg(theme.accent),
            TabPosition::Top | TabPosition::Headless => div()
                .absolute()
                .top(px(1.0))
                .left(px(theme.radius_inner - 1.0))
                .right(px(theme.radius_inner - 1.0))
                .h(px(1.0))
                .bg(theme.accent),
        };
        bar = bar.rounded_full();
        
        tab = tab.child(bar);
    }

    // Label
    if is_vertical {
        let (label_h, svg_bytes) = get_or_build_vertical_tab_svg(
            &title,
            theme.font_family.as_ref(),
            if is_active { "600" } else { "500" },
            tab_pos,
            cx,
        );
        tab = tab.child(
            svg()
                .data(&svg_bytes)
                .w(px(VERTICAL_TAB_TEXT_WIDTH))
                .h(px(label_h))
                .flex_none()
                .text_color(fg)
                .group_hover(tab_id, move |s| s.text_color(hover_fg)),
        );
    } else {
        tab = tab.child(
            div()
                .flex_1()
                .min_w_0()
                .test_text(title.clone())
                .overflow_hidden()
                .whitespace_nowrap()
                .child(title.clone()),
        );
    }

    // Close button `×`
    if is_closeable {
        let ws_close = workspace.clone();
        let cid_close = comp_id.clone();
        let close_hover_bg = theme.bg_header;
        let close_hover_fg = theme.text_primary;
        let close_tip_theme = theme.clone();
        tab = tab.child(
            div()
                .id(SharedString::from(format!("tab-close-{}", comp_id)))
                .test_support()
                .flex_none()
                .tooltip(move |_w, cx| build_simple_tooltip("Close Tab", &close_tip_theme, cx))
                .w(px(18.0))
                .h(px(18.0))
                .rounded(px(4.0))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(11.5))
                .text_color(theme.text_secondary)
                .hover(move |s| s.bg(close_hover_bg).text_color(close_hover_fg))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |_ev, _w, cx| {
                    ws_close.update(cx, |ws, cx| {
                        ws.close_component(&cid_close, cx);
                    });
                })
                .child("×"),
        );
    }

    // Left click: activate tab (and double-click: toggle maximize)
    let ws_click = workspace.clone();
    let sid_click = stack_id.clone();
    tab = tab.on_mouse_down(MouseButton::Left, move |ev, _w, cx| {
        if ev.click_count >= 2 {
            ws_click.update(cx, |ws, cx| {
                ws.toggle_maximize(&sid_click, cx);
            });
        } else {
            ws_click.update(cx, |ws, cx| {
                ws.set_active_stack(Some(sid_click.clone()), cx);
                ws.set_active_tab(&sid_click, idx, cx);
            });
        }
        cx.stop_propagation();
    });
    if is_closeable {
        let ws_mid = workspace.clone();
        let cid_mid = comp_id.clone();
        tab = tab.on_mouse_down(MouseButton::Middle, move |_ev, _w, cx| {
            ws_mid.update(cx, |ws, cx| {
                ws.close_component(&cid_mid, cx);
            });
            cx.stop_propagation();
        });
    }

    // Right click: context menu
    let ws_ctx = workspace.clone();
    let sid_ctx = stack_id.clone();
    let cid_ctx = comp_id.clone();
    tab = tab.on_mouse_down(MouseButton::Right, move |ev, window, cx| {
        let win_id = Some(window.window_handle().window_id());
        ws_ctx.update(cx, |ws, cx| {
            ws.set_active_stack(Some(sid_ctx.clone()), cx);
            ws.set_active_tab(&sid_ctx, idx, cx);
            ws.open_context_menu(sid_ctx.clone(), cid_ctx.clone(), ev.position, win_id, cx);
        });
        cx.stop_propagation();
    });

    // Drag source
    let drag_theme = theme.clone();
    let payload = TulDragPayload::ExistingTab {
        component_id: comp_id.clone(),
        source_stack_id: stack_id.clone(),
        title: title.into(),
    };
    tab = tab.on_drag(payload, move |data, _offset, _window, cx| {
        drag_ghost(data, drag_theme.clone(), cx)
    });

    // Measure tab bounds into cache
    let sid_measure = stack_id.clone();
    let cid_measure = comp_id.clone();
    tab = tab.child(
        canvas(
            move |bounds, _w, _cx| {
                let rect = bounds_to_rect(bounds);
                let mut cache = bounds_cache.borrow_mut();
                let entry = cache.tab_bounds.entry(sid_measure).or_default();
                entry.insert(cid_measure, rect);
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0(),
    );

    tab.into_any_element()
}

struct SimpleTooltip {
    text: SharedString,
    bg: Hsla,
    border: Hsla,
    fg: Hsla,
}

impl Render for SimpleTooltip {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(8.0))
            .py(px(4.0))
            .rounded(px(5.0))
            .bg(self.bg)
            .border_1()
            .border_color(self.border)
            .shadow_md()
            .text_size(px(11.5))
            .text_color(self.fg)
            .child(self.text.clone())
    }
}

fn build_simple_tooltip(text: impl Into<SharedString>, theme: &Theme, cx: &mut App) -> AnyView {
    let text = text.into();
    let bg = theme.bg_elevated;
    let border = theme.border;
    let fg = theme.text_primary;
    cx.new(move |_| SimpleTooltip {
        text,
        bg,
        border,
        fg,
    })
    .into()
}

fn render_control_btn(
    id: impl Into<SharedString>,
    label: &'static str,
    tooltip_text: &'static str,
    fg: Hsla,
    hover_bg: Hsla,
    hover_fg: Hsla,
    theme: &Theme,
    on_click: impl Fn(&mut App) + 'static,
) -> impl IntoElement {
    let tip_theme = theme.clone();
    div()
        .id(id.into())
        .test_support()
        .tooltip(move |_w, cx| build_simple_tooltip(tooltip_text, &tip_theme, cx))
        .w(px(24.0))
        .h(px(24.0))
        .rounded(px(4.0))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(13.0))
        .text_color(fg)
        .cursor(CursorStyle::PointingHand)
        .hover(move |s| s.bg(hover_bg).text_color(hover_fg))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_ev, _w, cx| {
            on_click(cx);
        })
        .child(label)
}

const VERTICAL_TAB_TEXT_WIDTH: f32 = 18.0;
const VERTICAL_TAB_FONT_SIZE: f32 = 12.5;
const VERTICAL_TAB_MAX_TEXT_LEN: f32 = 160.0;
const VERTICAL_TAB_CACHE_LIMIT: usize = 256;

type VerticalLabelKey = (String, String, &'static str, i16);
type VerticalLabelCache = HashMap<VerticalLabelKey, (f32, Vec<u8>)>;

thread_local! {
    static VERTICAL_LABEL_CACHE: RefCell<VerticalLabelCache> =
        RefCell::new(HashMap::new());
}

fn vertical_tab_rotation_deg(tab_pos: TabPosition) -> i16 {
    if tab_pos == TabPosition::Right {
        90
    } else {
        -90
    }
}

fn get_or_build_vertical_tab_svg(
    title: &str,
    font_family: &str,
    weight: &'static str,
    tab_pos: TabPosition,
    cx: &App,
) -> (f32, Vec<u8>) {
    let rotate_deg = vertical_tab_rotation_deg(tab_pos);
    let key = (title.to_string(), font_family.to_string(), weight, rotate_deg);
    if let Some(cached) = VERTICAL_LABEL_CACHE.with(|cache| cache.borrow().get(&key).cloned()) {
        return cached;
    }

    let built = build_vertical_tab_svg(title, font_family, weight, rotate_deg, cx);
    VERTICAL_LABEL_CACHE.with(|cache| {
        let mut map = cache.borrow_mut();
        if map.len() >= VERTICAL_TAB_CACHE_LIMIT {
            map.clear();
        }
        map.insert(key, built.clone());
    });
    built
}

fn svg_font_family_stack(theme_family: &str) -> String {
    if matches!(theme_family, ".SystemUIFont" | ".AppleSystemUIFont") {
        return "'System Font', '.SF NS', 'Helvetica Neue', 'Helvetica', 'Segoe UI', 'Ubuntu', 'Noto Sans', 'DejaVu Sans', 'Arial', sans-serif".to_string();
    }
    let safe_family = theme_family.replace('\'', "");
    format!(
        "'{safe_family}', 'Helvetica', 'Segoe UI', 'Ubuntu', 'Adwaita Sans', 'Cantarell', 'Noto Sans', 'DejaVu Sans', 'Arial', sans-serif"
    )
}

fn build_vertical_tab_svg(
    title: &str,
    font_family: &str,
    weight: &'static str,
    rotate_deg: i16,
    cx: &App,
) -> (f32, Vec<u8>) {
    let renderer = cx.svg_renderer();
    let font_stack = svg_font_family_stack(font_family);
    let svg_font = SvgTextFont {
        family: &font_stack,
        size: VERTICAL_TAB_FONT_SIZE,
        weight,
        style: "normal",
    };

    let measure = |text: &str| -> f32 {
        renderer
            .measure_text_width(text, &svg_font)
            .unwrap_or_else(|_| (text.chars().count() as f32) * 7.2)
    };

    let mut display = title.to_string();
    let mut measured = measure(&display);
    if measured > VERTICAL_TAB_MAX_TEXT_LEN {
        let mut chars: Vec<char> = title.chars().collect();
        while chars.len() > 1 {
            chars.pop();
            let candidate: String = chars.iter().collect::<String>() + "…";
            let w = measure(&candidate);
            display = candidate;
            measured = w;
            if w <= VERTICAL_TAB_MAX_TEXT_LEN {
                break;
            }
        }
    }

    let svg_height = (measured + 8.0).max(20.0).ceil();
    let bytes = format_vertical_tab_svg(&display, &font_stack, weight, svg_height, rotate_deg)
        .into_bytes();
    (svg_height, bytes)
}

fn format_vertical_tab_svg(
    text: &str,
    font_family: &str,
    weight: &str,
    svg_height: f32,
    rotate_deg: i16,
) -> String {
    let w = VERTICAL_TAB_TEXT_WIDTH;
    let cx = w * 0.5;
    let cy = svg_height * 0.5;
    let escaped_family = xml_escape(font_family);
    let escaped_text = xml_escape(text);
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{svg_height}" viewBox="0 0 {w} {svg_height}"><text x="{cx}" y="{cy}" fill="#ffffff" font-family="{escaped_family}" font-weight="{weight}" font-size="{font_size}" text-anchor="middle" dominant-baseline="central" transform="rotate({rotate_deg} {cx} {cy})">{escaped_text}</text></svg>"##,
        font_size = VERTICAL_TAB_FONT_SIZE,
    )
}

fn xml_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    #[test]
    fn xml_escape_escapes_special_characters() {
        assert_eq!(
            xml_escape(r#"A & B <C> "D" 'E'"#),
            "A &amp; B &lt;C&gt; &quot;D&quot; &apos;E&apos;"
        );
    }

    #[test]
    fn svg_font_family_stack_matches_gpui_fallbacks() {
        let inter_stack = svg_font_family_stack("Inter");
        assert!(inter_stack.starts_with("'Inter', 'Helvetica', 'Segoe UI'"));
        assert!(inter_stack.ends_with(", sans-serif"));

        let sys_stack = svg_font_family_stack(".SystemUIFont");
        assert!(sys_stack.starts_with("'System Font', '.SF NS', 'Helvetica Neue'"));
    }

    #[test]
    fn format_vertical_tab_svg_embeds_rotated_text_and_parses() {
        let stack = svg_font_family_stack("Inter");
        let svg_left = format_vertical_tab_svg(
            "Tools & Panels",
            &stack,
            "600",
            104.0,
            vertical_tab_rotation_deg(TabPosition::Left),
        );
        assert!(svg_left.contains(r#"width="18" height="104" viewBox="0 0 18 104""#));
        assert!(svg_left.contains(r#"transform="rotate(-90 9 52)""#));
        assert!(svg_left.contains(r#"dominant-baseline="central""#));
        assert!(svg_left.contains(r#"text-anchor="middle""#));
        assert!(svg_left.contains("Tools &amp; Panels"));

        let svg_right = format_vertical_tab_svg(
            "Inspector",
            &stack,
            "600",
            80.0,
            vertical_tab_rotation_deg(TabPosition::Right),
        );
        assert!(svg_right.contains(r#"transform="rotate(90 9 40)""#));

        let renderer = gpui_kit::SvgRenderer::new(Arc::new(()));
        assert!(renderer.parse_svg(svg_left.as_bytes()).is_ok());
        assert!(renderer.parse_svg(svg_right.as_bytes()).is_ok());
    }

    #[test]
    fn stack_child_corner_radii_covers_all_tab_positions_and_minimized() {
        let r = px(12.0);
        let z = px(0.0);
        let mk = |tl, tr, br, bl| Corners {
            top_left: tl,
            top_right: tr,
            bottom_right: br,
            bottom_left: bl,
        };

        assert_eq!(
            stack_child_corner_radii(TabPosition::Top, false, 12.0),
            (mk(r, r, z, z), mk(z, z, r, r))
        );
        assert_eq!(
            stack_child_corner_radii(TabPosition::Bottom, false, 12.0),
            (mk(z, z, r, r), mk(r, r, z, z))
        );
        assert_eq!(
            stack_child_corner_radii(TabPosition::Left, false, 12.0),
            (mk(r, z, z, r), mk(z, r, r, z))
        );
        assert_eq!(
            stack_child_corner_radii(TabPosition::Right, false, 12.0),
            (mk(z, r, r, z), mk(r, z, z, r))
        );
        assert_eq!(
            stack_child_corner_radii(TabPosition::Headless, false, 12.0),
            (Corners::all(z), Corners::all(r))
        );
        assert_eq!(
            stack_child_corner_radii(TabPosition::Top, true, 12.0),
            (Corners::all(r), Corners::all(z))
        );
        assert_eq!(
            stack_child_corner_radii(TabPosition::Top, false, 0.0),
            (Corners::all(z), Corners::all(z))
        );
    }
}

