mod components;
mod presets;

use std::fs;

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::{
    px, rgb, size, App, AppContext, Bounds, Hsla, TitlebarOptions, WindowBounds, WindowOptions,
};
use tul_core::{LayoutEvent, LayoutSettings, ToastKind};
use tul_gpui::{register_keybindings, WorkspaceModel, WorkspaceView};

use crate::components::console::{ConsoleLogStore, ConsoleView};
use crate::components::datagrid::DataGridView;
use crate::components::editor::TextEditorView;
use crate::components::generic::GenericPanelView;
use crate::components::image_viewer::ImageViewerView;
use crate::components::sidebar::SidebarView;
use crate::components::ui_gallery::UiGalleryView;
use crate::presets::ide_preset;

pub use tul_ui::sync_kit_theme;

fn main() {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(|cx: &mut App| {
            gpui_kit::init(cx);
            libdevtuls::agent::attach_if_env(cx);
            Theme::change(ThemeMode::Dark, None, cx);
            register_keybindings(cx);

            let console_log = cx.new(|_| ConsoleLogStore::default());
            let workspace = cx.new(|_| {
                WorkspaceModel::new(LayoutSettings {
                    only_resize_active_tabs: true,
                    enable_minimize: true,
                    enable_popout: true,
                    has_headers: true,
                })
            });

            // Register all 6 TulWEB demo component factories
            let log_sidebar = console_log.clone();
            let log_editor = console_log.clone();
            let log_console = console_log.clone();

            workspace.update(cx, |ws, cx| {
                ws.register_component("sidebar", move |ctx, _w, cx| {
                    let log = log_sidebar.clone();
                    cx.new(|_| SidebarView::new(ctx, log)).into()
                });
                ws.register_component("editor", move |ctx, window, cx| {
                    let log = log_editor.clone();
                    cx.new(|cx| TextEditorView::new(ctx, log, window, cx)).into()
                });
                ws.register_component("console", move |ctx, _w, cx| {
                    let log = log_console.clone();
                    cx.new(|cx| ConsoleView::new(ctx, log, cx)).into()
                });
                ws.register_component("generic", |ctx, _w, cx| {
                    cx.new(|_| GenericPanelView::new(ctx)).into()
                });
                ws.register_component("datagrid", |ctx, _w, cx| {
                    cx.new(|_| DataGridView::new(ctx)).into()
                });
                ws.register_component("image", |ctx, _w, cx| {
                    cx.new(|_| ImageViewerView::new(ctx)).into()
                });
                ws.register_component("ui_gallery", |ctx, _w, cx| {
                    cx.new(|_| UiGalleryView::new(ctx)).into()
                });

                // Forward lifecycle events to console log & Cmd+S save
                let log_events = console_log.clone();
                ws.add_event_listener(move |event, model, cx| {
                    let comp_label = |cid: &tul_core::NodeId| -> String {
                        model
                            .engine
                            .get_component_by_id(cid)
                            .and_then(|n| n.as_component())
                            .map(|c| c.title.clone())
                            .unwrap_or_else(|| cid.0.clone())
                    };

                    let entry: Option<(String, Option<Hsla>)> = match event {
                        LayoutEvent::SaveRequested => {
                            let cfg = model.engine.to_config();
                            if let Ok(json_str) = serde_json::to_string_pretty(&cfg) {
                                let _ = fs::write("tul_saved_layout.json", json_str);
                            }
                            Some(("Layout saved (Cmd/Ctrl+S)".into(), Some(rgb(0x50fa7b).into())))
                        }
                        LayoutEvent::StateChanged => {
                            Some(("Event: stateChanged".into(), Some(rgb(0x8be9fd).into())))
                        }
                        LayoutEvent::ComponentCreated { .. } => Some((
                            "Event: componentCreated".into(),
                            Some(rgb(0x50fa7b).into()),
                        )),
                        LayoutEvent::Init { component_id } => Some((
                            format!("{} Lifecycle: init()", comp_label(component_id)),
                            Some(rgb(0x50fa7b).into()),
                        )),
                        LayoutEvent::Active { component_id } => Some((
                            format!("{} Active", comp_label(component_id)),
                            Some(rgb(0xbd93f9).into()),
                        )),
                        LayoutEvent::Inactive { component_id } => Some((
                            format!("{} Inactive", comp_label(component_id)),
                            Some(rgb(0xff79c6).into()),
                        )),
                        LayoutEvent::Focus { component_id } => Some((
                            format!("{} Focused", comp_label(component_id)),
                            Some(rgb(0xf1fa8c).into()),
                        )),
                        LayoutEvent::Defocus { component_id } => Some((
                            format!("{} Unfocused", comp_label(component_id)),
                            Some(rgb(0x6272a4).into()),
                        )),
                        LayoutEvent::Move { component_id } => Some((
                            format!("{} Moved", comp_label(component_id)),
                            Some(rgb(0x8be9fd).into()),
                        )),
                        LayoutEvent::PopoutCreated { popout_id, stack_id } => Some((
                            format!("Popout created: {} (Stack: {})", popout_id, stack_id),
                            Some(rgb(0xff79c6).into()),
                        )),
                        LayoutEvent::PopoutRestored { stack_id } => Some((
                            format!("Popout restored (Stack: {})", stack_id),
                            Some(rgb(0x50fa7b).into()),
                        )),
                        LayoutEvent::PopoutClosed { popout_id, .. } => Some((
                            format!("Popout closed: {}", popout_id),
                            Some(rgb(0xf1fa8c).into()),
                        )),
                        _ => None,
                    };

                    if let Some((msg, color)) = entry {
                        log_events.update(cx, |l, cx| l.push(msg, color, cx));
                    }
                });

                let _ = ws.load_layout(ide_preset(), cx);
                ws.show_toast("TulNative IDE Preset Ready", ToastKind::Info, cx);
            });

            let bounds = WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(1400.0), px(900.0)),
                cx,
            ));
            let win_task = gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(bounds),
                    titlebar: Some(TitlebarOptions {
                        title: Some("TulNative — GPUI Windowing Toolkit".into()),
                        ..Default::default()
                    }),
                    focus: true,
                    show: true,
                    ..Default::default()
                },
                cx,
                move |_window, cx| cx.new(|cx| WorkspaceView::new(workspace.clone(), cx)),
            );
            cx.spawn(async move |_| {
                win_task.await.expect("Failed to open main TulNative window");
            })
            .detach();

            cx.activate(true);
        });
}
