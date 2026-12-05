use gpui_kit::assets::IconName;
use gpui_kit::base::TestTextExt as _;
use gpui_kit::component::label::Label;
use gpui_kit::component::slider::{Slider, SliderState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::tag::Tag;
use gpui_kit::component::{Disableable as _, Icon, Sizable as _};
use gpui_kit::{
    div, px, Entity, InteractiveElement, IntoElement, ParentElement, Styled, TestSupportExt as _,
};
use tul_core::NodeId;
use tul_gpui::Theme;

use crate::model::{PaintAppState, PaintDocument, ToolKind, ToolSettings};
use crate::panels::toolstrip::tool_icon;
use crate::ui::{icon_button, v_divider, GAP_M, GAP_S};

pub struct OptionsBarProps<'a> {
    pub comp_id: &'a NodeId,
    pub theme: &'a Theme,
    pub tools: ToolSettings,
    pub show_grid: bool,
    pub can_undo: bool,
    pub can_redo: bool,
    pub size_slider: &'a Entity<SliderState>,
    pub opacity_slider: &'a Entity<SliderState>,
    pub app_state: &'a Entity<PaintAppState>,
    pub doc: &'a Entity<PaintDocument>,
}

pub fn render_options_bar(props: OptionsBarProps<'_>) -> impl IntoElement + use<> {
    let _ = props.comp_id;
    let tool = props.tools.tool;
    let width_val = props.tools.effective_width().round() as i32;
    let opacity_pct = (props.tools.opacity * 100.0).round() as i32;

    let mut left = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(GAP_M))
        .min_w_0()
        .child(
            div()
                .id("paint-active-tool")
                .test_support()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(5.0))
                .px(px(7.0))
                .py(px(3.0))
                .rounded(px(5.0))
                .bg(props.theme.bg_tab_active)
                .border_1()
                .border_color(props.theme.border)
                .child(Icon::new(tool_icon(tool)).xsmall())
                .child(div().test_text(tool.label()).child(Label::new(tool.label()).text_xs())),
        )
        .child(v_divider(props.theme));

    let show_size = matches!(
        tool,
        ToolKind::Brush
            | ToolKind::Pencil
            | ToolKind::Eraser
            | ToolKind::Line
            | ToolKind::Rect
            | ToolKind::Ellipse
    );
    let show_opacity = matches!(
        tool,
        ToolKind::Brush
            | ToolKind::Pencil
            | ToolKind::Line
            | ToolKind::Rect
            | ToolKind::Ellipse
            | ToolKind::FillBucket
    );

    if show_size {
        let size_text = format!("{} px", width_val);
        left = left.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(GAP_S))
                .child(Label::new("Size").text_xs())
                .child(
                    div()
                        .id("paint-size-slider-wrap")
                        .test_support()
                        .w(px(116.0))
                        .px(px(8.0))
                        .child(Slider::new(props.size_slider).horizontal()),
                )
                .child(
                    div()
                        .id("paint-tool-size")
                        .test_support()
                        .child(
                            Tag::secondary()
                                .outline()
                                .child(div().test_text(size_text.clone()).child(size_text)),
                        ),
                ),
        );
    }

    if show_opacity {
        let opacity_text = format!("{}%", opacity_pct);
        left = left.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(GAP_S))
                .child(Label::new("Opacity").text_xs())
                .child(
                    div()
                        .id("paint-opacity-slider-wrap")
                        .test_support()
                        .w(px(104.0))
                        .px(px(8.0))
                        .child(Slider::new(props.opacity_slider).horizontal()),
                )
                .child(
                    div()
                        .id("paint-tool-opacity")
                        .test_support()
                        .child(
                            Tag::secondary()
                                .outline()
                                .child(div().test_text(opacity_text.clone()).child(opacity_text)),
                        ),
                ),
        );
    }

    if matches!(tool, ToolKind::Rect | ToolKind::Ellipse) {
        let state_filled = props.app_state.clone();
        left = left.child(
            Switch::new("paint-opt-filled")
                .checked(props.tools.filled_shapes)
                .label("Fill")
                .on_click(move |checked, _, cx| {
                    let next = *checked;
                    state_filled.update(cx, |s, cx| {
                        s.tools.filled_shapes = next;
                        cx.notify();
                    });
                }),
        );
    }

    if tool == ToolKind::Eyedropper {
        let state_ret = props.app_state.clone();
        left = left.child(
            Switch::new("paint-opt-auto-ret")
                .checked(props.tools.eyedropper_auto_return)
                .label("Auto-return")
                .on_click(move |checked, _, cx| {
                    let next = *checked;
                    state_ret.update(cx, |s, cx| {
                        s.tools.eyedropper_auto_return = next;
                        cx.notify();
                    });
                }),
        );
    }

    let hint = match tool {
        ToolKind::Eraser => Some("Paints paper color"),
        ToolKind::Line => Some("Shift: 45° snap"),
        ToolKind::Rect | ToolKind::Ellipse => Some("Shift: 1:1"),
        ToolKind::FillBucket => Some("Fills active layer"),
        ToolKind::Eyedropper => Some("Alt+Click also samples"),
        ToolKind::Brush | ToolKind::Pencil => None,
    };
    if let Some(hint_text) = hint {
        left = left.child(
            div()
                .text_size(px(11.0))
                .text_color(props.theme.text_secondary)
                .child(hint_text),
        );
    }

    let doc_grid = props.doc.clone();
    let doc_undo = props.doc.clone();
    let doc_redo = props.doc.clone();

    let right = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(4.0))
        .flex_none()
        .child(
            icon_button(
                "paint-opt-grid",
                IconName::Grid3x3,
                "Toggle Grid (⌘')",
                props.show_grid,
            )
            .on_click(move |_, _, cx| {
                doc_grid.update(cx, |d, cx| {
                    d.show_grid = !d.show_grid;
                    cx.notify();
                });
            }),
        )
        .child(v_divider(props.theme))
        .child(
            icon_button(
                "paint-opt-undo",
                IconName::Undo2,
                "Undo (⌘Z)",
                false,
            )
            .disabled(!props.can_undo)
            .on_click(move |_, _, cx| {
                doc_undo.update(cx, |d, cx| {
                    d.undo_and_notify(cx);
                });
            }),
        )
        .child(
            icon_button(
                "paint-opt-redo",
                IconName::Redo2,
                "Redo (⇧⌘Z)",
                false,
            )
            .disabled(!props.can_redo)
            .on_click(move |_, _, cx| {
                doc_redo.update(cx, |d, cx| {
                    d.redo_and_notify(cx);
                });
            }),
        );

    div()
        .id("paint-options-bar")
        .test_support()
        .flex_none()
        .px(px(10.0))
        .py(px(5.0))
        .bg(props.theme.bg_tab)
        .border_b_1()
        .border_color(props.theme.border)
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(left)
        .child(right)
}
