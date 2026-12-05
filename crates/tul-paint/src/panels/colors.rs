use gpui_kit::assets::IconName;
use gpui_kit::base::TestTextExt as _;
use gpui_kit::component::color_picker::{ColorPicker, ColorPickerEvent, ColorPickerState};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::Sizable as _;
use gpui_kit::{
    div, px, rgb, Anchor, AppContext, Context, CursorStyle, Entity, Focusable, Hsla,
    InteractiveElement, IntoElement, MouseButton, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, TestSupportExt as _, Window,
};
use tul_gpui::ComponentContext;

use crate::dialogs::PAPER_OPTIONS;
use crate::model::{PaintAppState, RgbaColor};
use crate::ui::{h_divider, icon_button, section, swatch_tile, GAP_M, PAD};

const QUICK_PALETTE: [u32; 16] = [
    0x111827, 0x374151, 0x9ca3af, 0xffffff, // neutrals
    0xef4444, 0xf97316, 0xf59e0b, 0x84cc16, // warm + lime
    0x22c55e, 0x10b981, 0x06b6d4, 0x3b82f6, // green + cyan + blue
    0x6366f1, 0x8b5cf6, 0xd946ef, 0xec4899, // indigo + violet + pink
];

pub struct ColorsPanelView {
    ctx: ComponentContext,
    app_state: Entity<PaintAppState>,
    picker_state: Entity<ColorPickerState>,
    hex_input: Entity<InputState>,
    hex_invalid: bool,
    last_synced_hex: String,
}

impl ColorsPanelView {
    pub fn new(
        ctx: ComponentContext,
        app_state: Entity<PaintAppState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&app_state, |_, _, cx| cx.notify()).detach();
        let initial_color = app_state.read(cx).tools.primary_color;
        let initial_hex = RgbaColor::from(initial_color).to_hex();

        let picker_state =
            cx.new(|cx| ColorPickerState::new(window, cx).default_value(initial_color));
        let hex_input = cx.new(|cx| InputState::new(window, cx).default_value(initial_hex.clone()));

        cx.subscribe(&picker_state, |this, _, event: &ColorPickerEvent, cx| {
            if let ColorPickerEvent::Change(Some(color)) = event {
                let c = *color;
                this.app_state.update(cx, |s, cx| {
                    s.tools.primary_color = c;
                    cx.notify();
                });
            }
        })
        .detach();

        cx.subscribe_in(&hex_input, window, |this, state, event: &InputEvent, window, cx| {
            match event {
                InputEvent::Change => {
                    let raw = state.read(cx).value().to_string();
                    this.hex_invalid = RgbaColor::from_hex(&raw).is_none();
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => {
                    let raw = state.read(cx).value().to_string();
                    if let Some(rgba) = RgbaColor::from_hex(&raw) {
                        let hs = rgba.to_hsla();
                        let normalized = rgba.to_hex();
                        this.hex_invalid = false;
                        this.last_synced_hex = normalized.clone();
                        state.update(cx, |s, cx| s.set_value(normalized, window, cx));
                        this.picker_state.update(cx, |s, cx| s.set_value(hs, window, cx));
                        this.app_state.update(cx, |s, cx| {
                            s.tools.primary_color = hs;
                            cx.notify();
                        });
                    } else {
                        this.hex_invalid = true;
                        cx.notify();
                    }
                }
                InputEvent::Blur => {
                    if this.hex_invalid {
                        let fallback = this.last_synced_hex.clone();
                        this.hex_invalid = false;
                        state.update(cx, |s, cx| s.set_value(fallback, window, cx));
                        cx.notify();
                    }
                }
                InputEvent::Focus => {}
            }
        })
        .detach();

        Self {
            ctx,
            app_state,
            picker_state,
            hex_input,
            hex_invalid: false,
            last_synced_hex: initial_hex,
        }
    }
}

impl Render for ColorsPanelView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.ctx.theme(cx);
        let (active_color, secondary_color, recent_colors, active_doc_pair) = {
            let s = self.app_state.read(cx);
            (
                s.tools.primary_color,
                s.tools.secondary_color,
                s.recent_colors.iter().copied().collect::<Vec<Hsla>>(),
                s.active_doc(),
            )
        };
        let active_hex = RgbaColor::from(active_color).to_hex();
        let secondary_hex = RgbaColor::from(secondary_color).to_hex();

        if self.picker_state.read(cx).value() != Some(active_color) {
            self.picker_state
                .update(cx, |s, cx| s.set_value(active_color, window, cx));
        }

        let hex_focused = self.hex_input.read(cx).focus_handle(cx).is_focused(window);
        if active_hex != self.last_synced_hex && !hex_focused {
            self.last_synced_hex = active_hex.clone();
            self.hex_invalid = false;
            self.hex_input
                .update(cx, |s, cx| s.set_value(active_hex.clone(), window, cx));
        }

        let current_bg = active_doc_pair
            .as_ref()
            .map(|(_, doc)| doc.read(cx).background);

        let featured: Vec<Hsla> = QUICK_PALETTE.iter().map(|&hex| rgb(hex).into()).collect();
        let state_swap_bg = self.app_state.clone();
        let picker_swap_bg = self.picker_state.clone();
        let state_swap = self.app_state.clone();
        let picker_swap = self.picker_state.clone();
        let state_reset = self.app_state.clone();
        let picker_reset = self.picker_state.clone();

        let active_section = section(
            "Active Color",
            &theme,
            div()
                .flex()
                .flex_col()
                .gap(px(GAP_M))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(GAP_M))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(10.0))
                                .child(
                                    div()
                                        .relative()
                                        .w(px(40.0))
                                        .h(px(40.0))
                                        .child(
                                            div()
                                                .id("colors-bg-swatch")
                                                .absolute()
                                                .right_0()
                                                .bottom_0()
                                                .w(px(22.0))
                                                .h(px(22.0))
                                                .rounded(px(5.0))
                                                .bg(secondary_color)
                                                .border_1()
                                                .border_color(theme.border)
                                                .cursor(CursorStyle::PointingHand)
                                                .tooltip(move |window, cx| {
                                                    Tooltip::new(format!(
                                                        "Background {} (click to swap)",
                                                        secondary_hex
                                                    ))
                                                    .build(window, cx)
                                                })
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    move |_, window, cx| {
                                                        let next =
                                                            state_swap_bg.update(cx, |s, cx| {
                                                                s.tools.swap_colors();
                                                                let c = s.tools.primary_color;
                                                                cx.notify();
                                                                c
                                                            });
                                                        picker_swap_bg.update(cx, |s, cx| {
                                                            s.set_value(next, window, cx);
                                                        });
                                                    },
                                                ),
                                        )
                                        .child(
                                            div().absolute().left_0().top_0().child(
                                                ColorPicker::new(&self.picker_state)
                                                    .featured_colors(featured)
                                                    .anchor(Anchor::BottomLeft),
                                            ),
                                        ),
                                )
                                .child(
                                    div()
                                        .id("colors-hex-input")
                                        .test_support()
                                        .w(px(104.0))
                                        .rounded(px(5.0))
                                        .border_1()
                                        .border_color(if self.hex_invalid {
                                            rgb(0xef4444).into()
                                        } else {
                                            theme.border
                                        })
                                        .child(
                                            div()
                                                .test_text(active_hex.clone())
                                                .child(Input::new(&self.hex_input).xsmall().w_full()),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(2.0))
                                .child(
                                    icon_button(
                                        "colors-swap-btn",
                                        IconName::ArrowLeftRight,
                                        "Swap FG / BG (X)",
                                        false,
                                    )
                                    .on_click(move |_, window, cx| {
                                        let next = state_swap.update(cx, |s, cx| {
                                            s.tools.swap_colors();
                                            let c = s.tools.primary_color;
                                            cx.notify();
                                            c
                                        });
                                        picker_swap.update(cx, |s, cx| {
                                            s.set_value(next, window, cx);
                                        });
                                    }),
                                )
                                .child(
                                    icon_button(
                                        "colors-reset-btn",
                                        IconName::RotateCcw,
                                        "Reset Default Colors (D)",
                                        false,
                                    )
                                    .on_click(move |_, window, cx| {
                                        let next = state_reset.update(cx, |s, cx| {
                                            s.tools.reset_colors();
                                            let c = s.tools.primary_color;
                                            cx.notify();
                                            c
                                        });
                                        picker_reset.update(cx, |s, cx| {
                                            s.set_value(next, window, cx);
                                        });
                                    }),
                                ),
                        ),
                ),
        );

        let mut swatch_rows = div().flex().flex_col().gap(px(5.0));
        for row_idx in 0..4 {
            let mut row = div().flex().flex_row().gap(px(5.0));
            for col_idx in 0..4 {
                let idx = row_idx * 4 + col_idx;
                let hex = QUICK_PALETTE[idx];
                let swatch_hsla: Hsla = rgb(hex).into();
                let swatch_hex = RgbaColor::from(swatch_hsla).to_hex();
                let selected = swatch_hex == active_hex;
                let state_swatch = self.app_state.clone();
                let picker_swatch = self.picker_state.clone();
                let tip_hex = swatch_hex.clone();

                let tile = swatch_tile(
                    SharedString::from(format!("paint-swatch-{}", idx)),
                    swatch_hsla,
                    selected,
                    24.0,
                    &theme,
                )
                .flex_1()
                .tooltip(move |window, cx| Tooltip::new(tip_hex.clone()).build(window, cx))
                .on_click(move |_, window, cx| {
                    state_swatch.update(cx, |s, cx| {
                        s.tools.primary_color = swatch_hsla;
                        cx.notify();
                    });
                    picker_swatch.update(cx, |s, cx| {
                        s.set_value(swatch_hsla, window, cx);
                    });
                })
                .test_support();
                row = row.child(tile);
            }
            swatch_rows = swatch_rows.child(row);
        }

        let mut paper_row = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .child(Label::new("Canvas Paper").text_xs());

        let mut paper_dots = div().flex().flex_row().items_center().gap(px(6.0));
        for (idx, &(label, bg_color)) in PAPER_OPTIONS.iter().enumerate() {
            let is_selected = current_bg == Some(bg_color);
            let state_bg = self.app_state.clone();
            let tip = format!("{} Paper", label);
            paper_dots = paper_dots.child(
                div()
                    .id(SharedString::from(format!("paper-dot-{}", idx)))
                    .test_support()
                    .w(px(20.0))
                    .h(px(20.0))
                    .rounded(px(10.0))
                    .bg(bg_color.to_hsla())
                    .border_2()
                    .border_color(if is_selected {
                        theme.accent
                    } else {
                        theme.border
                    })
                    .cursor(CursorStyle::PointingHand)
                    .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                    .on_click(move |_, _, cx| {
                        if let Some((_, doc)) = state_bg.read(cx).active_doc() {
                            doc.update(cx, |d, cx| {
                                d.set_background(bg_color);
                                cx.notify();
                            });
                        }
                    }),
            );
        }
        paper_row = paper_row.child(paper_dots);

        let mut root = div()
            .id("tul-paint-colors-scroll")
            .test_support()
            .size_full()
            .bg(theme.bg_panel)
            .p(px(PAD))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(active_section);

        if !recent_colors.is_empty() {
            let mut recent_row = div().flex().flex_row().flex_wrap().gap(px(4.0));
            for (idx, c) in recent_colors.into_iter().enumerate() {
                let hex_str = RgbaColor::from(c).to_hex();
                let selected = hex_str == active_hex;
                let state_recent = self.app_state.clone();
                let picker_recent = self.picker_state.clone();
                let tip_hex = hex_str.clone();
                recent_row = recent_row.child(
                    swatch_tile(
                        SharedString::from(format!("recent-swatch-{}", idx)),
                        c,
                        selected,
                        20.0,
                        &theme,
                    )
                    .w(px(20.0))
                    .tooltip(move |window, cx| Tooltip::new(tip_hex.clone()).build(window, cx))
                    .on_click(move |_, window, cx| {
                        state_recent.update(cx, |s, cx| {
                            s.tools.primary_color = c;
                            cx.notify();
                        });
                        picker_recent.update(cx, |s, cx| {
                            s.set_value(c, window, cx);
                        });
                    }),
                );
            }
            root = root
                .child(h_divider(&theme))
                .child(section("Recent", &theme, recent_row));
        }

        root.child(h_divider(&theme))
            .child(section("Quick Swatches", &theme, swatch_rows))
            .child(h_divider(&theme))
            .child(paper_row)
    }
}
