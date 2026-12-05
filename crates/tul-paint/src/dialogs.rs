use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dialog::{DialogClose, DialogFooter};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::{Icon, Sizable as _, WindowExt as _};
use gpui_kit::{
    div, px, AnyWindowHandle, App, AppContext, CursorStyle, Entity, Focusable, ParentElement,
    SharedString, Styled, Window,
};
use tul_core::NodeId;
use tul_gpui::WorkspaceModel;

use crate::file_ops::{save_doc_with_callback, spawn_new_canvas_tab_with_bg};
use crate::model::{PaintAppState, RgbaColor};

const NEW_CANVAS_PRESETS: [(&str, u32, u32); 5] = [
    ("960×640", 960, 640),
    ("1080×1080", 1080, 1080),
    ("1280×720", 1280, 720),
    ("1920×1080", 1920, 1080),
    ("A4 150dpi", 1240, 1754),
];

pub const PAPER_OPTIONS: [(&str, RgbaColor); 4] = [
    ("White", RgbaColor::new(1.0, 1.0, 1.0, 1.0)),
    ("Cream", RgbaColor::new(0.98, 0.96, 0.90, 1.0)),
    ("Slate", RgbaColor::new(0.12, 0.14, 0.18, 1.0)),
    ("Black", RgbaColor::new(0.05, 0.05, 0.06, 1.0)),
];

pub fn open_new_canvas_dialog(
    app_state: Entity<PaintAppState>,
    workspace: Entity<WorkspaceModel>,
    window: &mut Window,
    cx: &mut App,
) {
    if window.has_active_dialog(cx) {
        return;
    }

    let width_input = cx.new(|cx| InputState::new(window, cx).default_value("960"));
    let height_input = cx.new(|cx| InputState::new(window, cx).default_value("640"));
    let paper_bg = Rc::new(Cell::new(RgbaColor::WHITE));
    let validation_err: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    let initial_focus = Rc::new(Cell::new(true));

    let try_create = {
        let width_input = width_input.clone();
        let height_input = height_input.clone();
        let paper_bg = paper_bg.clone();
        let validation_err = validation_err.clone();
        let app_state = app_state.clone();
        let workspace = workspace.clone();
        Rc::new(move |window: &mut Window, cx: &mut App| -> bool {
            let w_raw = width_input.read(cx).value().trim().to_string();
            let h_raw = height_input.read(cx).value().trim().to_string();
            let Ok(w) = w_raw.parse::<f32>() else {
                *validation_err.borrow_mut() = Some("Width must be a number (64–8192 px)".into());
                window.refresh();
                return false;
            };
            let Ok(h) = h_raw.parse::<f32>() else {
                *validation_err.borrow_mut() = Some("Height must be a number (64–8192 px)".into());
                window.refresh();
                return false;
            };
            if !(64.0..=8192.0).contains(&w) || !(64.0..=8192.0).contains(&h) {
                *validation_err.borrow_mut() =
                    Some("Dimensions must be between 64 and 8192 px".into());
                window.refresh();
                return false;
            }
            *validation_err.borrow_mut() = None;
            spawn_new_canvas_tab_with_bg(&app_state, &workspace, w, h, paper_bg.get(), cx);
            true
        })
    };

    let try_create_ok = try_create.clone();
    window.open_dialog(cx, move |dialog, window, cx| {
        if initial_focus.replace(false) {
            let fh = width_input.read(cx).focus_handle(cx);
            window.focus(&fh, cx);
        }

        let theme = workspace.read(cx).theme();
        let err_msg = validation_err.borrow().clone();
        let w_input_view = width_input.clone();
        let h_input_view = height_input.clone();
        let err_clr_presets = validation_err.clone();
        let paper_bg_content = paper_bg.clone();
        let border_color = theme.border;
        let create_click = try_create.clone();
        let create_enter = try_create_ok.clone();

        dialog
            .title("New Canvas")
            .centered()
            .w(px(420.0))
            .on_ok(move |_, window, cx| create_enter(window, cx))
            .content(move |content, _, _| {
                let mut presets = div().flex().flex_row().flex_wrap().gap(px(6.0));
                for (idx, &(label, pw, ph)) in NEW_CANVAS_PRESETS.iter().enumerate() {
                    let w_in = w_input_view.clone();
                    let h_in = h_input_view.clone();
                    let err_clr = err_clr_presets.clone();
                    presets = presets.child(
                        Button::new(SharedString::from(format!("dlg-preset-{}", idx)))
                            .outline()
                            .xsmall()
                            .label(label)
                            .on_click(move |_, window, cx| {
                                w_in.update(cx, |s, cx| s.set_value(pw.to_string(), window, cx));
                                h_in.update(cx, |s, cx| s.set_value(ph.to_string(), window, cx));
                                *err_clr.borrow_mut() = None;
                            }),
                    );
                }

                let selected_bg = paper_bg_content.get();
                let mut paper_row = div().flex().flex_row().items_center().gap(px(8.0));
                for (idx, &(label, color)) in PAPER_OPTIONS.iter().enumerate() {
                    let is_selected = selected_bg == color;
                    let bg_cell = paper_bg_content.clone();
                    let btn = Button::new(SharedString::from(format!("dlg-paper-{}", idx)));
                    let btn = if is_selected {
                        btn.primary()
                    } else {
                        btn.outline()
                    };
                    paper_row = paper_row.child(
                        btn.xsmall()
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(5.0))
                                    .child(
                                        div()
                                            .w(px(10.0))
                                            .h(px(10.0))
                                            .rounded(px(5.0))
                                            .bg(color.to_hsla())
                                            .border_1()
                                            .border_color(border_color),
                                    )
                                    .child(label),
                            )
                            .on_click(move |_, window, _cx| {
                                bg_cell.set(color);
                                window.refresh();
                            }),
                    );
                }

                let mut body = div()
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(Label::new("Presets").text_xs())
                            .child(presets),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap(px(4.0))
                                    .child(Label::new("Width (px)").text_xs())
                                    .child(Input::new(&w_input_view).small()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap(px(4.0))
                                    .child(Label::new("Height (px)").text_xs())
                                    .child(Input::new(&h_input_view).small()),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(Label::new("Paper Background").text_xs())
                            .child(paper_row),
                    );
                if let Some(err) = err_msg.clone() {
                    body = body.child(
                        div()
                            .text_size(px(11.5))
                            .text_color(gpui_kit::rgb(0xef4444))
                            .child(err),
                    );
                }
                content.child(body)
            })
            .footer(
                DialogFooter::new()
                    .child(
                        DialogClose::new().trigger(|btn| btn.outline().label("Cancel")),
                    )
                    .child(
                        Button::new("dlg-create-canvas")
                            .primary()
                            .label("Create")
                            .on_click(move |_, window, cx| {
                                if create_click(window, cx) {
                                    window.close_dialog(cx);
                                }
                            }),
                    ),
            )
    });
}

type ResolveCallback = Rc<RefCell<Option<Box<dyn FnOnce(bool, &mut App)>>>>;

pub fn open_unsaved_changes_dialog(
    comp_id: NodeId,
    doc_title: String,
    app_state: Entity<PaintAppState>,
    workspace: Entity<WorkspaceModel>,
    on_resolved: impl FnOnce(bool, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    if window.has_active_dialog(cx) {
        return;
    }

    let resolved: ResolveCallback = Rc::new(RefCell::new(Some(Box::new(on_resolved))));

    let resolved_cancel = resolved.clone();
    let resolved_close = resolved.clone();
    let resolved_dont_save = resolved.clone();
    let resolved_save = resolved.clone();

    let comp_dont_save = comp_id.clone();
    let app_dont_save = app_state.clone();
    let ws_dont_save = workspace.clone();

    let comp_save = comp_id.clone();
    let app_save = app_state.clone();
    let ws_save = workspace.clone();

    let title_text = format!("Save changes to \"{}\"?", doc_title);

    window.open_dialog(cx, move |dialog, _, _| {
        let rc_cancel = resolved_cancel.clone();
        let rc_close = resolved_close.clone();
        let rc_dont_save = resolved_dont_save.clone();
        let rc_save = resolved_save.clone();

        let cid_ds = comp_dont_save.clone();
        let as_ds = app_dont_save.clone();
        let ws_ds = ws_dont_save.clone();

        let cid_sv = comp_save.clone();
        let as_sv = app_save.clone();
        let ws_sv = ws_save.clone();
        let msg = title_text.clone();

        dialog
            .title("Unsaved Changes")
            .centered()
            .w(px(400.0))
            .on_cancel(move |_, _, cx| {
                if let Some(cb) = rc_cancel.borrow_mut().take() {
                    cb(false, cx);
                }
                true
            })
            .on_close(move |_, _, cx| {
                if let Some(cb) = rc_close.borrow_mut().take() {
                    cb(false, cx);
                }
            })
            .content(move |content, _, _| {
                content.child(
                    div()
                        .flex()
                        .flex_row()
                        .items_start()
                        .gap(px(10.0))
                        .child(
                            Icon::new(IconName::TriangleAlert)
                                .small()
                                .text_color(gpui_kit::rgb(0xf59e0b)),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .child(Label::new(msg.clone()).text_sm())
                                .child(
                                    Label::new("Your changes will be lost if you don't save them.")
                                        .text_xs(),
                                ),
                        ),
                )
            })
            .footer(
                DialogFooter::new()
                    .child(
                        Button::new("unsaved-dont-save")
                            .danger()
                            .outline()
                            .label("Don't Save")
                            .cursor(CursorStyle::PointingHand)
                            .on_click(move |_, window, cx| {
                                if let Ok(mut set) = as_ds.read(cx).force_close_docs.lock() {
                                    set.insert(cid_ds.clone());
                                }
                                window.close_dialog(cx);
                                ws_ds.update(cx, |ws, cx| {
                                    ws.close_component(&cid_ds, cx);
                                });
                                if let Some(cb) = rc_dont_save.borrow_mut().take() {
                                    cb(true, cx);
                                }
                            }),
                    )
                    .child(div().flex_1())
                    .child(
                        DialogClose::new().trigger(|btn| btn.outline().label("Cancel")),
                    )
                    .child(
                        Button::new("unsaved-save")
                            .primary()
                            .label("Save")
                            .on_click(move |_, window, cx| {
                                window.close_dialog(cx);
                                let doc_opt = as_sv.read(cx).documents.get(&cid_sv).cloned();
                                let Some(doc_entity) = doc_opt else {
                                    if let Some(cb) = rc_save.borrow_mut().take() {
                                        cb(false, cx);
                                    }
                                    return;
                                };
                                let cb_slot = rc_save.borrow_mut().take();
                                let cid_after = cid_sv.clone();
                                let as_after = as_sv.clone();
                                let ws_after = ws_sv.clone();
                                save_doc_with_callback(
                                    cid_sv.clone(),
                                    doc_entity,
                                    as_sv.clone(),
                                    ws_sv.clone(),
                                    Some(Box::new(move |saved, cx| {
                                        if saved {
                                            if let Ok(mut set) =
                                                as_after.read(cx).force_close_docs.lock()
                                            {
                                                set.insert(cid_after.clone());
                                            }
                                            ws_after.update(cx, |ws, cx| {
                                                ws.close_component(&cid_after, cx);
                                            });
                                        }
                                        if let Some(cb) = cb_slot {
                                            cb(saved, cx);
                                        }
                                    })),
                                    cx,
                                );
                            }),
                    ),
            )
    });
}

pub fn prompt_close_dirty_tab(
    comp_id: NodeId,
    app_state: Entity<PaintAppState>,
    workspace: Entity<WorkspaceModel>,
    window_handle: AnyWindowHandle,
    cx: &mut App,
) {
    let doc_title = {
        let state = app_state.read(cx);
        let Some(doc) = state.documents.get(&comp_id) else {
            return;
        };
        if !doc.read(cx).is_dirty() {
            return;
        }
        doc.read(cx).title.clone()
    };

    let _ = window_handle.update(cx, |_, window, cx| {
        open_unsaved_changes_dialog(
            comp_id,
            doc_title,
            app_state,
            workspace,
            |_, _| {},
            window,
            cx,
        );
    });
}

pub fn request_quit_with_dirty_check(
    app_state: Entity<PaintAppState>,
    workspace: Entity<WorkspaceModel>,
    window: &mut Window,
    cx: &mut App,
) {
    let mut dirty_list: Vec<(NodeId, String)> = app_state
        .read(cx)
        .documents
        .iter()
        .filter_map(|(id, doc)| {
            let d = doc.read(cx);
            d.is_dirty().then(|| (id.clone(), d.title.clone()))
        })
        .collect();
    dirty_list.sort_by(|a, b| a.1.cmp(&b.1));

    let Some((comp_id, doc_title)) = dirty_list.into_iter().next() else {
        cx.quit();
        return;
    };

    let win_handle = window.window_handle();
    let as_next = app_state.clone();
    let ws_next = workspace.clone();
    open_unsaved_changes_dialog(
        comp_id,
        doc_title,
        app_state,
        workspace,
        move |proceed, cx| {
            if proceed {
                let _ = win_handle.update(cx, |_, window, cx| {
                    request_quit_with_dirty_check(as_next, ws_next, window, cx);
                });
            }
        },
        window,
        cx,
    );
}
