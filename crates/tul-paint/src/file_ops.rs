use std::fs;
use std::path::{Path, PathBuf};

use gpui_kit::{App, Entity, PathPromptOptions};
use tul_core::{ItemConfig, NodeId, ToastKind};
use tul_gpui::WorkspaceModel;

use crate::export::{export_png, export_svg};
use crate::model::{PaintAppState, PaintDocument, RgbaColor};

pub type SaveCallback = Box<dyn FnOnce(bool, &mut App)>;

fn default_dialog_dir(existing_path: Option<&Path>) -> PathBuf {
    if let Some(dir) = existing_path.and_then(|p| p.parent())
        && dir.exists()
    {
        return dir.to_path_buf();
    }
    std::env::current_dir()
        .or_else(|_| std::env::var("HOME").map(PathBuf::from))
        .unwrap_or_else(|_| PathBuf::from("/"))
}

fn show_toast(
    workspace: &Entity<WorkspaceModel>,
    msg: impl Into<String>,
    kind: ToastKind,
    cx: &mut App,
) {
    let message = msg.into();
    workspace.update(cx, |ws, cx| {
        ws.show_toast(message, kind, cx);
    });
}

pub fn sync_tab_dirty_title(
    comp_id: &NodeId,
    doc_entity: &Entity<PaintDocument>,
    workspace: &Entity<WorkspaceModel>,
    cx: &mut App,
) {
    let (title, dirty) = {
        let doc = doc_entity.read(cx);
        (doc.title.clone(), doc.is_dirty())
    };
    let desired = if dirty {
        format!("{title} •")
    } else {
        title
    };
    let current = workspace
        .read(cx)
        .engine
        .get_component_by_id(comp_id)
        .and_then(|n| n.as_component())
        .map(|c| c.title.clone());
    if current.as_deref() != Some(desired.as_str()) {
        workspace.update(cx, |ws, cx| {
            ws.set_component_title(comp_id, desired, cx);
        });
    }
}

pub fn spawn_new_canvas_tab(
    app_state: &Entity<PaintAppState>,
    workspace: &Entity<WorkspaceModel>,
    size: Option<(f32, f32)>,
    cx: &mut App,
) -> Option<NodeId> {
    let (w, h) = size.unwrap_or((960.0, 640.0));
    spawn_new_canvas_tab_with_bg(app_state, workspace, w, h, RgbaColor::WHITE, cx)
}

pub fn spawn_new_canvas_tab_with_bg(
    app_state: &Entity<PaintAppState>,
    workspace: &Entity<WorkspaceModel>,
    w: f32,
    h: f32,
    background: RgbaColor,
    cx: &mut App,
) -> Option<NodeId> {
    let (title, preferred_id) = app_state.update(cx, |state, _| {
        let title = state.allocate_untitled_title();
        let doc = PaintDocument::new_with_options(title.clone(), w, h, background);
        state.stage_pending_doc(doc);
        (title, state.active_doc_id.clone())
    });

    workspace.update(cx, |ws, cx| {
        let target_stack = ws.find_canvas_target_stack(preferred_id.as_ref(), "canvas");
        ws.add_component(target_stack.as_ref(), ItemConfig::component("canvas", title), cx)
    })
}

pub fn open_project_dialog(
    app_state: Entity<PaintAppState>,
    workspace: Entity<WorkspaceModel>,
    cx: &mut App,
) {
    let rx = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: Some("Open TulPaint Project (.json)".into()),
    });

    cx.spawn(async move |cx| {
        let Ok(Ok(Some(paths))) = rx.await else {
            return;
        };
        let Some(path) = paths.into_iter().next() else {
            return;
        };
        let raw = match fs::read_to_string(&path) {
            Ok(raw) => raw,
            Err(err) => {
                cx.update(|cx| {
                    show_toast(&workspace, format!("Open failed: {err}"), ToastKind::Error, cx);
                });
                return;
            }
        };
        let doc = match PaintDocument::from_project_json(&raw, path.clone()) {
            Ok(doc) => doc,
            Err(err) => {
                cx.update(|cx| {
                    show_toast(
                        &workspace,
                        format!("Invalid project JSON: {err}"),
                        ToastKind::Error,
                        cx,
                    );
                });
                return;
            }
        };
        let tab_title = doc.title.clone();
        cx.update(|cx| {
            let preferred_id = app_state.update(cx, |state, _| {
                state.stage_pending_doc(doc);
                state.active_doc_id.clone()
            });
            workspace.update(cx, |ws, cx| {
                let target_stack = ws.find_canvas_target_stack(preferred_id.as_ref(), "canvas");
                ws.add_component(
                    target_stack.as_ref(),
                    ItemConfig::component("canvas", tab_title.clone()),
                    cx,
                );
            });
            show_toast(&workspace, format!("Opened {}", tab_title), ToastKind::Success, cx);
        });
    })
    .detach();
}

pub fn save_active_project(
    app_state: Entity<PaintAppState>,
    workspace: Entity<WorkspaceModel>,
    cx: &mut App,
) {
    let active = app_state.read(cx).active_doc();
    let Some((comp_id, doc_entity)) = active else {
        show_toast(&workspace, "No active canvas to save", ToastKind::Error, cx);
        return;
    };
    save_doc_with_callback(comp_id, doc_entity, app_state, workspace, None, cx);
}

pub fn save_doc_with_callback(
    comp_id: NodeId,
    doc_entity: Entity<PaintDocument>,
    app_state: Entity<PaintAppState>,
    workspace: Entity<WorkspaceModel>,
    on_complete: Option<SaveCallback>,
    cx: &mut App,
) {
    let (existing_path, json_res) = {
        let doc = doc_entity.read(cx);
        (doc.file_path.clone(), doc.to_project_json())
    };

    if let Some(path) = existing_path {
        match json_res {
            Ok(json_str) => {
                if let Err(err) = fs::write(&path, json_str) {
                    show_toast(&workspace, format!("Save failed: {err}"), ToastKind::Error, cx);
                    if let Some(cb) = on_complete {
                        cb(false, cx);
                    }
                } else {
                    doc_entity.update(cx, |d, cx| {
                        d.mark_saved();
                        cx.notify();
                    });
                    app_state.read(cx).sync_dirty_flag(&comp_id, false);
                    sync_tab_dirty_title(&comp_id, &doc_entity, &workspace, cx);
                    let name = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("project.json");
                    show_toast(&workspace, format!("Saved {}", name), ToastKind::Success, cx);
                    if let Some(cb) = on_complete {
                        cb(true, cx);
                    }
                }
            }
            Err(err) => {
                show_toast(
                    &workspace,
                    format!("Serialize failed: {err}"),
                    ToastKind::Error,
                    cx,
                );
                if let Some(cb) = on_complete {
                    cb(false, cx);
                }
            }
        }
    } else {
        save_doc_as_with_callback(comp_id, doc_entity, app_state, workspace, on_complete, cx);
    }
}

pub fn save_project_as_dialog(
    app_state: Entity<PaintAppState>,
    workspace: Entity<WorkspaceModel>,
    cx: &mut App,
) {
    let Some((comp_id, doc_entity)) = app_state.read(cx).active_doc() else {
        show_toast(&workspace, "No active canvas to save", ToastKind::Error, cx);
        return;
    };
    save_doc_as_with_callback(comp_id, doc_entity, app_state, workspace, None, cx);
}

pub fn save_doc_as_with_callback(
    comp_id: NodeId,
    doc_entity: Entity<PaintDocument>,
    app_state: Entity<PaintAppState>,
    workspace: Entity<WorkspaceModel>,
    on_complete: Option<SaveCallback>,
    cx: &mut App,
) {
    let (dir, suggested) = {
        let doc = doc_entity.read(cx);
        (
            default_dialog_dir(doc.file_path.as_deref()),
            format!("{}.json", doc.suggested_stem()),
        )
    };

    let rx = cx.prompt_for_new_path(&dir, Some(&suggested));
    cx.spawn(async move |cx| {
        let Ok(Ok(Some(mut path))) = rx.await else {
            if let Some(cb) = on_complete {
                cx.update(|cx| cb(false, cx));
            }
            return;
        };
        if path.extension().is_none() {
            path.set_extension("json");
        }
        cx.update(|cx| {
            let json_res = doc_entity.read(cx).to_project_json();
            match json_res {
                Ok(json_str) => {
                    if let Err(err) = fs::write(&path, json_str) {
                        show_toast(&workspace, format!("Save failed: {err}"), ToastKind::Error, cx);
                        if let Some(cb) = on_complete {
                            cb(false, cx);
                        }
                        return;
                    }
                    let filename = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("project.json")
                        .to_string();
                    doc_entity.update(cx, |d, cx| {
                        d.file_path = Some(path.clone());
                        d.title = filename.clone();
                        d.mark_saved();
                        cx.notify();
                    });
                    app_state.read(cx).sync_dirty_flag(&comp_id, false);
                    sync_tab_dirty_title(&comp_id, &doc_entity, &workspace, cx);
                    show_toast(&workspace, format!("Saved {}", filename), ToastKind::Success, cx);
                    if let Some(cb) = on_complete {
                        cb(true, cx);
                    }
                }
                Err(err) => {
                    show_toast(
                        &workspace,
                        format!("Serialize failed: {err}"),
                        ToastKind::Error,
                        cx,
                    );
                    if let Some(cb) = on_complete {
                        cb(false, cx);
                    }
                }
            }
        });
    })
    .detach();
}

pub fn export_png_dialog(
    app_state: Entity<PaintAppState>,
    workspace: Entity<WorkspaceModel>,
    cx: &mut App,
) {
    let Some((_, doc_entity)) = app_state.read(cx).active_doc() else {
        show_toast(&workspace, "No active canvas to export", ToastKind::Error, cx);
        return;
    };

    let (dir, suggested) = {
        let doc = doc_entity.read(cx);
        (
            default_dialog_dir(doc.file_path.as_deref()),
            format!("{}.png", doc.suggested_stem()),
        )
    };

    let rx = cx.prompt_for_new_path(&dir, Some(&suggested));
    cx.spawn(async move |cx| {
        let Ok(Ok(Some(mut path))) = rx.await else {
            return;
        };
        if path.extension().is_none() {
            path.set_extension("png");
        }
        cx.update(|cx| {
            let path_str = path.to_string_lossy().to_string();
            let res = export_png(doc_entity.read(cx), &path_str, cx);
            match res {
                Ok(()) => {
                    let name = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("export.png");
                    show_toast(&workspace, format!("Exported {}", name), ToastKind::Success, cx);
                }
                Err(err) => show_toast(&workspace, err, ToastKind::Error, cx),
            }
        });
    })
    .detach();
}

pub fn export_svg_dialog(
    app_state: Entity<PaintAppState>,
    workspace: Entity<WorkspaceModel>,
    cx: &mut App,
) {
    let Some((_, doc_entity)) = app_state.read(cx).active_doc() else {
        show_toast(&workspace, "No active canvas to export", ToastKind::Error, cx);
        return;
    };

    let (dir, suggested) = {
        let doc = doc_entity.read(cx);
        (
            default_dialog_dir(doc.file_path.as_deref()),
            format!("{}.svg", doc.suggested_stem()),
        )
    };

    let rx = cx.prompt_for_new_path(&dir, Some(&suggested));
    cx.spawn(async move |cx| {
        let Ok(Ok(Some(mut path))) = rx.await else {
            return;
        };
        if path.extension().is_none() {
            path.set_extension("svg");
        }
        cx.update(|cx| {
            let svg = export_svg(doc_entity.read(cx));
            if let Err(err) = fs::write(&path, svg) {
                show_toast(&workspace, format!("Export failed: {err}"), ToastKind::Error, cx);
            } else {
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("export.svg");
                show_toast(&workspace, format!("Exported {}", name), ToastKind::Success, cx);
            }
        });
    })
    .detach();
}
