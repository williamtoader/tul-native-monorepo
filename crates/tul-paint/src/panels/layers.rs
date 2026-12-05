use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::base::TestTextExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenuItem};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::tag::Tag;
use gpui_kit::component::{Disableable as _, Icon, Sizable as _};
use gpui_kit::{
    canvas, div, fill, px, AppContext, ContentMask, Context, CursorStyle, Entity, Focusable,
    InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, ParentElement,
    Render, SharedString, StatefulInteractiveElement, Styled, TestSupportExt as _, Window,
};
use tul_core::NodeId;
use tul_gpui::{ComponentContext, WorkspaceModel};

use crate::dialogs::open_new_canvas_dialog;
use crate::model::{DrawCommand, PaintAppState};
use crate::panels::canvas::paint_layer_commands;
use crate::ui::{empty_state, icon_button, GAP_S, PAD};

const THUMB_W: f32 = 40.0;
const THUMB_H: f32 = 28.0;

struct LayerRowItem {
    idx: usize,
    id: usize,
    name: String,
    visible: bool,
    opacity: f32,
    commands: Arc<Vec<DrawCommand>>,
}

pub struct LayersPanelView {
    ctx: ComponentContext,
    app_state: Entity<PaintAppState>,
    workspace: Entity<WorkspaceModel>,
    renaming_layer_idx: Option<usize>,
    rename_input: Entity<InputState>,
    opacity_slider: Entity<SliderState>,
    observed_doc_key: Option<(NodeId, usize)>,
}

impl LayersPanelView {
    pub fn new(
        ctx: ComponentContext,
        app_state: Entity<PaintAppState>,
        workspace: Entity<WorkspaceModel>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let initial_key = app_state
            .read(cx)
            .active_doc()
            .map(|(id, doc)| (id, doc.read(cx).layers.len()));

        cx.observe(&app_state, |this, state, cx| {
            let next_key = state
                .read(cx)
                .active_doc()
                .map(|(id, doc)| (id, doc.read(cx).layers.len()));
            if next_key != this.observed_doc_key {
                this.observed_doc_key = next_key;
                this.renaming_layer_idx = None;
            }
            cx.notify();
        })
        .detach();

        let rename_input = cx.new(|cx| InputState::new(window, cx));
        cx.subscribe(&rename_input, |this, state, event: &InputEvent, cx| {
            if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                this.commit_rename(state, cx);
            }
        })
        .detach();

        let initial_opacity_pct = app_state
            .read(cx)
            .active_doc()
            .and_then(|(_, d)| d.read(cx).active_layer().map(|l| (l.opacity * 100.0).round()))
            .unwrap_or(100.0);

        let opacity_slider = cx.new(|_| {
            SliderState::new()
                .min(10.0)
                .max(100.0)
                .step(1.0)
                .default_value(initial_opacity_pct)
        });

        cx.subscribe(&opacity_slider, |this, _, event: &SliderEvent, cx| {
            if let SliderEvent::Change(val) = event {
                let pct = val.start();
                if let Some((_, doc)) = this.app_state.read(cx).active_doc() {
                    doc.update(cx, |d, cx| {
                        let idx = d.active_layer_idx;
                        d.set_layer_opacity(idx, pct / 100.0);
                        cx.notify();
                    });
                }
            }
        })
        .detach();

        Self {
            ctx,
            app_state,
            workspace,
            renaming_layer_idx: None,
            rename_input,
            opacity_slider,
            observed_doc_key: initial_key,
        }
    }

    fn start_rename(
        &mut self,
        idx: usize,
        current_name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.renaming_layer_idx = Some(idx);
        let focus = self.rename_input.update(cx, |s, cx| {
            s.set_value(current_name, window, cx);
            s.focus_handle(cx)
        });
        window.focus(&focus, cx);
        cx.notify();
    }

    fn commit_rename(&mut self, state: Entity<InputState>, cx: &mut Context<Self>) {
        let Some(idx) = self.renaming_layer_idx.take() else {
            return;
        };
        let new_name = state.read(cx).value().to_string();
        if let Some((_, doc)) = self.app_state.read(cx).active_doc() {
            doc.update(cx, |d, cx| {
                if d.rename_layer(idx, new_name) {
                    cx.notify();
                }
            });
        }
        cx.notify();
    }
}

impl Render for LayersPanelView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.ctx.theme(cx);
        let Some((_, doc)) = self.app_state.read(cx).active_doc() else {
            let as_new = self.app_state.clone();
            let ws_new = self.workspace.clone();
            return empty_state(
                IconName::Layers,
                "No canvas open",
                "Create or open a document to manage layers.",
                Some(
                    Button::new("layers-empty-new")
                        .primary()
                        .xsmall()
                        .icon(IconName::Plus)
                        .label("New Canvas…")
                        .on_click(move |_, window, cx| {
                            open_new_canvas_dialog(as_new.clone(), ws_new.clone(), window, cx);
                        }),
                ),
                &theme,
            )
            .into_any_element();
        };

        let doc_read = doc.read(cx);
        let layer_count = doc_read.layers.len();
        let active_idx = doc_read.active_layer_idx;
        let active_opacity_pct = doc_read
            .active_layer()
            .map(|l| (l.opacity * 100.0).round())
            .unwrap_or(100.0);
        let active_empty = doc_read
            .active_layer()
            .is_none_or(|l| l.commands.is_empty());
        let canvas_w = doc_read.canvas_width.max(1.0);
        let canvas_h = doc_read.canvas_height.max(1.0);
        let bg_hsla = doc_read.background.to_hsla();
        let layers: Vec<LayerRowItem> = doc_read
            .layers
            .iter()
            .enumerate()
            .rev()
            .map(|(idx, l)| LayerRowItem {
                idx,
                id: l.id,
                name: l.name.clone(),
                visible: l.visible,
                opacity: l.opacity,
                commands: Arc::clone(&l.commands),
            })
            .collect();

        if (self.opacity_slider.read(cx).value().start() - active_opacity_pct).abs() > 0.5 {
            self.opacity_slider
                .update(cx, |s, cx| s.set_value(active_opacity_pct, window, cx));
        }

        let header = div()
            .flex_none()
            .px(px(PAD))
            .py(px(6.0))
            .border_b_1()
            .border_color(theme.border)
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(GAP_S))
                    .child(Label::new("Layers").text_xs())
                    .child(
                        div()
                            .id("layers-count")
                            .test_support()
                            .child(
                                Tag::secondary()
                                    .outline()
                                    .child(
                                        div()
                                            .test_text(format!("{}", layer_count))
                                            .child(format!("{}", layer_count)),
                                    ),
                            ),
                    ),
            );

        let mut list = div()
            .id("tul-paint-layers-scroll")
            .test_support()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(8.0))
            .flex()
            .flex_col()
            .gap(px(4.0));

        let view_entity = cx.entity();
        let hover_bg = theme.bg_tab_active;

        for item in layers {
            let LayerRowItem {
                idx,
                id,
                name,
                visible,
                opacity,
                commands: thumb_commands,
            } = item;
            let opacity_pct = (opacity * 100.0).round() as i32;
            let is_active = idx == active_idx;
            let is_renaming = self.renaming_layer_idx == Some(idx);
            let is_empty = thumb_commands.is_empty();
            let thumb_scale = (THUMB_W / canvas_w).min(THUMB_H / canvas_h);

            let thumb_cmds_draw = Arc::clone(&thumb_commands);
            let thumbnail = div()
                .flex_none()
                .w(px(THUMB_W))
                .h(px(THUMB_H))
                .rounded(px(4.0))
                .border_1()
                .border_color(theme.border)
                .overflow_hidden()
                .child(
                    canvas(
                        |_, _, _| {},
                        move |bounds, _, window, _cx| {
                            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                                window.paint_quad(fill(bounds, bg_hsla));
                                paint_layer_commands(
                                    &thumb_cmds_draw,
                                    opacity,
                                    None,
                                    bounds,
                                    thumb_scale,
                                    bg_hsla,
                                    window,
                                );
                            });
                        },
                    )
                    .size_full(),
                );

            let doc_row = doc.clone();
            let doc_vis = doc.clone();
            let name_for_dbl = name.clone();
            let name_for_ctx = name.clone();
            let doc_ctx_dup = doc.clone();
            let doc_ctx_up = doc.clone();
            let doc_ctx_down = doc.clone();
            let doc_ctx_clear = doc.clone();
            let doc_ctx_del = doc.clone();
            let view_ctx_rename = view_entity.clone();

            let title_slot = if is_renaming {
                div()
                    .id("layer-rename-input")
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _w, cx| {
                        if ev.keystroke.key.as_str() == "escape" {
                            this.renaming_layer_idx = None;
                            cx.notify();
                            cx.stop_propagation();
                        }
                    }))
                    .child(Input::new(&self.rename_input).xsmall().w_full())
                    .into_any_element()
            } else {
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(6.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.0))
                            .text_color(if visible {
                                theme.text_primary
                            } else {
                                theme.text_secondary
                            })
                            .test_text(name.clone())
                            .child(name),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(10.5))
                            .font_family(theme.mono_font_family.clone())
                            .text_color(if opacity_pct < 100 {
                                theme.text_primary
                            } else {
                                theme.text_secondary
                            })
                            .child(format!("{}%", opacity_pct)),
                    )
                    .into_any_element()
            };

            let row = div()
                .id(SharedString::from(format!("paint-layer-row-{}", id)))
                .test_support()
                .px(px(6.0))
                .py(px(5.0))
                .rounded(px(theme.radius_inner))
                .bg(if is_active {
                    theme.bg_tab_active
                } else {
                    theme.bg_tab
                })
                .border_1()
                .border_color(if is_active { theme.accent } else { theme.border })
                .hover(move |s| s.bg(hover_bg))
                .cursor(CursorStyle::PointingHand)
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                        doc_row.update(cx, |d, cx| {
                            d.select_layer(idx);
                            cx.notify();
                        });
                        if ev.click_count >= 2 {
                            this.start_rename(idx, name_for_dbl.clone(), window, cx);
                        }
                    }),
                )
                .context_menu(move |menu, _, _| {
                    let v_ren = view_ctx_rename.clone();
                    let n_ren = name_for_ctx.clone();
                    let d_dup = doc_ctx_dup.clone();
                    let d_up = doc_ctx_up.clone();
                    let d_down = doc_ctx_down.clone();
                    let d_clear = doc_ctx_clear.clone();
                    let d_del = doc_ctx_del.clone();

                    menu.item(
                        PopupMenuItem::new("Rename")
                            .icon(Icon::new(IconName::SquarePen))
                            .on_click(move |_, window, cx| {
                                let name_cloned = n_ren.clone();
                                v_ren.update(cx, |this, cx| {
                                    this.start_rename(idx, name_cloned, window, cx);
                                });
                            }),
                    )
                    .item(
                        PopupMenuItem::new("Duplicate")
                            .icon(Icon::new(IconName::Copy))
                            .on_click(move |_, _, cx| {
                                d_dup.update(cx, |d, cx| {
                                    d.duplicate_layer(idx);
                                    cx.notify();
                                });
                            }),
                    )
                    .separator()
                    .item(
                        PopupMenuItem::new("Move Up")
                            .icon(Icon::new(IconName::ChevronUp))
                            .disabled(idx + 1 >= layer_count)
                            .on_click(move |_, _, cx| {
                                d_up.update(cx, |d, cx| {
                                    if d.move_layer_up(idx) {
                                        cx.notify();
                                    }
                                });
                            }),
                    )
                    .item(
                        PopupMenuItem::new("Move Down")
                            .icon(Icon::new(IconName::ChevronDown))
                            .disabled(idx == 0)
                            .on_click(move |_, _, cx| {
                                d_down.update(cx, |d, cx| {
                                    if d.move_layer_down(idx) {
                                        cx.notify();
                                    }
                                });
                            }),
                    )
                    .separator()
                    .item(
                        PopupMenuItem::new("Clear Layer")
                            .icon(Icon::new(IconName::Eraser))
                            .disabled(is_empty)
                            .on_click(move |_, _, cx| {
                                d_clear.update(cx, |d, cx| {
                                    d.select_layer(idx);
                                    d.clear_active_layer();
                                    cx.notify();
                                });
                            }),
                    )
                    .item(
                        PopupMenuItem::new("Delete Layer")
                            .icon(Icon::new(IconName::Trash))
                            .disabled(layer_count <= 1)
                            .on_click(move |_, _, cx| {
                                d_del.update(cx, |d, cx| {
                                    if d.delete_layer(idx) {
                                        cx.notify();
                                    }
                                });
                            }),
                    )
                })
                .child(
                    div()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                            cx.stop_propagation();
                        })
                        .child(
                            icon_button(
                                SharedString::from(format!("layer-vis-{}", id)),
                                if visible {
                                    IconName::Eye
                                } else {
                                    IconName::EyeOff
                                },
                                if visible {
                                    "Hide Layer"
                                } else {
                                    "Show Layer"
                                },
                                false,
                            )
                            .on_click(move |_, _, cx| {
                                doc_vis.update(cx, |d, cx| {
                                    d.toggle_layer_visibility(idx);
                                    cx.notify();
                                });
                            }),
                        ),
                )
                .child(thumbnail)
                .child(title_slot);

            list = list.child(row);
        }

        let opacity_strip = div()
            .flex_none()
            .px(px(PAD))
            .py(px(6.0))
            .border_t_1()
            .border_color(theme.border)
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .child(Label::new("Opacity").text_xs())
            .child(
                div()
                    .id("layer-opacity-slider-wrap")
                    .test_support()
                    .flex_1()
                    .px(px(8.0))
                    .child(Slider::new(&self.opacity_slider).horizontal()),
            )
            .child(
                div()
                    .id("layer-opacity-value")
                    .test_support()
                    .flex_none()
                    .w(px(36.0))
                    .text_right()
                    .text_size(px(11.0))
                    .font_family(theme.mono_font_family.clone())
                    .text_color(theme.text_secondary)
                    .child(format!("{:.0}%", active_opacity_pct)),
            );

        let doc_add = doc.clone();
        let doc_dup = doc.clone();
        let doc_up = doc.clone();
        let doc_down = doc.clone();
        let doc_clear = doc.clone();
        let doc_del = doc.clone();

        let footer = div()
            .flex_none()
            .px(px(8.0))
            .py(px(5.0))
            .border_t_1()
            .border_color(theme.border)
            .flex()
            .flex_row()
            .items_center()
            .gap(px(2.0))
            .child(
                icon_button("layer-add", IconName::Plus, "Add Layer (⇧⌘N)", false).on_click(
                    move |_, _, cx| {
                        doc_add.update(cx, |d, cx| {
                            d.add_layer();
                            cx.notify();
                        });
                    },
                ),
            )
            .child(
                icon_button("layer-dup", IconName::Copy, "Duplicate Layer (⌘J)", false).on_click(
                    move |_, _, cx| {
                        doc_dup.update(cx, |d, cx| {
                            let idx = d.active_layer_idx;
                            d.duplicate_layer(idx);
                            cx.notify();
                        });
                    },
                ),
            )
            .child(
                icon_button("layer-up", IconName::ChevronUp, "Move Layer Up", false)
                    .disabled(active_idx + 1 >= layer_count)
                    .on_click(move |_, _, cx| {
                        doc_up.update(cx, |d, cx| {
                            let idx = d.active_layer_idx;
                            if d.move_layer_up(idx) {
                                cx.notify();
                            }
                        });
                    }),
            )
            .child(
                icon_button("layer-down", IconName::ChevronDown, "Move Layer Down", false)
                    .disabled(active_idx == 0)
                    .on_click(move |_, _, cx| {
                        doc_down.update(cx, |d, cx| {
                            let idx = d.active_layer_idx;
                            if d.move_layer_down(idx) {
                                cx.notify();
                            }
                        });
                    }),
            )
            .child(div().flex_1())
            .child(
                icon_button("layer-clear", IconName::Eraser, "Clear Active Layer", false)
                    .disabled(active_empty)
                    .on_click(move |_, _, cx| {
                        doc_clear.update(cx, |d, cx| {
                            d.clear_active_layer();
                            cx.notify();
                        });
                    }),
            )
            .child(
                icon_button(
                    "layer-delete",
                    IconName::Trash,
                    "Delete Layer (⇧⌘⌫)",
                    false,
                )
                .disabled(layer_count <= 1)
                .on_click(move |_, _, cx| {
                    doc_del.update(cx, |d, cx| {
                        let idx = d.active_layer_idx;
                        if d.delete_layer(idx) {
                            cx.notify();
                        }
                    });
                }),
            );

        div()
            .size_full()
            .bg(theme.bg_panel)
            .flex()
            .flex_col()
            .child(header)
            .child(list)
            .child(opacity_strip)
            .child(footer)
            .into_any_element()
    }
}
