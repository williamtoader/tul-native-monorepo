use std::fs;
use std::path::Path;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::label::Label;
use gpui_kit::component::radio::{Radio, RadioGroup};
use gpui_kit::component::separator::Separator;
use gpui_kit::component::{Icon, Sizable as _};
use gpui_kit::{
    div, px, rgb, Context, CursorStyle, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Window,
};
use serde_json::json;
use tul_core::{ItemConfig, LayoutConfig, TabPosition, ToastKind};
use tul_gpui::{drag_ghost, ComponentContext, ThemeId, TulDragPayload};

use crate::components::console::ConsoleLogStore;
use crate::presets::{dashboard_preset, grid_preset, ide_preset};
use crate::sync_kit_theme;

const SAVE_FILE_PATH: &str = "tul_saved_layout.json";

pub struct SidebarView {
    ctx: ComponentContext,
    log: Entity<ConsoleLogStore>,
}

impl SidebarView {
    pub fn new(ctx: ComponentContext, log: Entity<ConsoleLogStore>) -> Self {
        Self { ctx, log }
    }
}

impl Render for SidebarView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.ctx.theme(cx);
        let current_theme_id = self.ctx.theme_id(cx);

        let drag_sources: Vec<(&'static str, &'static str, IconName, ItemConfig)> = vec![
            (
                "drag-editor",
                "Code Editor",
                IconName::FileCode,
                ItemConfig::component("editor", "Code Editor"),
            ),
            (
                "drag-console",
                "Terminal Console",
                IconName::Terminal,
                ItemConfig::component("console", "Terminal Console"),
            ),
            (
                "drag-datagrid",
                "Data Grid",
                IconName::Table,
                ItemConfig::component("datagrid", "Data Grid"),
            ),
            (
                "drag-image",
                "Image Viewer",
                IconName::Image,
                ItemConfig::component("image", "Image Viewer"),
            ),
            (
                "drag-generic",
                "Generic Panel",
                IconName::Square,
                ItemConfig::component("generic", "Generic Panel")
                    .with_state(json!({ "name": "New Panel" })),
            ),
            (
                "drag-stackL",
                "Left Stack",
                IconName::PanelLeft,
                ItemConfig::component("generic", "Left Stack")
                    .with_state(json!({ "name": "New Panel" }))
                    .with_tab_position(TabPosition::Left),
            ),
            (
                "drag-stackR",
                "Right Stack",
                IconName::PanelRight,
                ItemConfig::component("generic", "Right Stack")
                    .with_state(json!({ "name": "New Panel" }))
                    .with_tab_position(TabPosition::Right),
            ),
            (
                "drag-stackB",
                "Bottom Stack",
                IconName::PanelBottom,
                ItemConfig::component("generic", "Bottom Stack")
                    .with_state(json!({ "name": "New Panel" }))
                    .with_tab_position(TabPosition::Bottom),
            ),
            (
                "drag-stackH",
                "Headless Stack",
                IconName::LayoutGrid,
                ItemConfig::component("generic", "Headless Stack")
                    .with_state(json!({ "name": "Headless Panel" }))
                    .with_tab_position(TabPosition::Headless),
            ),
        ];

        let mut root = div()
            .id("tul-sidebar-scroll")
            .size_full()
            .p(px(14.0))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .text_color(theme.text_primary);

        // Header
        root = root.child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_size(px(20.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.accent)
                        .child("TulNative"),
                )
                .child(Label::new("GPUI Windowing Toolkit").secondary("Drag & Drop into layout")),
        );

        root = root.child(Separator::horizontal());

        // Components section
        let mut comp_list = div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(section_heading("COMPONENTS", theme.text_secondary));

        for (id, label, icon_name, cfg) in drag_sources {
            let drag_theme = theme.clone();
            let payload = TulDragPayload::External {
                config: cfg,
                title: SharedString::from(label),
            };
            let hover_bg = theme.bg_tab_active;
            let accent = theme.accent;
            comp_list = comp_list.child(
                div()
                    .id(id)
                    .px(px(10.0))
                    .py(px(7.0))
                    .rounded(px(theme.radius_inner))
                    .bg(theme.bg_tab)
                    .border_1()
                    .border_color(theme.border)
                    .text_size(px(12.5))
                    .cursor(CursorStyle::OpenHand)
                    .hover(move |s| s.bg(hover_bg).border_color(accent))
                    .on_drag(payload, move |data, _offset, _window, cx| {
                        drag_ghost(data, drag_theme.clone(), cx)
                    })
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .child(Icon::new(icon_name).small().text_color(theme.accent))
                    .child(Label::new(label)),
            );
        }
        root = root.child(comp_list);

        root = root.child(Separator::horizontal());

        // Theme section using GPUI Kit RadioGroup
        let selected_theme_idx = ThemeId::ALL
            .iter()
            .position(|tid| *tid == current_theme_id);
        let ctx_theme = self.ctx.clone();
        let theme_radios = ThemeId::ALL.iter().map(|tid| {
            Radio::new(SharedString::from(format!(
                "theme-radio-{}",
                tid.css_class()
            )))
            .label(tid.display_name())
        });

        root = root.child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(section_heading("THEME", theme.text_secondary))
                .child(
                    RadioGroup::vertical("theme-radio-group")
                        .selected_index(selected_theme_idx)
                        .on_change(move |idx, _window, cx| {
                            if let Some(&tid) = ThemeId::ALL.get(*idx) {
                                ctx_theme.set_theme(tid, cx);
                                sync_kit_theme(tid, cx);
                            }
                        })
                        .children(theme_radios),
                ),
        );

        root = root.child(Separator::horizontal());

        // Presets
        let ctx_ide = self.ctx.clone();
        let ctx_dash = self.ctx.clone();
        let ctx_grid = self.ctx.clone();
        root = root.child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(section_heading("PRESETS", theme.text_secondary))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(6.0))
                        .child(
                            Button::new("btn-preset-ide")
                                .outline()
                                .small()
                                .flex_1()
                                .label("IDE")
                                .on_click(move |_, _, cx| {
                                    let _ = ctx_ide.load_layout(ide_preset(), cx);
                                }),
                        )
                        .child(
                            Button::new("btn-preset-dash")
                                .outline()
                                .small()
                                .flex_1()
                                .label("Dash")
                                .on_click(move |_, _, cx| {
                                    let _ = ctx_dash.load_layout(dashboard_preset(), cx);
                                }),
                        )
                        .child(
                            Button::new("btn-preset-grid")
                                .outline()
                                .small()
                                .flex_1()
                                .label("Grid")
                                .on_click(move |_, _, cx| {
                                    let _ = ctx_grid.load_layout(grid_preset(), cx);
                                }),
                        ),
                ),
        );

        // Actions API
        let ctx_add = self.ctx.clone();
        let log_add = self.log.clone();
        root = root.child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(section_heading("ACTIONS API", theme.text_secondary))
                .child(
                    Button::new("btn-add-tab")
                        .primary()
                        .small()
                        .w_full()
                        .icon(IconName::Plus)
                        .label("Add Tab via API")
                        .on_click(move |_, _, cx| {
                            let cfg = ItemConfig::component("generic", "New API Tab")
                                .with_state(json!({ "name": "API Generated" }));
                            if ctx_add.add_component_to_active_stack(cfg, cx).is_some() {
                                log_add.update(cx, |l, cx| {
                                    l.push(
                                        "Tab added to active stack",
                                        Some(rgb(0x50fa7b).into()),
                                        cx,
                                    );
                                });
                            } else {
                                log_add.update(cx, |l, cx| {
                                    l.push(
                                        "Click a tab stack to focus it first",
                                        Some(rgb(0xff5555).into()),
                                        cx,
                                    );
                                });
                            }
                        }),
                ),
        );

        // State persistence
        let ctx_save = self.ctx.clone();
        let log_save = self.log.clone();
        let ctx_load = self.ctx.clone();
        let log_load = self.log.clone();
        let ctx_reset = self.ctx.clone();
        let log_reset = self.log.clone();

        root = root.child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(section_heading("STATE", theme.text_secondary))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(6.0))
                        .child(
                            Button::new("btn-save")
                                .secondary()
                                .small()
                                .flex_1()
                                .icon(IconName::Save)
                                .label("Save")
                                .on_click(move |_, _, cx| {
                                    let cfg = ctx_save.to_config(cx);
                                    if let Ok(json_str) = serde_json::to_string_pretty(&cfg)
                                        && fs::write(SAVE_FILE_PATH, json_str).is_ok()
                                    {
                                        log_save.update(cx, |l, cx| {
                                            l.push(
                                                "Layout saved to tul_saved_layout.json",
                                                Some(rgb(0x50fa7b).into()),
                                                cx,
                                            );
                                        });
                                        ctx_save.show_toast(
                                            "Layout saved",
                                            ToastKind::Success,
                                            cx,
                                        );
                                    }
                                }),
                        )
                        .child(
                            Button::new("btn-load")
                                .secondary()
                                .small()
                                .flex_1()
                                .icon(IconName::FolderOpen)
                                .label("Load")
                                .on_click(move |_, _, cx| {
                                    if Path::new(SAVE_FILE_PATH).exists()
                                        && let Ok(raw) = fs::read_to_string(SAVE_FILE_PATH)
                                        && let Ok(cfg) = serde_json::from_str::<LayoutConfig>(&raw)
                                    {
                                        let _ = ctx_load.load_layout(cfg, cx);
                                        log_load.update(cx, |l, cx| {
                                            l.push(
                                                "Layout loaded successfully",
                                                Some(rgb(0x50fa7b).into()),
                                                cx,
                                            );
                                        });
                                        ctx_load.show_toast(
                                            "Layout loaded",
                                            ToastKind::Success,
                                            cx,
                                        );
                                    } else {
                                        log_load.update(cx, |l, cx| {
                                            l.push(
                                                "No saved layout found",
                                                Some(rgb(0xff5555).into()),
                                                cx,
                                            );
                                        });
                                        ctx_load.show_toast(
                                            "No saved layout found",
                                            ToastKind::Error,
                                            cx,
                                        );
                                    }
                                }),
                        ),
                )
                .child(
                    Button::new("btn-reset")
                        .outline()
                        .small()
                        .w_full()
                        .icon(IconName::RotateCcw)
                        .label("Reset Default")
                        .on_click(move |_, _, cx| {
                            let _ = ctx_reset.load_layout(ide_preset(), cx);
                            log_reset.update(cx, |l, cx| {
                                l.push(
                                    "Layout reset to IDE Default",
                                    Some(rgb(0xf1fa8c).into()),
                                    cx,
                                );
                            });
                        }),
                ),
        );

        root
    }
}

fn section_heading(title: &'static str, color: gpui_kit::Hsla) -> impl IntoElement {
    div()
        .text_size(px(10.5))
        .font_weight(FontWeight::BOLD)
        .text_color(color)
        .child(title)
}
