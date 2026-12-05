use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::base::TestTextExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _, DropdownButton};
use gpui_kit::component::menu::PopupMenuItem;
use gpui_kit::component::tag::Tag;
use gpui_kit::component::Sizable as _;
use gpui_kit::{
    div, px, rgb, Anchor, Bounds, Entity, InteractiveElement, IntoElement, ParentElement, Pixels,
    SharedString, Styled, TestSupportExt as _,
};
use tul_core::NodeId;
use tul_gpui::Theme;

use crate::model::{DrawCommand, PaintDocument};
use crate::ui::{icon_button, v_divider, GAP_M};

const ZOOM_PRESETS: [(&str, f32); 5] = [
    ("25%", 0.25),
    ("50%", 0.5),
    ("100%", 1.0),
    ("200%", 2.0),
    ("400%", 4.0),
];

pub struct StatusBarProps<'a> {
    pub comp_id: &'a NodeId,
    pub theme: &'a Theme,
    pub hover_pos: Option<(f32, f32)>,
    pub canvas_width: f32,
    pub canvas_height: f32,
    pub draft: Option<&'a DrawCommand>,
    pub active_layer_name: &'a str,
    pub active_layer_visible: bool,
    pub alt_held: bool,
    pub is_dirty: bool,
    pub zoom: f32,
    pub doc: &'a Entity<PaintDocument>,
    pub viewport_bounds: &'a Rc<Cell<Bounds<Pixels>>>,
}

fn viewport_center_and_size(vp_bounds: &Rc<Cell<Bounds<Pixels>>>) -> ((f32, f32), (f32, f32)) {
    let vp = vp_bounds.get();
    let w: f32 = vp.size.width.into();
    let h: f32 = vp.size.height.into();
    ((w * 0.5, h * 0.5), (w, h))
}

pub fn render_status_bar(props: StatusBarProps<'_>) -> impl IntoElement + use<> {
    let zoom_pct = (props.zoom * 100.0).round() as i32;
    let cursor_str = props
        .hover_pos
        .map(|(x, y)| format!("{:.0}, {:.0}", x, y))
        .unwrap_or_else(|| "—".to_string());

    let geom_str = match props.draft {
        Some(DrawCommand::Rect { start, end, .. } | DrawCommand::Ellipse { start, end, .. }) => {
            format!("{:.0} × {:.0} px", (end.0 - start.0).abs(), (end.1 - start.1).abs())
        }
        Some(DrawCommand::Line { start, end, .. }) => {
            let dx = end.0 - start.0;
            let dy = end.1 - start.1;
            let len = dx.hypot(dy);
            let deg = dy.atan2(dx).to_degrees();
            format!("{:.0} px  {:.0}°", len, deg)
        }
        _ => format!("{:.0} × {:.0} px", props.canvas_width, props.canvas_height),
    };

    let mut left = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(GAP_M))
        .text_size(px(11.0))
        .text_color(props.theme.text_secondary)
        .child(
            div()
                .min_w(px(64.0))
                .font_family(props.theme.mono_font_family.clone())
                .text_color(props.theme.text_primary)
                .child(cursor_str),
        )
        .child(v_divider(props.theme))
        .child(
            div()
                .id("paint-canvas-size")
                .test_support()
                .font_family(props.theme.mono_font_family.clone())
                .child(div().test_text(geom_str.clone()).child(geom_str)),
        )
        .child(v_divider(props.theme))
        .child(
            div()
                .id("paint-active-layer")
                .test_support()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .child(
                    div()
                        .text_color(props.theme.text_primary)
                        .test_text(props.active_layer_name.to_string())
                        .child(props.active_layer_name.to_string()),
                ),
        );

    if !props.active_layer_visible {
        left = left.child(
            div()
                .id("paint-layer-hidden-tag")
                .test_support()
                .child(
                    Tag::secondary()
                        .outline()
                        .child(div().text_color(rgb(0xf59e0b)).test_text("Hidden").child("Hidden")),
                ),
        );
    }

    if props.alt_held {
        left = left
            .child(v_divider(props.theme))
            .child(div().text_color(props.theme.accent).child("Alt: Sample"));
    }

    let doc_out = props.doc.clone();
    let vp_out = props.viewport_bounds.clone();
    let doc_reset = props.doc.clone();
    let vp_reset = props.viewport_bounds.clone();
    let doc_menu = props.doc.clone();
    let vp_menu = props.viewport_bounds.clone();
    let doc_in = props.doc.clone();
    let vp_in = props.viewport_bounds.clone();
    let doc_fit = props.doc.clone();
    let vp_fit = props.viewport_bounds.clone();

    let mut right = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(4.0))
        .flex_none();

    if props.is_dirty {
        right = right
            .child(
                div()
                    .id("paint-unsaved-tag")
                    .test_support()
                    .text_size(px(11.0))
                    .text_color(props.theme.accent)
                    .px(px(6.0))
                    .child(div().test_text("● Unsaved").child("● Unsaved")),
            )
            .child(v_divider(props.theme));
    }

    let zoom_label = format!("{}%", zoom_pct);
    let zoom_dropdown = DropdownButton::new(SharedString::from(format!("status-zoom-dd-{}", props.comp_id)))
        .ghost()
        .xsmall()
        .button(
            Button::new("paint-zoom-reset")
                .label(zoom_label.clone())
                .tooltip("Reset to 100% (⌘1)")
                .on_click(move |_, _, cx| {
                    let (center, vp_size) = viewport_center_and_size(&vp_reset);
                    doc_reset.update(cx, |d, cx| {
                        d.zoom_at(1.0, center, vp_size);
                        cx.notify();
                    });
                }),
        )
        .dropdown_menu_with_anchor(Anchor::BottomRight, move |mut menu, _, _| {
            let doc_m_fit = doc_menu.clone();
            let vp_m_fit = vp_menu.clone();
            let doc_m_100 = doc_menu.clone();
            let vp_m_100 = vp_menu.clone();
            menu = menu
                .item(PopupMenuItem::new("Fit to Window (⌘0)").on_click(move |_, _, cx| {
                    let (_, (vp_w, vp_h)) = viewport_center_and_size(&vp_m_fit);
                    doc_m_fit.update(cx, |d, cx| {
                        if vp_w > 40.0 && vp_h > 40.0 {
                            d.fit_to_viewport(vp_w, vp_h);
                        } else {
                            d.set_zoom(1.0);
                            d.pan = (0.0, 0.0);
                        }
                        cx.notify();
                    });
                }))
                .item(PopupMenuItem::new("Actual Size 100% (⌘1)").on_click(move |_, _, cx| {
                    let (center, vp_size) = viewport_center_and_size(&vp_m_100);
                    doc_m_100.update(cx, |d, cx| {
                        d.zoom_at(1.0, center, vp_size);
                        cx.notify();
                    });
                }))
                .separator();

            for &(label, z) in &ZOOM_PRESETS {
                let d_preset = doc_menu.clone();
                let vp_preset = vp_menu.clone();
                menu = menu.item(PopupMenuItem::new(label).on_click(move |_, _, cx| {
                    let (center, vp_size) = viewport_center_and_size(&vp_preset);
                    d_preset.update(cx, |d, cx| {
                        d.zoom_at(z, center, vp_size);
                        cx.notify();
                    });
                }));
            }
            menu
        });

    right = right
        .child(
            icon_button(
                "paint-zoom-out",
                IconName::ZoomOut,
                "Zoom Out (⌘-)",
                false,
            )
            .on_click(move |_, _, cx| {
                let (center, vp_size) = viewport_center_and_size(&vp_out);
                doc_out.update(cx, |d, cx| {
                    let next = d.zoom_step(-1);
                    d.zoom_at(next, center, vp_size);
                    cx.notify();
                });
            }),
        )
        .child(
            div()
                .id("paint-zoom-readout")
                .test_support()
                .child(div().test_text(zoom_label).child(zoom_dropdown)),
        )
        .child(
            icon_button(
                "paint-zoom-in",
                IconName::ZoomIn,
                "Zoom In (⌘=)",
                false,
            )
            .on_click(move |_, _, cx| {
                let (center, vp_size) = viewport_center_and_size(&vp_in);
                doc_in.update(cx, |d, cx| {
                    let next = d.zoom_step(1);
                    d.zoom_at(next, center, vp_size);
                    cx.notify();
                });
            }),
        )
        .child(
            icon_button(
                "paint-zoom-fit",
                IconName::Scan,
                "Fit to Window (⌘0)",
                false,
            )
            .on_click(move |_, _, cx| {
                let (_, (vp_w, vp_h)) = viewport_center_and_size(&vp_fit);
                doc_fit.update(cx, |d, cx| {
                    if vp_w > 40.0 && vp_h > 40.0 {
                        d.fit_to_viewport(vp_w, vp_h);
                    } else {
                        d.set_zoom(1.0);
                        d.pan = (0.0, 0.0);
                    }
                    cx.notify();
                });
            }),
        );

    div()
        .id("paint-status-bar")
        .test_support()
        .flex_none()
        .px(px(10.0))
        .py(px(3.0))
        .bg(props.theme.bg_tab)
        .border_t_1()
        .border_color(props.theme.border)
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(left)
        .child(right)
}
