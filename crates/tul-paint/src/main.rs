mod dialogs;
mod export;
mod file_ops;
mod layout;
mod menus;
mod model;
mod panels;
mod shell;
mod ui;

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::{
    px, rgb, size, App, AppContext, Bounds, TitlebarOptions, WindowBounds, WindowOptions,
};
use tul_core::{LayoutEvent, LayoutSettings, ToastKind};
use tul_gpui::{register_keybindings, ThemeId, WorkspaceModel};

use crate::dialogs::prompt_close_dirty_tab;
use crate::file_ops::save_active_project;
use crate::layout::paint_studio_layout;
use crate::menus::{register_menu_action_handlers, register_paint_keybindings_and_menus};
use crate::model::{PaintAppState, RgbaColor};
use crate::panels::canvas::CanvasPanelView;
use crate::panels::colors::ColorsPanelView;
use crate::panels::history::HistoryPanelView;
use crate::panels::layers::LayersPanelView;
use crate::panels::toolstrip::ToolstripPanelView;
use crate::shell::PaintShell;

/// Keep GPUI Kit's global component theme synchronized with TulNative's active theme.
pub fn sync_kit_theme(theme_id: ThemeId, cx: &mut App) {
    let mode = if theme_id.is_light() {
        ThemeMode::Light
    } else {
        ThemeMode::Dark
    };
    Theme::change(mode, None, cx);

    let tul = tul_gpui::Theme::from_id(theme_id);
    let primary_fg = match theme_id {
        ThemeId::Orbit | ThemeId::Executive | ThemeId::Cyber => rgb(0x0b0f17).into(),
        ThemeId::Nordic | ThemeId::Light | ThemeId::Retro => rgb(0xffffff).into(),
    };
    Theme::update(cx, |kit| {
        kit.colors.primary = tul.accent;
        kit.colors.primary_hover = tul.accent_hover;
        kit.colors.primary_active = tul.accent_hover;
        kit.colors.primary_foreground = primary_fg;
        kit.colors.accent = tul.accent;
        kit.colors.accent_foreground = primary_fg;
        kit.colors.ring = tul.accent;
    });
}

fn main() {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(|cx: &mut App| {
            gpui_kit::init(cx);
            libdevtuls::agent::attach_if_env(cx);
            sync_kit_theme(ThemeId::Orbit, cx);
            register_keybindings(cx);
            register_paint_keybindings_and_menus(cx);

            let app_state = cx.new(|_| PaintAppState::default());

            let state_for_tools = app_state.clone();
            libdevtuls::agent::register_state("tools", move |cx| {
                let s = state_for_tools.read(cx);
                let t = &s.tools;
                serde_json::json!({
                    "tool": format!("{:?}", t.tool),
                    "primary_hex": RgbaColor::from(t.primary_color).to_hex(),
                    "secondary_hex": RgbaColor::from(t.secondary_color).to_hex(),
                    "brush_size": t.brush_size,
                    "opacity": t.opacity,
                    "filled_shapes": t.filled_shapes,
                    "eyedropper_auto_return": t.eyedropper_auto_return,
                })
            });

            let state_for_doc = app_state.clone();
            libdevtuls::agent::register_state("document", move |cx| {
                let s = state_for_doc.read(cx);
                let doc_entity = s
                    .active_doc_id
                    .as_ref()
                    .and_then(|id| s.documents.get(id))
                    .or_else(|| s.documents.values().next());
                let Some(doc_ent) = doc_entity else {
                    return serde_json::Value::Null;
                };
                let d = doc_ent.read(cx);
                serde_json::json!({
                    "title": d.title,
                    "canvas_width": d.canvas_width,
                    "canvas_height": d.canvas_height,
                    "layer_count": d.layers.len(),
                    "active_layer_idx": d.active_layer_idx,
                    "zoom": d.zoom,
                    "pan": d.pan,
                    "show_grid": d.show_grid,
                    "history_len": d.history.len(),
                    "history_cursor": d.history_cursor,
                    "open_documents": s.documents.len(),
                })
            });
            let workspace = cx.new(|_| {
                WorkspaceModel::new(LayoutSettings {
                    only_resize_active_tabs: true,
                    enable_minimize: true,
                    enable_popout: true,
                    has_headers: true,
                })
            });

            register_menu_action_handlers(app_state.clone(), workspace.clone(), cx);

            let (dirty_docs, force_close_docs) = {
                let s = app_state.read(cx);
                (s.dirty_docs.clone(), s.force_close_docs.clone())
            };

            let state_toolstrip = app_state.clone();
            let state_canvas = app_state.clone();
            let ws_canvas = workspace.clone();
            let state_colors = app_state.clone();
            let state_layers = app_state.clone();
            let ws_layers = workspace.clone();
            let state_history = app_state.clone();
            let ws_history = workspace.clone();
            let state_events = app_state.clone();
            let ws_events = workspace.clone();

            workspace.update(cx, |ws, cx| {
                ws.engine.set_before_close_hook(move |comp_id| {
                    let forced = force_close_docs
                        .lock()
                        .map(|set| set.contains(comp_id))
                        .unwrap_or(false);
                    if forced {
                        return true;
                    }
                    let dirty = dirty_docs
                        .lock()
                        .map(|set| set.contains(comp_id))
                        .unwrap_or(false);
                    !dirty
                });

                ws.register_component("toolstrip", move |ctx, window, cx| {
                    let s = state_toolstrip.clone();
                    cx.new(|cx| ToolstripPanelView::new(ctx, s, window, cx)).into()
                });
                ws.register_component("canvas", move |ctx, _w, cx| {
                    let comp_id = ctx.component_id.clone();
                    let fallback_title = ctx
                        .workspace
                        .read(cx)
                        .engine
                        .get_component_by_id(&comp_id)
                        .and_then(|n| n.as_component())
                        .map(|c| c.title.clone())
                        .unwrap_or_default();
                    let doc = state_canvas.update(cx, |s, cx| {
                        s.register_or_create_doc(comp_id, fallback_title, cx)
                    });
                    let s = state_canvas.clone();
                    let w = ws_canvas.clone();
                    cx.new(|cx| CanvasPanelView::new(ctx, s, w, doc, cx)).into()
                });
                ws.register_component("colors", move |ctx, window, cx| {
                    let s = state_colors.clone();
                    cx.new(|cx| ColorsPanelView::new(ctx, s, window, cx)).into()
                });
                ws.register_component("layers", move |ctx, window, cx| {
                    let s = state_layers.clone();
                    let w = ws_layers.clone();
                    cx.new(|cx| LayersPanelView::new(ctx, s, w, window, cx)).into()
                });
                ws.register_component("history", move |ctx, _w, cx| {
                    let s = state_history.clone();
                    let w = ws_history.clone();
                    cx.new(|cx| HistoryPanelView::new(ctx, s, w, cx)).into()
                });

                ws.add_event_listener(move |event, _model, cx| match event {
                    LayoutEvent::Active { component_id } | LayoutEvent::Focus { component_id } => {
                        let cid = component_id.clone();
                        let s = state_events.clone();
                        cx.defer(move |cx| {
                            s.update(cx, |state, cx| state.set_active_doc(&cid, cx));
                        });
                    }
                    LayoutEvent::BeforeClose { component_id } => {
                        let cid = component_id.clone();
                        let s = state_events.clone();
                        let w = ws_events.clone();
                        cx.defer(move |cx| {
                            let (should_prompt, win_opt) = {
                                let state = s.read(cx);
                                let is_forced = state
                                    .force_close_docs
                                    .lock()
                                    .map(|set| set.contains(&cid))
                                    .unwrap_or(false);
                                let is_dirty = state
                                    .documents
                                    .get(&cid)
                                    .is_some_and(|d| d.read(cx).is_dirty());
                                (is_dirty && !is_forced, state.main_window)
                            };
                            if should_prompt && let Some(win_handle) = win_opt {
                                prompt_close_dirty_tab(cid, s, w, win_handle, cx);
                            }
                        });
                    }
                    LayoutEvent::Destroy { component_id } => {
                        let cid = component_id.clone();
                        let s = state_events.clone();
                        cx.defer(move |cx| {
                            s.update(cx, |state, cx| state.remove_doc(&cid, cx));
                        });
                    }
                    LayoutEvent::SaveRequested => {
                        let s = state_events.clone();
                        let w = ws_events.clone();
                        cx.defer(move |cx| {
                            save_active_project(s, w, cx);
                        });
                    }
                    _ => {}
                });

                let _ = ws.load_layout(paint_studio_layout(), cx);
                ws.show_toast("TulPaint Studio Ready", ToastKind::Info, cx);
            });

            let bounds = WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(1440.0), px(920.0)),
                cx,
            ));
            let app_state_for_win = app_state.clone();
            let win_task = gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(bounds),
                    titlebar: Some(TitlebarOptions {
                        title: Some("TulPaint — GPUI Paint Studio".into()),
                        ..Default::default()
                    }),
                    focus: true,
                    show: true,
                    ..Default::default()
                },
                cx,
                move |_window, cx| {
                    cx.new(|cx| PaintShell::new(workspace.clone(), app_state.clone(), cx))
                },
            );
            cx.spawn(async move |cx| {
                let (win_handle, _) = win_task.await.expect("Failed to open TulPaint window");
                let _ = app_state_for_win.update(cx, |s, _| {
                    s.main_window = Some(win_handle);
                });
            })
            .detach();

            cx.activate(true);
        });
}
