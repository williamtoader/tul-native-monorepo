use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::base::TestTextExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::tag::Tag;
use gpui_kit::component::Sizable as _;
use gpui_kit::{
    canvas, div, img, px, rgb, rgba, AnyElement, App, Bounds, Context, CursorStyle, Entity,
    FocusHandle, Focusable, FontWeight, InteractiveElement, IntoElement, KeyDownEvent, KeyUpEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ObjectFit, ParentElement, Pixels,
    Point, Render, ScrollDelta, ScrollEvent, SharedString, Styled, StyledImage,
    TestSupportExt as _, Window,
};
use tul_gpui::ComponentContext;

use crate::protocol::AgentMode;
use crate::studio::panels::{empty_state, panel_toolbar, v_divider};
use crate::studio::state::{PreviewOverlay, StudioState};

const PREVIEW_MIN_ZOOM: f32 = 0.15;
const PREVIEW_MAX_ZOOM: f32 = 8.0;
const PREVIEW_FIT_PADDING: f32 = 16.0;

pub struct PreviewPanel {
    ctx: ComponentContext,
    studio: Entity<StudioState>,
    viewport_bounds: Rc<Cell<Bounds<Pixels>>>,
    artboard_bounds: Rc<Cell<Bounds<Pixels>>>,
    zoom: f32,
    pan: (f32, f32),
    fit_mode: bool,
    space_held: bool,
    pan_drag_start: Option<(Point<Pixels>, (f32, f32))>,
    focus_handle: FocusHandle,
}

impl PreviewPanel {
    pub fn new(
        ctx: ComponentContext,
        studio: Entity<StudioState>,
        cx: &mut Context<Self>,
    ) -> Self {
        let (devtools_domain, chrome_domain) = {
            let st = studio.read(cx);
            (st.devtools_domain.clone(), st.chrome_domain.clone())
        };
        cx.observe(&devtools_domain, |_, _, cx| cx.notify()).detach();
        cx.observe(&chrome_domain, |_, _, cx| cx.notify()).detach();
        Self {
            ctx,
            studio,
            viewport_bounds: Rc::new(Cell::new(Bounds::default())),
            artboard_bounds: Rc::new(Cell::new(Bounds::default())),
            zoom: 1.0,
            pan: (0.0, 0.0),
            fit_mode: true,
            space_held: false,
            pan_drag_start: None,
            focus_handle: cx.focus_handle(),
        }
    }

    fn viewport_size(&self) -> (f32, f32) {
        let vp = self.viewport_bounds.get();
        (f32::from(vp.size.width), f32::from(vp.size.height))
    }

    fn target_dims(&self, cx: &App) -> (f32, f32) {
        let s = self.studio.read(cx);
        let snap = s
            .snapshot
            .as_ref()
            .map(|sn| (sn.window.width, sn.window.height));
        let win = s
            .windows
            .get(s.active_window_index)
            .map(|w| (w.width, w.height));
        let (w, h) = snap.or(win).unwrap_or((s.viewport_w, s.viewport_h));
        (w.max(1.0), h.max(1.0))
    }

    fn compute_fit_zoom(vp_w: f32, vp_h: f32, target_w: f32, target_h: f32) -> f32 {
        if vp_w <= 1.0 || vp_h <= 1.0 {
            return 1.0;
        }
        let avail_w = (vp_w - PREVIEW_FIT_PADDING).max(16.0);
        let avail_h = (vp_h - PREVIEW_FIT_PADDING).max(16.0);
        (avail_w / target_w)
            .min(avail_h / target_h)
            .clamp(PREVIEW_MIN_ZOOM, PREVIEW_MAX_ZOOM)
    }

    fn effective_zoom(&self, target_w: f32, target_h: f32) -> f32 {
        if self.fit_mode {
            let (vp_w, vp_h) = self.viewport_size();
            Self::compute_fit_zoom(vp_w, vp_h, target_w, target_h)
        } else {
            self.zoom.clamp(PREVIEW_MIN_ZOOM, PREVIEW_MAX_ZOOM)
        }
    }

    fn clamp_pan(&mut self, target_w: f32, target_h: f32) {
        let (vp_w, vp_h) = self.viewport_size();
        if vp_w <= 1.0 || vp_h <= 1.0 {
            return;
        }
        let z = self.zoom.clamp(PREVIEW_MIN_ZOOM, PREVIEW_MAX_ZOOM);
        let art_w = target_w * z;
        let art_h = target_h * z;
        let min_vis_x = 48.0_f32.min(art_w).min(vp_w * 0.5);
        let min_vis_y = 48.0_f32.min(art_h).min(vp_h * 0.5);
        let base_left = (vp_w - art_w) * 0.5;
        let base_top = (vp_h - art_h) * 0.5;
        let min_pan_x = (min_vis_x - art_w) - base_left;
        let max_pan_x = (vp_w - min_vis_x) - base_left;
        let min_pan_y = (min_vis_y - art_h) - base_top;
        let max_pan_y = (vp_h - min_vis_y) - base_top;
        self.pan = (
            self.pan.0.clamp(min_pan_x, max_pan_x),
            self.pan.1.clamp(min_pan_y, max_pan_y),
        );
    }

    fn ensure_manual_mode(&mut self, target_w: f32, target_h: f32) {
        if self.fit_mode {
            self.zoom = self.effective_zoom(target_w, target_h);
            self.pan = (0.0, 0.0);
            self.fit_mode = false;
        }
    }

    fn zoom_at(
        &mut self,
        new_zoom: f32,
        anchor_vp: (f32, f32),
        target_w: f32,
        target_h: f32,
    ) {
        self.ensure_manual_mode(target_w, target_h);
        let old_z = self.zoom.clamp(PREVIEW_MIN_ZOOM, PREVIEW_MAX_ZOOM);
        let new_z = new_zoom.clamp(PREVIEW_MIN_ZOOM, PREVIEW_MAX_ZOOM);
        let (vp_w, vp_h) = self.viewport_size();
        if vp_w > 1.0 && vp_h > 1.0 {
            let old_left = (vp_w - target_w * old_z) * 0.5 + self.pan.0;
            let old_top = (vp_h - target_h * old_z) * 0.5 + self.pan.1;
            let tx = (anchor_vp.0 - old_left) / old_z;
            let ty = (anchor_vp.1 - old_top) / old_z;
            let new_base_left = (vp_w - target_w * new_z) * 0.5;
            let new_base_top = (vp_h - target_h * new_z) * 0.5;
            self.pan = (
                anchor_vp.0 - tx * new_z - new_base_left,
                anchor_vp.1 - ty * new_z - new_base_top,
            );
        }
        self.zoom = new_z;
        self.clamp_pan(target_w, target_h);
    }

    fn reset_fit(&mut self) {
        self.fit_mode = true;
        self.pan = (0.0, 0.0);
    }

    fn set_zoom_centered(&mut self, new_zoom: f32, target_w: f32, target_h: f32) {
        self.fit_mode = false;
        self.zoom = new_zoom.clamp(PREVIEW_MIN_ZOOM, PREVIEW_MAX_ZOOM);
        self.clamp_pan(target_w, target_h);
    }

    fn handle_key_down(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let mods = &ev.keystroke.modifiers;
        if !mods.platform && !mods.control && !mods.alt {
            if ev.keystroke.key.as_str() == "space" {
                if !self.space_held {
                    self.space_held = true;
                    cx.notify();
                }
                cx.stop_propagation();
            }
            return;
        }
        if mods.platform || mods.control {
            let (tw, th) = self.target_dims(cx);
            let cur = self.effective_zoom(tw, th);
            match ev.keystroke.key.as_str() {
                "0" => {
                    self.reset_fit();
                    cx.notify();
                    cx.stop_propagation();
                }
                "1" => {
                    self.set_zoom_centered(1.0, tw, th);
                    cx.notify();
                    cx.stop_propagation();
                }
                "=" | "+" => {
                    self.set_zoom_centered(cur * 1.25, tw, th);
                    cx.notify();
                    cx.stop_propagation();
                }
                "-" => {
                    self.set_zoom_centered(cur / 1.25, tw, th);
                    cx.notify();
                    cx.stop_propagation();
                }
                _ => {}
            }
        }
    }

    fn handle_key_up(&mut self, ev: &KeyUpEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if ev.keystroke.key.as_str() == "space" && self.space_held {
            self.space_held = false;
            self.pan_drag_start = None;
            cx.notify();
        }
    }
}

impl Focusable for PreviewPanel {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for PreviewPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.ctx.theme(cx);
        let (
            is_connected,
            live_preview_enabled,
            paint_flashing,
            agent_mode,
            windows,
            active_idx,
            vw,
            vh,
            shot_size,
            preview_img,
            hovered,
            active_overlay,
            snapshot_window,
            status_text,
            last_error,
        ) = {
            let s = self.studio.read(cx);
            (
                s.is_connected(),
                s.live_preview_enabled,
                s.paint_flashing,
                s.agent_mode,
                s.windows.clone(),
                s.active_window_index,
                s.viewport_w,
                s.viewport_h,
                s.latest_screenshot_size,
                s.active_preview_image(),
                s.hovered_element.clone(),
                s.hovered_preview_overlay
                    .clone()
                    .or_else(|| s.selected_preview_overlay.clone()),
                s.snapshot
                    .as_ref()
                    .map(|sn| (sn.window.width, sn.window.height)),
                s.status_text.clone(),
                s.last_error.clone(),
            )
        };

        let (target_w, target_h) = snapshot_window
            .or_else(|| windows.get(active_idx).map(|w| (w.width, w.height)))
            .unwrap_or((vw, vh));
        let target_w = target_w.max(1.0);
        let target_h = target_h.max(1.0);
        let scale = self.effective_zoom(target_w, target_h);
        let pan = if self.fit_mode { (0.0, 0.0) } else { self.pan };

        let st_toggle_live = self.studio.clone();
        let st_refresh = self.studio.clone();
        let st_shot = self.studio.clone();
        let st_pick = self.studio.clone();
        let st_rec = self.studio.clone();
        let st_paint_flash = self.studio.clone();
        let st_clear_trace = self.studio.clone();
        let st_empty_cta = self.studio.clone();
        let st_click_through = self.studio.clone();

        let next_pick = if agent_mode == AgentMode::PickLocator {
            AgentMode::Idle
        } else {
            AgentMode::PickLocator
        };
        let next_rec = if agent_mode == AgentMode::Record {
            AgentMode::Idle
        } else {
            AgentMode::Record
        };

        let mut toolbar = panel_toolbar(&theme).child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(5.0))
                .child({
                    let b = Button::new("preview-toggle-live-btn")
                        .xsmall()
                        .icon(IconName::Eye)
                        .label(if live_preview_enabled {
                            "Live Preview: On"
                        } else {
                            "Live Preview: Off"
                        })
                        .tooltip("Toggle continuous sandbox screenshot & DOM streaming");
                    let b = if live_preview_enabled {
                        b.info().outline()
                    } else {
                        b.outline()
                    };
                    b.on_click(move |_, _, cx| {
                        st_toggle_live.update(cx, |s, cx| {
                            s.set_live_preview_enabled(!live_preview_enabled, cx);
                        });
                    })
                })
                .child(
                    Button::new("preview-refresh-btn")
                        .outline()
                        .xsmall()
                        .icon(IconName::Scan)
                        .label("Refresh")
                        .tooltip("Refresh sandbox UI snapshot & screenshot (⌘⇧S)")
                        .on_click(move |_, _, cx| {
                            st_refresh.update(cx, |s, cx| s.refresh_snapshot_and_screenshot(cx));
                        }),
                )
                .child(
                    Button::new("preview-shot-btn")
                        .outline()
                        .xsmall()
                        .icon(IconName::Image)
                        .label("Screenshot")
                        .tooltip("Capture a still screenshot from the running sandbox")
                        .on_click(move |_, _, cx| {
                            st_shot.update(cx, |s, cx| s.take_screenshot(cx));
                        }),
                )
                .child(v_divider(&theme))
                .child({
                    let b = Button::new("preview-pick-btn")
                        .xsmall()
                        .icon(IconName::Pipette)
                        .label(if agent_mode == AgentMode::PickLocator {
                            "Picking…"
                        } else {
                            "Pick Locator"
                        })
                        .tooltip("Toggle interactive element locator picker (⌘⇧C)");
                    let b = if agent_mode == AgentMode::PickLocator {
                        b.info().outline()
                    } else {
                        b.outline()
                    };
                    b.on_click(move |_, _, cx| {
                        st_pick.update(cx, |s, cx| s.set_agent_mode(next_pick, cx));
                    })
                })
                .child({
                    let b = Button::new("preview-rec-btn")
                        .xsmall()
                        .icon(IconName::Circle)
                        .label(if agent_mode == AgentMode::Record {
                            "Recording…"
                        } else {
                            "Record"
                        })
                        .tooltip("Toggle recording sandbox interactions as test steps");
                    let b = if agent_mode == AgentMode::Record {
                        b.danger().outline()
                    } else {
                        b.outline()
                    };
                    b.on_click(move |_, _, cx| {
                        st_rec.update(cx, |s, cx| s.set_agent_mode(next_rec, cx));
                    })
                })
                .child({
                    let b = Button::new("preview-paint-flash-btn")
                        .xsmall()
                        .label(if paint_flashing {
                            "Paint Flash: On"
                        } else {
                            "Paint Flash"
                        })
                        .tooltip("Toggle repaint-region highlight overlay in sandbox");
                    let b = if paint_flashing {
                        b.info().outline()
                    } else {
                        b.outline()
                    };
                    b.on_click(move |_, _, cx| {
                        st_paint_flash.update(cx, |s, cx| s.toggle_paint_flashing(cx));
                    })
                }),
        );

        let mut right_badges = div().flex().flex_row().items_center().gap(px(6.0));
        if windows.len() > 1 {
            for win in &windows {
                let idx = win.index;
                let st_win = self.studio.clone();
                let b = Button::new(SharedString::from(format!("preview-win-{idx}")))
                    .xsmall()
                    .label(format!("Win #{idx}"))
                    .tooltip(format!("Switch live preview to target window #{idx}"));
                let b = if idx == active_idx {
                    b.secondary()
                } else {
                    b.outline()
                };
                right_badges = right_badges.child(b.on_click(move |_, _, cx| {
                    st_win.update(cx, |s, cx| {
                        s.active_window_index = idx;
                        s.refresh_snapshot_and_screenshot(cx);
                    });
                }));
            }
        }

        let zoom_label = if self.fit_mode {
            format!("Fit ({:.0}%)", scale * 100.0)
        } else {
            format!("{:.0}%", scale * 100.0)
        };
        right_badges = right_badges
            .child(
                Button::new("preview-zoom-out-btn")
                    .outline()
                    .xsmall()
                    .min_w(px(22.0))
                    .label("-")
                    .tooltip("Zoom Out")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_zoom_centered(scale / 1.25, target_w, target_h);
                        cx.notify();
                    })),
            )
            .child(
                Button::new("preview-zoom-fit-btn")
                    .outline()
                    .xsmall()
                    .label(zoom_label)
                    .tooltip("Click to Fit (Cmd/Ctrl+0)")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.reset_fit();
                        cx.notify();
                    })),
            )
            .child(
                Button::new("preview-zoom-in-btn")
                    .outline()
                    .xsmall()
                    .label("+")
                    .tooltip("Zoom In")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_zoom_centered(scale * 1.25, target_w, target_h);
                        cx.notify();
                    })),
            )
            .child(
                Button::new("preview-zoom-100-btn")
                    .outline()
                    .xsmall()
                    .label("100%")
                    .tooltip("Actual Size (Cmd/Ctrl+1)")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_zoom_centered(1.0, target_w, target_h);
                        cx.notify();
                    })),
            );

        let dims_label = match shot_size {
            Some((w, h)) => format!("Window {vw:.0}×{vh:.0} • PNG {w}×{h}"),
            None => format!("Target {vw:.0}×{vh:.0}"),
        };
        right_badges = right_badges.child(
            div()
                .id("studio-preview-dims")
                .test_support()
                .child(Tag::secondary().outline().child(div().test_text(dims_label.clone()).child(dims_label))),
        );
        toolbar = toolbar.child(right_badges);

        let mut body = div()
            .flex_1()
            .min_h_0()
            .size_full()
            .p(px(12.0))
            .bg(theme.bg_base)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(8.0));

        if let Some((img_arc, trace_label)) = preview_img {
            if let Some(ref lbl) = trace_label {
                body = body.child(
                    div()
                        .flex_none()
                        .w_full()
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(6.0))
                        .bg(theme.bg_tab_active)
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(12.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(format!("Trace Screenshot — {lbl}")),
                        )
                        .child(
                            Button::new("preview-back-live-btn")
                                .outline()
                                .xsmall()
                                .label("Show Live Capture")
                                .tooltip("Exit historical trace frame and resume live sandbox view")
                                .on_click(move |_, _, cx| {
                                    st_clear_trace.update(cx, |s, cx| s.select_trace_step(None, cx));
                                }),
                        ),
                );
            }

            let vp_prepaint = Rc::clone(&self.viewport_bounds);
            let self_entity = cx.entity_id();
            let art_prepaint = Rc::clone(&self.artboard_bounds);
            let art_for_click = Rc::clone(&self.artboard_bounds);
            let (vp_w, vp_h) = self.viewport_size();
            let draw_w = target_w * scale;
            let draw_h = target_h * scale;
            let (art_left, art_top) = if vp_w > 1.0 && vp_h > 1.0 {
                (
                    (vp_w - draw_w) * 0.5 + pan.0,
                    (vp_h - draw_h) * 0.5 + pan.1,
                )
            } else {
                (8.0 + pan.0, 8.0 + pan.1)
            };

            let overlay_el = if trace_label.is_none() {
                active_overlay
                    .as_ref()
                    .map(|ov| render_preview_highlight_overlay(ov, scale))
            } else {
                None
            };

            let space_held = self.space_held;
            let is_panning = self.pan_drag_start.is_some();
            let mut preview_canvas = div()
                .id("preview-capture-canvas")
                .absolute()
                .left(px(art_left))
                .top(px(art_top))
                .w(px(draw_w))
                .h(px(draw_h))
                .on_mouse_down(MouseButton::Left, move |ev, _, cx| {
                    if space_held || is_panning {
                        return;
                    }
                    let art = art_for_click.get();
                    let aw = f32::from(art.size.width);
                    let ah = f32::from(art.size.height);
                    if aw <= 0.0 || ah <= 0.0 {
                        return;
                    }
                    let tx = f32::from(ev.position.x - art.origin.x) / scale;
                    let ty = f32::from(ev.position.y - art.origin.y) / scale;
                    if tx >= 0.0 && ty >= 0.0 && tx <= target_w && ty <= target_h {
                        st_click_through.update(cx, |s, cx| {
                            s.forward_preview_click(tx, ty, cx);
                        });
                    }
                })
                .child(img(img_arc).size_full().object_fit(ObjectFit::Fill))
                .child(
                    canvas(
                        move |bounds, _, _| {
                            art_prepaint.set(bounds);
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .inset_0(),
                );
            if let Some(ov_el) = overlay_el {
                preview_canvas = preview_canvas.child(ov_el);
            }

            let viewport_measure = canvas(
                move |bounds, _, cx| {
                    let prev = vp_prepaint.get();
                    vp_prepaint.set(bounds);
                    let w = f32::from(bounds.size.width);
                    let h = f32::from(bounds.size.height);
                    let pw = f32::from(prev.size.width);
                    let ph = f32::from(prev.size.height);
                    if (w - pw).abs() > 0.5 || (h - ph).abs() > 0.5 {
                        cx.defer(move |cx| cx.notify(self_entity));
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0();

            let vp_cursor = if self.pan_drag_start.is_some() {
                CursorStyle::ClosedHand
            } else if self.space_held {
                CursorStyle::OpenHand
            } else {
                CursorStyle::Arrow
            };

            body = body.child(
                div()
                    .id("preview-viewport")
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .size_full()
                    .overflow_hidden()
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(theme.border)
                    .bg(rgb(0x0b0e14))
                    .cursor(vp_cursor)
                    .on_scroll(cx.listener(move |this, ev: &ScrollEvent, _window, cx| {
                        let (dx, dy) = match ev.delta {
                            ScrollDelta::Pixels(p) => (f32::from(p.x), f32::from(p.y)),
                            ScrollDelta::Lines(l) => (l.x * 24.0, l.y * 24.0),
                        };
                        let vp = this.viewport_bounds.get();
                        let anchor = (
                            f32::from(ev.position.x - vp.origin.x),
                            f32::from(ev.position.y - vp.origin.y),
                        );
                        let is_zoom_gesture = ev.modifiers.platform
                            || ev.modifiers.control
                            || matches!(ev.delta, ScrollDelta::Lines(_));
                        if is_zoom_gesture {
                            let raw_dy = match ev.delta {
                                ScrollDelta::Pixels(p) => f32::from(p.y) * 0.004,
                                ScrollDelta::Lines(l) => l.y * 0.12,
                            };
                            let factor = (1.0 + raw_dy).clamp(0.75, 1.35);
                            let cur = this.effective_zoom(target_w, target_h);
                            this.zoom_at(cur * factor, anchor, target_w, target_h);
                        } else {
                            this.ensure_manual_mode(target_w, target_h);
                            this.pan = (this.pan.0 + dx, this.pan.1 + dy);
                            this.clamp_pan(target_w, target_h);
                        }
                        cx.notify();
                        cx.stop_propagation();
                    }))
                    .on_mouse_down(
                        MouseButton::Middle,
                        cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                            window.focus(&this.focus_handle, cx);
                            this.ensure_manual_mode(target_w, target_h);
                            this.pan_drag_start = Some((ev.position, this.pan));
                            cx.notify();
                            cx.stop_propagation();
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                            window.focus(&this.focus_handle, cx);
                            this.ensure_manual_mode(target_w, target_h);
                            this.pan_drag_start = Some((ev.position, this.pan));
                            cx.notify();
                            cx.stop_propagation();
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                            window.focus(&this.focus_handle, cx);
                            if this.space_held {
                                this.ensure_manual_mode(target_w, target_h);
                                this.pan_drag_start = Some((ev.position, this.pan));
                                cx.notify();
                                cx.stop_propagation();
                            }
                        }),
                    )
                    .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _window, cx| {
                        if let Some((start_pos, start_pan)) = this.pan_drag_start {
                            let dx = f32::from(ev.position.x - start_pos.x);
                            let dy = f32::from(ev.position.y - start_pos.y);
                            this.pan = (start_pan.0 + dx, start_pan.1 + dy);
                            this.clamp_pan(target_w, target_h);
                            cx.notify();
                        }
                    }))
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|this, _ev: &MouseUpEvent, _window, cx| {
                            if this.pan_drag_start.take().is_some() {
                                cx.notify();
                            }
                        }),
                    )
                    .on_mouse_up_out(
                        MouseButton::Left,
                        cx.listener(|this, _ev: &MouseUpEvent, _window, cx| {
                            if this.pan_drag_start.take().is_some() {
                                cx.notify();
                            }
                        }),
                    )
                    .on_mouse_up(
                        MouseButton::Middle,
                        cx.listener(|this, _ev: &MouseUpEvent, _window, cx| {
                            if this.pan_drag_start.take().is_some() {
                                cx.notify();
                            }
                        }),
                    )
                    .on_mouse_up_out(
                        MouseButton::Middle,
                        cx.listener(|this, _ev: &MouseUpEvent, _window, cx| {
                            if this.pan_drag_start.take().is_some() {
                                cx.notify();
                            }
                        }),
                    )
                    .on_mouse_up(
                        MouseButton::Right,
                        cx.listener(|this, _ev: &MouseUpEvent, _window, cx| {
                            if this.pan_drag_start.take().is_some() {
                                cx.notify();
                            }
                        }),
                    )
                    .on_mouse_up_out(
                        MouseButton::Right,
                        cx.listener(|this, _ev: &MouseUpEvent, _window, cx| {
                            if this.pan_drag_start.take().is_some() {
                                cx.notify();
                            }
                        }),
                    )
                    .child(viewport_measure)
                    .child(preview_canvas),
            );
        } else {
            let (title, subtitle, cta) = if is_connected {
                if live_preview_enabled {
                    (
                        "Waiting for Frame",
                        last_error.unwrap_or(status_text),
                        Button::new("preview-empty-shot")
                            .outline()
                            .small()
                            .icon(IconName::Image)
                            .label("Capture Screenshot")
                            .tooltip("Capture initial screenshot from connected sandbox")
                            .on_click(move |_, _, cx| {
                                st_empty_cta.update(cx, |s, cx| s.take_screenshot(cx));
                            }),
                    )
                } else {
                    (
                        "Live Preview Off (Faster Execution)",
                        if last_error.is_none() {
                            "Enable Live Preview or capture a screenshot on demand.".to_string()
                        } else {
                            last_error.unwrap_or(status_text)
                        },
                        Button::new("preview-empty-enable-live")
                            .secondary()
                            .small()
                            .icon(IconName::Eye)
                            .label("Enable Live Preview")
                            .tooltip("Turn on live screenshot streaming for connected sandbox")
                            .on_click(move |_, _, cx| {
                                st_empty_cta.update(cx, |s, cx| s.set_live_preview_enabled(true, cx));
                            }),
                    )
                }
            } else {
                (
                    "No Live Sandbox Running",
                    last_error.unwrap_or(status_text),
                    Button::new("preview-empty-launch")
                        .secondary()
                        .small()
                        .icon(IconName::Play)
                        .label("Launch Target App")
                        .tooltip("Launch the configured sandbox target app (⌘L)")
                        .on_click(move |_, _, cx| {
                            st_empty_cta.update(cx, |s, cx| s.launch(cx));
                        }),
                )
            };
            body = body.child(empty_state(
                IconName::Monitor,
                title,
                subtitle,
                Some(cta),
                &theme,
            ));
        }

        if let Some(el) = hovered {
            body = body.child(
                div()
                    .flex_none()
                    .w_full()
                    .px(px(10.0))
                    .py(px(5.0))
                    .rounded(px(6.0))
                    .bg(theme.bg_tab)
                    .border_1()
                    .border_color(theme.accent)
                    .text_size(px(11.5))
                    .child(format!(
                        "Hover: #{} role={} bounds=({:.0},{:.0} {:.0}×{:.0})",
                        el.id,
                        el.role.as_deref().unwrap_or("-"),
                        el.bounds.x,
                        el.bounds.y,
                        el.bounds.width,
                        el.bounds.height,
                    )),
            );
        }

        div()
            .id("tul-studio-preview-root")
            .test_support()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.bg_panel)
            .text_color(theme.text_primary)
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_key_up(cx.listener(Self::handle_key_up))
            .child(toolbar)
            .child(body)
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

fn render_preview_highlight_overlay(overlay: &PreviewOverlay, scale: f32) -> AnyElement {
    let bx = overlay.bounds.x * scale;
    let by = overlay.bounds.y * scale;
    let bw_px = overlay.bounds.width * scale;
    let bh_px = overlay.bounds.height * scale;

    let (border_col, fill_col) = if overlay.parent_bounds.is_some() {
        (rgb(0x38bdf8), rgba(0x38bdf828))
    } else {
        (rgb(0xf59e0b), rgba(0xf59e0b22))
    };

    let mut content_box = div()
        .absolute()
        .left(px(bx))
        .top(px(by))
        .w(px(bw_px.max(2.0)))
        .h(px(bh_px.max(2.0)))
        .border_2()
        .border_color(border_col)
        .bg(fill_col);

    if let Some(lbl) = overlay.label.as_deref()
        && !lbl.is_empty()
    {
        let pill_top = if by > 22.0 { px(-20.0) } else { px(2.0) };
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

    let Some(parent) = overlay.parent_bounds else {
        return content_box.into_any_element();
    };

    let px0 = parent.x * scale;
    let py0 = parent.y * scale;
    let pw = parent.width * scale;
    let ph = parent.height * scale;
    let p_right = px0 + pw;
    let p_bottom = py0 + ph;
    let b_right = bx + bw_px;
    let b_bottom = by + bh_px;

    let mut wrapper = div().absolute().inset_0();
    for band in [
        render_margin_band(px0, py0, pw, by - py0),
        render_margin_band(px0, b_bottom, pw, p_bottom - b_bottom),
        render_margin_band(px0, by, bx - px0, bh_px),
        render_margin_band(b_right, by, p_right - b_right, bh_px),
    ]
    .into_iter()
    .flatten()
    {
        wrapper = wrapper.child(band);
    }
    wrapper = wrapper.child(content_box);
    wrapper.into_any_element()
}
