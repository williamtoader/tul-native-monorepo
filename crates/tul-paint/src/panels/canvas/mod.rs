pub mod options_bar;
pub mod render;
pub mod status_bar;

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::slider::{SliderEvent, SliderState};
use gpui_kit::{
    canvas, div, fill, px, rgb, App, AppContext, Bounds, ContentMask, Context, CursorStyle,
    Entity, FocusHandle, Focusable, InteractiveElement, IntoElement, KeyDownEvent, KeyUpEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Point,
    Render, ScrollDelta, ScrollEvent, SharedString, StatefulInteractiveElement, Styled,
    TestSupportExt as _, Window,
};
use tul_gpui::{ComponentContext, ThemeId, WorkspaceModel};

use crate::model::{DrawCommand, PaintAppState, PaintDocument, ToolKind, MIN_ZOOM};
use crate::panels::canvas::options_bar::{render_options_bar, OptionsBarProps};
use crate::panels::canvas::render::{paint_brush_ring, paint_grid};
use crate::panels::canvas::status_bar::{render_status_bar, StatusBarProps};

pub use render::paint_layer_commands;

pub struct CanvasPanelView {
    ctx: ComponentContext,
    app_state: Entity<PaintAppState>,
    #[allow(dead_code)]
    workspace: Entity<WorkspaceModel>,
    doc: Entity<PaintDocument>,
    viewport_bounds: Rc<Cell<Bounds<Pixels>>>,
    artboard_bounds: Rc<Cell<Bounds<Pixels>>>,
    focus_handle: FocusHandle,
    initial_focus_done: bool,
    space_held: bool,
    alt_held: bool,
    pan_drag_start: Option<(Point<Pixels>, (f32, f32))>,
    hover_canvas_pos: Option<(f32, f32)>,
    size_slider: Entity<SliderState>,
    opacity_slider: Entity<SliderState>,
}

impl CanvasPanelView {
    pub fn new(
        ctx: ComponentContext,
        app_state: Entity<PaintAppState>,
        workspace: Entity<WorkspaceModel>,
        doc: Entity<PaintDocument>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&doc, |_, _, cx| cx.notify()).detach();
        cx.observe(&app_state, |_, _, cx| cx.notify()).detach();

        let (initial_size, initial_opacity) = {
            let tools = app_state.read(cx).tools;
            (tools.brush_size, (tools.opacity * 100.0).round())
        };

        let size_slider = cx.new(|_| {
            SliderState::new()
                .min(1.0)
                .max(64.0)
                .step(1.0)
                .default_value(initial_size)
        });
        let opacity_slider = cx.new(|_| {
            SliderState::new()
                .min(10.0)
                .max(100.0)
                .step(5.0)
                .default_value(initial_opacity)
        });

        cx.subscribe(&size_slider, |this, _, event: &SliderEvent, cx| {
            if let SliderEvent::Change(val) = event {
                let sz = val.start();
                this.app_state.update(cx, |s, cx| {
                    s.tools.brush_size = sz;
                    cx.notify();
                });
            }
        })
        .detach();

        cx.subscribe(&opacity_slider, |this, _, event: &SliderEvent, cx| {
            if let SliderEvent::Change(val) = event {
                let pct = val.start();
                this.app_state.update(cx, |s, cx| {
                    s.tools.opacity = (pct / 100.0).clamp(0.1, 1.0);
                    cx.notify();
                });
            }
        })
        .detach();

        Self {
            ctx,
            app_state,
            workspace,
            doc,
            viewport_bounds: Rc::new(Cell::new(Bounds::default())),
            artboard_bounds: Rc::new(Cell::new(Bounds::default())),
            focus_handle: cx.focus_handle(),
            initial_focus_done: false,
            space_held: false,
            alt_held: false,
            pan_drag_start: None,
            hover_canvas_pos: None,
            size_slider,
            opacity_slider,
        }
    }

    fn window_to_canvas(&self, pos: Point<Pixels>, zoom: f32) -> (f32, f32) {
        let bounds = self.artboard_bounds.get();
        let zoom = zoom.max(MIN_ZOOM);
        let x: f32 = (pos.x - bounds.origin.x).into();
        let y: f32 = (pos.y - bounds.origin.y).into();
        (x / zoom, y / zoom)
    }

    fn viewport_size(&self) -> (f32, f32) {
        let vp = self.viewport_bounds.get();
        (vp.size.width.into(), vp.size.height.into())
    }

    fn activate_this_doc(&self, cx: &mut Context<Self>) {
        let cid = self.ctx.component_id.clone();
        self.app_state.update(cx, |s, cx| s.set_active_doc(&cid, cx));
    }

    fn handle_key_down(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let mods = &ev.keystroke.modifiers;
        if mods.platform || mods.control || mods.alt {
            return;
        }
        if ev.keystroke.key.as_str() == "space" {
            if !self.space_held {
                self.space_held = true;
                cx.notify();
            }
            cx.stop_propagation();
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

impl Focusable for CanvasPanelView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for CanvasPanelView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.initial_focus_done {
            self.initial_focus_done = true;
            window.focus(&self.focus_handle, cx);
        }

        let theme = self.ctx.theme(cx);
        let tools = self.app_state.read(cx).tools;

        let doc_opacity_pct = (tools.opacity * 100.0).round();
        if (self.size_slider.read(cx).value().start() - tools.brush_size).abs() > 0.5 {
            self.size_slider
                .update(cx, |s, cx| s.set_value(tools.brush_size, window, cx));
        }
        if (self.opacity_slider.read(cx).value().start() - doc_opacity_pct).abs() > 0.5 {
            self.opacity_slider
                .update(cx, |s, cx| s.set_value(doc_opacity_pct, window, cx));
        }

        let snap_read = self.doc.read(cx);
        let can_undo = snap_read.can_undo();
        let can_redo = snap_read.can_redo();
        let is_dirty = snap_read.is_dirty();
        let zoom = snap_read.zoom.max(MIN_ZOOM);
        let pan = snap_read.pan;
        let needs_auto_fit = snap_read.needs_auto_fit;
        let show_grid = snap_read.show_grid;
        let active_tool = tools.tool;
        let effective_width = tools.effective_width();
        let (active_layer_name, active_layer_visible) = snap_read
            .active_layer()
            .map(|l| (l.name.clone(), l.visible))
            .unwrap_or_else(|| ("None".into(), true));

        let canvas_w = snap_read.canvas_width;
        let canvas_h = snap_read.canvas_height;
        let bg_hsla = snap_read.background.to_hsla();
        let layer_render_list: Vec<(Arc<Vec<DrawCommand>>, f32, bool)> = snap_read
            .layers
            .iter()
            .map(|l| (Arc::clone(&l.commands), l.opacity, l.visible))
            .collect();
        let active_layer_idx = snap_read.active_layer_idx;
        let draft = snap_read.draft.clone();

        let comp_id = self.ctx.component_id.clone();

        let options_bar = render_options_bar(OptionsBarProps {
            comp_id: &comp_id,
            theme: &theme,
            tools,
            show_grid,
            can_undo,
            can_redo,
            size_slider: &self.size_slider,
            opacity_slider: &self.opacity_slider,
            app_state: &self.app_state,
            doc: &self.doc,
        });

        let status_bar = render_status_bar(StatusBarProps {
            comp_id: &comp_id,
            theme: &theme,
            hover_pos: self.hover_canvas_pos,
            canvas_width: canvas_w,
            canvas_height: canvas_h,
            draft: draft.as_ref(),
            active_layer_name: &active_layer_name,
            active_layer_visible,
            alt_held: self.alt_held,
            is_dirty,
            zoom,
            doc: &self.doc,
            viewport_bounds: &self.viewport_bounds,
        });

        let artboard_w = canvas_w * zoom;
        let artboard_h = canvas_h * zoom;
        let (vp_w, vp_h) = self.viewport_size();
        let (artboard_left, artboard_top) = if vp_w > 1.0 && vp_h > 1.0 {
            (
                (vp_w - artboard_w) * 0.5 + pan.0,
                (vp_h - artboard_h) * 0.5 + pan.1,
            )
        } else {
            (24.0 + pan.0, 24.0 + pan.1)
        };

        let show_brush_ring = !self.space_held
            && !self.alt_held
            && self.pan_drag_start.is_none()
            && matches!(
                active_tool,
                ToolKind::Brush | ToolKind::Pencil | ToolKind::Eraser
            );
        let ring_cursor = self.hover_canvas_pos.filter(|_| show_brush_ring);
        let bounds_prepaint = self.artboard_bounds.clone();

        let paint_surface = canvas(
            move |bounds, _window, _cx| {
                bounds_prepaint.set(bounds);
            },
            move |bounds, _, window, _cx| {
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    window.paint_quad(fill(bounds, bg_hsla));

                    for (idx, (cmds, opacity, visible)) in layer_render_list.iter().enumerate() {
                        if !visible {
                            continue;
                        }
                        let layer_draft = if idx == active_layer_idx {
                            draft.as_ref()
                        } else {
                            None
                        };
                        paint_layer_commands(
                            cmds,
                            *opacity,
                            layer_draft,
                            bounds,
                            zoom,
                            bg_hsla,
                            window,
                        );
                    }

                    if show_grid {
                        paint_grid(bounds, canvas_w, canvas_h, zoom, window);
                    }

                    if let Some(pt) = ring_cursor {
                        paint_brush_ring(pt, effective_width, zoom, bounds, window);
                    }
                });
            },
        )
        .size_full();

        let artboard_cursor = if self.pan_drag_start.is_some() {
            CursorStyle::ClosedHand
        } else if self.space_held {
            CursorStyle::OpenHand
        } else if self.alt_held || active_tool == ToolKind::Eyedropper {
            CursorStyle::PointingHand
        } else {
            CursorStyle::Crosshair
        };

        let artboard = div()
            .id("paint-artboard")
            .test_support()
            .absolute()
            .left(px(artboard_left))
            .top(px(artboard_top))
            .w(px(artboard_w))
            .h(px(artboard_h))
            .border_1()
            .border_color(theme.border)
            .shadow_xl()
            .cursor(artboard_cursor)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                    window.focus(&this.focus_handle, cx);
                    this.activate_this_doc(cx);
                    cx.stop_propagation();
                    if this.space_held {
                        let current_pan = this.doc.read(cx).pan;
                        this.pan_drag_start = Some((ev.position, current_pan));
                        cx.notify();
                        return;
                    }
                    let zoom = this.doc.read(cx).zoom;
                    let pt = this.window_to_canvas(ev.position, zoom);
                    this.hover_canvas_pos = Some(pt);
                    if ev.modifiers.alt {
                        let sampled = this.doc.read(cx).sample_color_at(pt);
                        this.app_state.update(cx, |s, cx| {
                            s.tools.primary_color = sampled;
                            cx.notify();
                        });
                        return;
                    }
                    let tools = this.app_state.read(cx).tools;
                    let sampled = this.doc.update(cx, |d, cx| {
                        let res = d.begin_stroke(pt, &tools);
                        cx.notify();
                        res
                    });
                    if let Some(color) = sampled {
                        this.app_state.update(cx, |s, cx| {
                            s.tools.primary_color = color;
                            s.return_from_eyedropper(cx);
                            cx.notify();
                        });
                    } else if tools.tool == ToolKind::FillBucket {
                        this.app_state.update(cx, |s, cx| {
                            s.push_recent_color(tools.primary_color);
                            cx.notify();
                        });
                    }
                }),
            )
            .child(paint_surface);

        let vp_bg = if theme.id == ThemeId::Light {
            rgb(0xdbe0e8).into()
        } else {
            theme.bg_base
        };

        let vp_prepaint = self.viewport_bounds.clone();
        let doc_auto_fit = self.doc.clone();

        let viewport_measure = canvas(
            move |bounds, _window, cx| {
                vp_prepaint.set(bounds);
                let w: f32 = bounds.size.width.into();
                let h: f32 = bounds.size.height.into();
                if needs_auto_fit && w > 40.0 && h > 40.0 {
                    let doc_defer = doc_auto_fit.clone();
                    cx.defer(move |cx| {
                        doc_defer.update(cx, |d, cx| {
                            if d.needs_auto_fit {
                                d.fit_to_viewport(w, h);
                                cx.notify();
                            }
                        });
                    });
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

        div()
            .id(SharedString::from(format!("tul-paint-canvas-root-{}", comp_id)))
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.bg_panel)
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_key_up(cx.listener(Self::handle_key_up))
            .child(options_bar)
            .child(
                div()
                    .id("paint-canvas-viewport")
                    .test_support()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .size_full()
                    .overflow_hidden()
                    .bg(vp_bg)
                    .cursor(vp_cursor)
                    .on_hover(cx.listener(|this, hovered: &bool, _window, cx| {
                        if !*hovered && !this.doc.read(cx).has_draft() {
                            this.hover_canvas_pos = None;
                            this.alt_held = false;
                            cx.notify();
                        }
                    }))
                    .on_mouse_down(
                        MouseButton::Middle,
                        cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                            window.focus(&this.focus_handle, cx);
                            this.activate_this_doc(cx);
                            cx.stop_propagation();
                            let current_pan = this.doc.read(cx).pan;
                            this.pan_drag_start = Some((ev.position, current_pan));
                            cx.notify();
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                            window.focus(&this.focus_handle, cx);
                            this.activate_this_doc(cx);
                            if this.space_held {
                                cx.stop_propagation();
                                let current_pan = this.doc.read(cx).pan;
                                this.pan_drag_start = Some((ev.position, current_pan));
                                cx.notify();
                            }
                        }),
                    )
                    .on_mouse_move(
                        cx.listener(move |this, ev: &MouseMoveEvent, _window, cx| {
                            let next_alt = ev.modifiers.alt;
                            if this.alt_held != next_alt {
                                this.alt_held = next_alt;
                            }
                            if let Some((start_pos, start_pan)) = this.pan_drag_start {
                                let dx: f32 = (ev.position.x - start_pos.x).into();
                                let dy: f32 = (ev.position.y - start_pos.y).into();
                                let vp_size = this.viewport_size();
                                this.doc.update(cx, |d, cx| {
                                    d.pan = (start_pan.0 + dx, start_pan.1 + dy);
                                    d.clamp_pan(vp_size);
                                    cx.notify();
                                });
                                return;
                            }
                            let zoom = this.doc.read(cx).zoom;
                            let pt = this.window_to_canvas(ev.position, zoom);
                            let constrain = ev.modifiers.shift;
                            this.hover_canvas_pos = Some(pt);
                            if this.doc.read(cx).has_draft() {
                                this.doc.update(cx, |d, cx| {
                                    d.update_stroke(pt, constrain);
                                    cx.notify();
                                });
                            } else {
                                cx.notify();
                            }
                        }),
                    )
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(move |this, _ev: &MouseUpEvent, _window, cx| {
                            if this.pan_drag_start.take().is_some() {
                                cx.notify();
                                return;
                            }
                            let tools = this.app_state.read(cx).tools;
                            let committed = this.doc.update(cx, |d, cx| {
                                if d.has_draft() {
                                    d.finish_stroke();
                                    cx.notify();
                                    true
                                } else {
                                    false
                                }
                            });
                            if committed && tools.tool != ToolKind::Eraser {
                                this.app_state.update(cx, |s, cx| {
                                    s.push_recent_color(tools.primary_color);
                                    cx.notify();
                                });
                            }
                        }),
                    )
                    .on_mouse_up_out(
                        MouseButton::Left,
                        cx.listener(move |this, _ev: &MouseUpEvent, _window, cx| {
                            if this.pan_drag_start.take().is_some() {
                                cx.notify();
                                return;
                            }
                            let tools = this.app_state.read(cx).tools;
                            let committed = this.doc.update(cx, |d, cx| {
                                if d.has_draft() {
                                    d.finish_stroke();
                                    cx.notify();
                                    true
                                } else {
                                    false
                                }
                            });
                            if committed && tools.tool != ToolKind::Eraser {
                                this.app_state.update(cx, |s, cx| {
                                    s.push_recent_color(tools.primary_color);
                                    cx.notify();
                                });
                            }
                        }),
                    )
                    .on_mouse_up(
                        MouseButton::Middle,
                        cx.listener(move |this, _ev: &MouseUpEvent, _window, cx| {
                            if this.pan_drag_start.take().is_some() {
                                cx.notify();
                            }
                        }),
                    )
                    .on_mouse_up_out(
                        MouseButton::Middle,
                        cx.listener(move |this, _ev: &MouseUpEvent, _window, cx| {
                            if this.pan_drag_start.take().is_some() {
                                cx.notify();
                            }
                        }),
                    )
                    .on_scroll(cx.listener(move |this, ev: &ScrollEvent, _window, cx| {
                        let (dx, dy) = match ev.delta {
                            ScrollDelta::Pixels(p) => (f32::from(p.x), f32::from(p.y)),
                            ScrollDelta::Lines(l) => (l.x * 24.0, l.y * 24.0),
                        };
                        let vp = this.viewport_bounds.get();
                        let vp_size: (f32, f32) = (vp.size.width.into(), vp.size.height.into());
                        let anchor: (f32, f32) = (
                            f32::from(ev.position.x - vp.origin.x),
                            f32::from(ev.position.y - vp.origin.y),
                        );
                        this.doc.update(cx, |d, cx| {
                            if ev.modifiers.platform || ev.modifiers.control {
                                let factor = (1.0 + dy * 0.0025).clamp(0.8, 1.25);
                                d.zoom_at(d.zoom * factor, anchor, vp_size);
                            } else {
                                d.pan = (d.pan.0 + dx, d.pan.1 + dy);
                                d.clamp_pan(vp_size);
                            }
                            cx.notify();
                        });
                        cx.stop_propagation();
                    }))
                    .child(viewport_measure)
                    .child(artboard),
            )
            .child(status_bar)
    }
}
