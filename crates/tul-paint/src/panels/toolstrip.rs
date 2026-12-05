use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::color_picker::{ColorPicker, ColorPickerEvent, ColorPickerState};
use gpui_kit::component::Sizable as _;
use gpui_kit::{
    div, px, Anchor, AppContext, Context, CursorStyle, Entity, InteractiveElement, IntoElement,
    MouseButton, ParentElement, Render, SharedString, Styled, TestSupportExt as _, Window,
};
use tul_gpui::ComponentContext;

use crate::model::{PaintAppState, ToolKind};
use crate::ui::{h_divider, icon_button, GAP_S, GAP_XS};

const PAINT_TOOLS: [ToolKind; 3] = [ToolKind::Brush, ToolKind::Pencil, ToolKind::Eraser];
const SHAPE_TOOLS: [ToolKind; 3] = [ToolKind::Line, ToolKind::Rect, ToolKind::Ellipse];
const UTILITY_TOOLS: [ToolKind; 2] = [ToolKind::FillBucket, ToolKind::Eyedropper];

pub struct ToolstripPanelView {
    ctx: ComponentContext,
    app_state: Entity<PaintAppState>,
    picker_state: Entity<ColorPickerState>,
}

impl ToolstripPanelView {
    pub fn new(
        ctx: ComponentContext,
        app_state: Entity<PaintAppState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&app_state, |_, _, cx| cx.notify()).detach();
        let initial_color = app_state.read(cx).tools.primary_color;
        let picker_state =
            cx.new(|cx| ColorPickerState::new(window, cx).default_value(initial_color));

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

        Self {
            ctx,
            app_state,
            picker_state,
        }
    }

    fn render_group(
        &self,
        tools: &[ToolKind],
        active_tool: ToolKind,
    ) -> impl IntoElement {
        let mut col = div().flex().flex_col().items_center().gap(px(GAP_XS));
        for &tool in tools {
            let is_active = tool == active_tool;
            let state_tool = self.app_state.clone();
            let tooltip = format!(
                "{} ({}) — {}",
                tool.label(),
                tool.shortcut(),
                tool.tooltip_hint()
            );
            let btn = if is_active {
                Button::new(SharedString::from(format!("strip-tool-{}", tool.label()))).primary()
            } else {
                Button::new(SharedString::from(format!("strip-tool-{}", tool.label()))).ghost()
            }
            .small()
            .icon(tool_icon(tool))
            .tooltip(tooltip)
            .on_click(move |_, _, cx| {
                state_tool.update(cx, |s, cx| {
                    s.set_tool(tool, cx);
                });
            });
            col = col.child(btn);
        }
        col
    }
}

impl Render for ToolstripPanelView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.ctx.theme(cx);
        let (active_tool, primary_color, secondary_color) = {
            let s = self.app_state.read(cx);
            (
                s.tools.tool,
                s.tools.primary_color,
                s.tools.secondary_color,
            )
        };

        if self.picker_state.read(cx).value() != Some(primary_color) {
            self.picker_state
                .update(cx, |s, cx| s.set_value(primary_color, window, cx));
        }

        let state_swap_bg = self.app_state.clone();
        let state_swap_btn = self.app_state.clone();
        let state_reset = self.app_state.clone();

        div()
            .id("tul-paint-toolstrip")
            .test_support()
            .size_full()
            .bg(theme.bg_panel)
            .py(px(8.0))
            .px(px(6.0))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(GAP_S))
            .child(self.render_group(&PAINT_TOOLS, active_tool))
            .child(h_divider(&theme))
            .child(self.render_group(&SHAPE_TOOLS, active_tool))
            .child(h_divider(&theme))
            .child(self.render_group(&UTILITY_TOOLS, active_tool))
            .child(div().flex_1())
            .child(h_divider(&theme))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(GAP_XS))
                    .child(
                        div()
                            .relative()
                            .w(px(36.0))
                            .h(px(36.0))
                            .child(
                                div()
                                    .id("strip-bg-swatch")
                                    .absolute()
                                    .right_0()
                                    .bottom_0()
                                    .w(px(18.0))
                                    .h(px(18.0))
                                    .rounded(px(4.0))
                                    .bg(secondary_color)
                                    .border_1()
                                    .border_color(theme.border)
                                    .cursor(CursorStyle::PointingHand)
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        state_swap_bg.update(cx, |s, cx| {
                                            s.tools.swap_colors();
                                            cx.notify();
                                        });
                                    }),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .top_0()
                                    .child(
                                        ColorPicker::new(&self.picker_state)
                                            .small()
                                            .anchor(Anchor::BottomLeft),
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
                                    "strip-swap-colors",
                                    IconName::ArrowLeftRight,
                                    "Swap FG / BG (X)",
                                    false,
                                )
                                .on_click(move |_, _, cx| {
                                    state_swap_btn.update(cx, |s, cx| {
                                        s.tools.swap_colors();
                                        cx.notify();
                                    });
                                }),
                            )
                            .child(
                                icon_button(
                                    "strip-reset-colors",
                                    IconName::RotateCcw,
                                    "Reset Default Colors (D)",
                                    false,
                                )
                                .on_click(move |_, _, cx| {
                                    state_reset.update(cx, |s, cx| {
                                        s.tools.reset_colors();
                                        cx.notify();
                                    });
                                }),
                            ),
                    ),
            )
    }
}

pub const fn tool_icon(tool: ToolKind) -> IconName {
    match tool {
        ToolKind::Brush => IconName::Brush,
        ToolKind::Pencil => IconName::Pencil,
        ToolKind::Eraser => IconName::Eraser,
        ToolKind::Line => IconName::Slash,
        ToolKind::Rect => IconName::Square,
        ToolKind::Ellipse => IconName::Circle,
        ToolKind::FillBucket => IconName::PaintBucket,
        ToolKind::Eyedropper => IconName::Pipette,
    }
}
