use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::base::{Root, RootPlugin};
use gpui_kit::{
    canvas, div, px, rgb, rgba, size, AnyElement, App, Context, CursorStyle, DispatchPhase,
    ElementId, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ParentElement,
    Render, SharedString, Styled, Window,
};

use crate::locator::{hit_test_element, suggest_for_element};
use crate::protocol::{AgentEvent, AgentMode, RectDto, WireMessage};
use crate::script::TestStep;

use super::input::{resolve_window, snapshot_from_current_frame, window_index_for};
use super::transport::emit_wire_to;
use super::{now_epoch_ms, AgentGlobal};

pub(super) const PICK_OVERLAY_ID: &str = "tul-studio-pick-overlay";
pub(super) const HIGHLIGHT_OVERLAY_ID: &str = "tul-studio-highlight-overlay";
pub(super) const PAINT_FLASH_OVERLAY_ID: &str = "tul-studio-paint-flash-overlay";

#[derive(Clone, Debug)]
pub(super) struct ActiveHighlight {
    pub(super) window_id: Option<u64>,
    pub(super) bounds: RectDto,
    pub(super) parent_bounds: Option<RectDto>,
    pub(super) label: Option<String>,
    pub(super) expires_at: Instant,
}


pub struct StudioOverlayPlugin {
    window_id: u64,
}

impl StudioOverlayPlugin {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        if let Some((w, h)) = cx
            .try_global::<AgentGlobal>()
            .and_then(|g| g.viewport_override)
        {
            window.resize(size(px(w), px(h)));
        }
        Self {
            window_id: window.window_handle().window_id().as_u64(),
        }
    }
}

impl RootPlugin for StudioOverlayPlugin {
    fn decorate(
        &self,
        surface: AnyElement,
        _root: &Root,
        _window: &mut Window,
        _cx: &mut App,
    ) -> impl IntoElement {
        surface
    }
}

impl Render for StudioOverlayPlugin {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(global) = cx.try_global::<AgentGlobal>() else {
            return div().into_any_element();
        };
        let mode = global.mode;
        let paint_flashing = global.paint_flashing;
        let event_monitor = global.event_monitor;
        let render_seq = if paint_flashing {
            global.render_count.fetch_add(1, Ordering::Relaxed) + 1
        } else {
            0
        };
        let pick_hover = global.pick_hover.clone();
        let highlight = global.highlight.as_ref().and_then(|h| {
            let matches_window = h.window_id.is_none_or(|wid| wid == self.window_id);
            (matches_window && h.expires_at > Instant::now()).then(|| h.clone())
        });
        let active_writer = Arc::clone(&global.active_writer);
        let win_id = self.window_id;

        let mut layer = div().size_full().relative();

        if mode == AgentMode::Record || event_monitor {
            layer = layer.child(
                canvas(
                    |_, _, _| {},
                    move |_, _, window, _| {
                        window.on_mouse_event::<MouseDownEvent>(move |ev, phase, window, cx| {
                            if phase != DispatchPhase::Capture {
                                return;
                            }
                            let Some(g) = cx.try_global::<AgentGlobal>() else {
                                return;
                            };
                            let should_record = g.mode == AgentMode::Record && !g.is_dispatching;
                            let monitor = g.event_monitor;
                            if !should_record && !monitor {
                                return;
                            }
                            let writer_slot = Arc::clone(&g.active_writer);
                            let win_idx = window_index_for(window, cx);
                            let snap = snapshot_from_current_frame(window, win_idx, true);
                            let x = f32::from(ev.position.x);
                            let y = f32::from(ev.position.y);
                            let hit = hit_test_element(&snap, x, y);
                            if monitor {
                                let target_desc = hit
                                    .as_ref()
                                    .map(|el| el.id.as_str())
                                    .unwrap_or("<root>");
                                emit_wire_to(
                                    &writer_slot,
                                    WireMessage::Event {
                                        event: AgentEvent::ObservedEvent {
                                            kind: "mousedown".to_string(),
                                            detail: format!(
                                                "{:?} #{target_desc} @ ({x:.0}, {y:.0})",
                                                ev.button
                                            ),
                                            timestamp_ms: now_epoch_ms(),
                                        },
                                    },
                                );
                            }
                            if should_record && let Some(el) = hit {
                                let locator = suggest_for_element(&el, &snap);
                                let step = if ev.button == MouseButton::Right {
                                    TestStep::RightClick { locator }
                                } else if ev.click_count >= 2 {
                                    TestStep::DoubleClick { locator }
                                } else {
                                    TestStep::Click { locator }
                                };
                                emit_wire_to(
                                    &writer_slot,
                                    WireMessage::Event {
                                        event: AgentEvent::RecordedStep { step },
                                    },
                                );
                            }
                        });
                    },
                )
                .absolute()
                .inset_0(),
            );
        }

        if mode == AgentMode::PickLocator {
            let writer_move = Arc::clone(&active_writer);
            let writer_click = active_writer;
            let mut pick_layer = div()
                .id(PICK_OVERLAY_ID)
                .absolute()
                .inset_0()
                .cursor(CursorStyle::Crosshair)
                .bg(rgba(0x00aaff08))
                .on_mouse_move(move |ev, window, cx| {
                    let win_idx = window_index_for(window, cx);
                    let snap = snapshot_from_current_frame(window, win_idx, true);
                    let x = f32::from(ev.position.x);
                    let y = f32::from(ev.position.y);
                    let hit = hit_test_element(&snap, x, y);
                    let suggested = hit.as_ref().map(|el| suggest_for_element(el, &snap));

                    let next_hover = hit.as_ref().zip(suggested.as_ref()).map(|(el, loc)| {
                        (win_id, el.bounds, loc.to_rust_code())
                    });
                    if cx.has_global::<AgentGlobal>() {
                        let g = cx.global_mut::<AgentGlobal>();
                        if g.pick_hover != next_hover {
                            g.pick_hover = next_hover;
                            cx.refresh_windows();
                        }
                    }
                    emit_wire_to(
                        &writer_move,
                        WireMessage::Event {
                            event: AgentEvent::ElementHovered {
                                window_index: win_idx,
                                element: hit,
                                suggested_locator: suggested,
                            },
                        },
                    );
                })
                .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                    cx.stop_propagation();
                    let win_idx = window_index_for(window, cx);
                    let snap = snapshot_from_current_frame(window, win_idx, true);
                    let x = f32::from(ev.position.x);
                    let y = f32::from(ev.position.y);
                    if let Some(el) = hit_test_element(&snap, x, y) {
                        let suggested = suggest_for_element(&el, &snap);
                        if cx.has_global::<AgentGlobal>() {
                            let g = cx.global_mut::<AgentGlobal>();
                            g.mode = AgentMode::Idle;
                            g.pick_hover = None;
                        }
                        emit_wire_to(
                            &writer_click,
                            WireMessage::Event {
                                event: AgentEvent::ElementPicked {
                                    window_index: win_idx,
                                    element: el,
                                    suggested_locator: suggested,
                                },
                            },
                        );
                        cx.refresh_windows();
                    }
                });

            if let Some((hover_wid, bounds, label)) = pick_hover
                && hover_wid == self.window_id
            {
                pick_layer = pick_layer.child(render_highlight_box(
                    bounds,
                    None,
                    Some(&label),
                    true,
                ));
            }
            layer = layer.child(pick_layer);
        }

        if let Some(hl) = highlight {
            layer = layer.child(render_highlight_box(
                hl.bounds,
                hl.parent_bounds,
                hl.label.as_deref(),
                false,
            ));
        }

        if paint_flashing {
            let border_col = if render_seq % 2 == 0 {
                rgba(0x22c55eaa)
            } else {
                rgba(0x4ade80cc)
            };
            layer = layer.child(
                div()
                    .id(PAINT_FLASH_OVERLAY_ID)
                    .absolute()
                    .inset_0()
                    .border_2()
                    .border_color(border_col)
                    .bg(rgba(0x22c55e10))
                    .child(
                        div()
                            .absolute()
                            .top(px(4.0))
                            .right(px(6.0))
                            .px(px(6.0))
                            .py(px(1.0))
                            .rounded(px(3.0))
                            .bg(rgb(0x16a34a))
                            .text_color(rgb(0xffffff))
                            .text_size(px(10.0))
                            .child(SharedString::from(format!("PAINT #{render_seq}"))),
                    ),
            );
        }

        layer.into_any_element()
    }
}

fn render_margin_band(x: f32, y: f32, w: f32, h: f32) -> Option<AnyElement> {
    if w <= 0.5 || h <= 0.5 {
        return None;
    }
    Some(
        div()
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(w))
            .h(px(h))
            .bg(rgba(0xf9731634))
            .into_any_element(),
    )
}

fn render_highlight_box(
    bounds: RectDto,
    parent_bounds: Option<RectDto>,
    label: Option<&str>,
    is_pick: bool,
) -> AnyElement {
    let border_col = if is_pick {
        rgb(0x22d3ee)
    } else if parent_bounds.is_some() {
        rgb(0x38bdf8)
    } else {
        rgb(0xf59e0b)
    };
    let fill_col = if is_pick {
        rgba(0x22d3ee24)
    } else if parent_bounds.is_some() {
        rgba(0x38bdf828)
    } else {
        rgba(0xf59e0b22)
    };

    let mut content_box = div()
        .id(HIGHLIGHT_OVERLAY_ID)
        .absolute()
        .left(px(bounds.x))
        .top(px(bounds.y))
        .w(px(bounds.width.max(2.0)))
        .h(px(bounds.height.max(2.0)))
        .border_2()
        .border_color(border_col)
        .bg(fill_col);

    if let Some(lbl) = label
        && !lbl.is_empty()
    {
        let pill_top = if bounds.y > 22.0 { px(-20.0) } else { px(2.0) };
        content_box = content_box.child(
            div()
                .absolute()
                .left(px(0.0))
                .top(pill_top)
                .px(px(6.0))
                .py(px(1.0))
                .rounded(px(3.0))
                .bg(border_col)
                .text_color(rgb(0x09090b))
                .text_size(px(10.0))
                .whitespace_nowrap()
                .child(SharedString::from(lbl.to_string())),
        );
    }

    let Some(parent) = parent_bounds else {
        return content_box.into_any_element();
    };

    let mut wrapper = div().absolute().inset_0();
    let p_right = parent.x + parent.width;
    let p_bottom = parent.y + parent.height;
    let b_right = bounds.x + bounds.width;
    let b_bottom = bounds.y + bounds.height;

    if let Some(top_band) = render_margin_band(parent.x, parent.y, parent.width, bounds.y - parent.y)
    {
        wrapper = wrapper.child(top_band);
    }
    if let Some(bot_band) = render_margin_band(parent.x, b_bottom, parent.width, p_bottom - b_bottom)
    {
        wrapper = wrapper.child(bot_band);
    }
    if let Some(left_band) =
        render_margin_band(parent.x, bounds.y, bounds.x - parent.x, bounds.height)
    {
        wrapper = wrapper.child(left_band);
    }
    if let Some(right_band) =
        render_margin_band(b_right, bounds.y, p_right - b_right, bounds.height)
    {
        wrapper = wrapper.child(right_band);
    }
    wrapper = wrapper.child(content_box);
    wrapper.into_any_element()
}

pub fn element_id_to_string(id: &ElementId) -> String {
    match id {
        ElementId::Name(s) => s.to_string(),
        ElementId::NamedInteger(s, n) => format!("{s}-{n}"),
        ElementId::NamedChild(parent, child) => {
            format!("{}:{child}", element_id_to_string(parent))
        }
        ElementId::Integer(n) => n.to_string(),
        ElementId::View(entity_id) => format!("view:{entity_id:?}"),
        ElementId::Uuid(u) => u.to_string(),
        other => format!("{other:?}"),
    }
}

pub(super) fn apply_highlight_request(
    window_index: Option<usize>,
    bounds: Option<RectDto>,
    parent_bounds: Option<RectDto>,
    label: Option<String>,
    duration_ms: u64,
    cx: &mut App,
) {
    let wid = resolve_window(window_index, cx)
        .ok()
        .map(|(_, h, _)| h.window_id().as_u64());
    if cx.has_global::<AgentGlobal>() {
        let g = cx.global_mut::<AgentGlobal>();
        g.highlight = bounds.map(|b| ActiveHighlight {
            window_id: wid,
            bounds: b,
            parent_bounds,
            label,
            expires_at: Instant::now() + Duration::from_millis(duration_ms.max(50)),
        });
    }
    cx.refresh_windows();
    if duration_ms > 0 {
        let dur = Duration::from_millis(duration_ms);
        cx.spawn(async move |cx| {
            cx.background_executor().timer(dur).await;
            cx.update(|cx| {
                if cx.has_global::<AgentGlobal>() {
                    let g = cx.global_mut::<AgentGlobal>();
                    if g.highlight
                        .as_ref()
                        .is_some_and(|h| h.expires_at <= Instant::now())
                    {
                        g.highlight = None;
                        cx.refresh_windows();
                    }
                }
            });
        })
        .detach();
    }
}

pub(super) fn is_internal_overlay_path(path: &[String]) -> bool {
    path.iter().any(|seg| {
        seg == PICK_OVERLAY_ID || seg == HIGHLIGHT_OVERLAY_ID || seg == PAINT_FLASH_OVERLAY_ID
    })
}

