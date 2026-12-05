use gpui_kit::{actions, App, Entity, KeyBinding, Menu, MenuItem, SystemMenuType};
use tul_gpui::{ThemeId, WorkspaceModel};

use crate::dialogs::{open_new_canvas_dialog, request_quit_with_dirty_check, PAPER_OPTIONS};
use crate::file_ops::{
    export_png_dialog, export_svg_dialog, open_project_dialog, save_active_project,
    save_project_as_dialog, spawn_new_canvas_tab,
};
use crate::layout::paint_studio_layout;
use crate::model::{PaintAppState, RgbaColor, ToolKind};
use crate::sync_kit_theme;

actions!(
    tul_paint,
    [
        QuitApp,
        NewCanvasDialog,
        NewCanvasTab,
        NewSquareCanvas,
        NewHdCanvas,
        OpenProject,
        SaveProject,
        SaveProjectAs,
        ExportPng,
        ExportSvg,
        CloseCanvasTab,
        UndoEdit,
        RedoEdit,
        SwapColors,
        ResetColors,
        ClearActiveLayer,
        PaperWhite,
        PaperCream,
        PaperSlate,
        PaperBlack,
        AddLayer,
        DuplicateLayer,
        DeleteLayer,
        ZoomIn,
        ZoomOut,
        ZoomReset,
        ZoomFit,
        ToggleGrid,
        ResetStudioLayout,
        SetThemeOrbit,
        SetThemeExecutive,
        SetThemeNordic,
        SetThemeCyber,
        SetThemeLight,
        SetThemeRetro,
        SelectBrush,
        SelectPencil,
        SelectEraser,
        SelectLine,
        SelectRect,
        SelectEllipse,
        SelectFill,
        SelectEyedropper,
        BrushSmaller,
        BrushLarger,
    ]
);

pub fn register_paint_keybindings_and_menus(cx: &mut App) {
    let tool_ctx = Some("TulPaint && !Input");
    cx.bind_keys([
        KeyBinding::new("cmd-q", QuitApp, None),
        KeyBinding::new("cmd-n", NewCanvasDialog, None),
        KeyBinding::new("ctrl-n", NewCanvasDialog, None),
        KeyBinding::new("cmd-alt-n", NewCanvasTab, None),
        KeyBinding::new("ctrl-alt-n", NewCanvasTab, None),
        KeyBinding::new("cmd-o", OpenProject, None),
        KeyBinding::new("ctrl-o", OpenProject, None),
        KeyBinding::new("cmd-s", SaveProject, None),
        KeyBinding::new("ctrl-s", SaveProject, None),
        KeyBinding::new("cmd-shift-s", SaveProjectAs, None),
        KeyBinding::new("ctrl-shift-s", SaveProjectAs, None),
        KeyBinding::new("cmd-e", ExportPng, None),
        KeyBinding::new("cmd-shift-e", ExportSvg, None),
        KeyBinding::new("cmd-w", CloseCanvasTab, None),
        KeyBinding::new("ctrl-w", CloseCanvasTab, None),
        KeyBinding::new("cmd-z", UndoEdit, None),
        KeyBinding::new("ctrl-z", UndoEdit, None),
        KeyBinding::new("cmd-shift-z", RedoEdit, None),
        KeyBinding::new("ctrl-shift-z", RedoEdit, None),
        KeyBinding::new("cmd-y", RedoEdit, None),
        KeyBinding::new("cmd-shift-n", AddLayer, None),
        KeyBinding::new("cmd-j", DuplicateLayer, None),
        KeyBinding::new("cmd-shift-backspace", DeleteLayer, None),
        KeyBinding::new("cmd-=", ZoomIn, None),
        KeyBinding::new("cmd-+", ZoomIn, None),
        KeyBinding::new("cmd--", ZoomOut, None),
        KeyBinding::new("cmd-1", ZoomReset, None),
        KeyBinding::new("cmd-0", ZoomFit, None),
        KeyBinding::new("cmd-'", ToggleGrid, None),
        KeyBinding::new("b", SelectBrush, tool_ctx),
        KeyBinding::new("p", SelectPencil, tool_ctx),
        KeyBinding::new("e", SelectEraser, tool_ctx),
        KeyBinding::new("l", SelectLine, tool_ctx),
        KeyBinding::new("r", SelectRect, tool_ctx),
        KeyBinding::new("o", SelectEllipse, tool_ctx),
        KeyBinding::new("g", SelectFill, tool_ctx),
        KeyBinding::new("i", SelectEyedropper, tool_ctx),
        KeyBinding::new("x", SwapColors, tool_ctx),
        KeyBinding::new("d", ResetColors, tool_ctx),
        KeyBinding::new("[", BrushSmaller, tool_ctx),
        KeyBinding::new("]", BrushLarger, tool_ctx),
        KeyBinding::new("0", ZoomFit, tool_ctx),
    ]);

    cx.set_menus(vec![
        Menu::new("TulPaint").items([
            MenuItem::os_submenu("Services", SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action("Quit TulPaint", QuitApp),
        ]),
        Menu::new("File").items([
            MenuItem::action("New Canvas…", NewCanvasDialog),
            MenuItem::submenu(Menu::new("Quick New Size").items([
                MenuItem::action("Standard (960 × 640)", NewCanvasTab),
                MenuItem::action("Square (1080 × 1080)", NewSquareCanvas),
                MenuItem::action("HD Widescreen (1280 × 720)", NewHdCanvas),
            ])),
            MenuItem::action("Open…", OpenProject),
            MenuItem::separator(),
            MenuItem::action("Save", SaveProject),
            MenuItem::action("Save As…", SaveProjectAs),
            MenuItem::separator(),
            MenuItem::action("Export PNG…", ExportPng),
            MenuItem::action("Export SVG…", ExportSvg),
            MenuItem::separator(),
            MenuItem::action("Close Canvas Tab", CloseCanvasTab),
        ]),
        Menu::new("Edit").items([
            MenuItem::action("Undo", UndoEdit),
            MenuItem::action("Redo", RedoEdit),
            MenuItem::separator(),
            MenuItem::action("Swap FG / BG Colors", SwapColors),
            MenuItem::action("Reset Default Colors", ResetColors),
            MenuItem::action("Clear Active Layer", ClearActiveLayer),
        ]),
        Menu::new("Image").items([
            MenuItem::submenu(Menu::new("Paper Color").items([
                MenuItem::action("White", PaperWhite),
                MenuItem::action("Cream", PaperCream),
                MenuItem::action("Slate", PaperSlate),
                MenuItem::action("Black", PaperBlack),
            ])),
        ]),
        Menu::new("Layer").items([
            MenuItem::action("New Layer", AddLayer),
            MenuItem::action("Duplicate Active Layer", DuplicateLayer),
            MenuItem::action("Delete Active Layer", DeleteLayer),
        ]),
        Menu::new("View").items([
            MenuItem::action("Zoom In", ZoomIn),
            MenuItem::action("Zoom Out", ZoomOut),
            MenuItem::action("Actual Size (100%)", ZoomReset),
            MenuItem::action("Zoom to Fit", ZoomFit),
            MenuItem::separator(),
            MenuItem::action("Toggle Grid", ToggleGrid),
            MenuItem::separator(),
            MenuItem::submenu(Menu::new("Theme").items([
                MenuItem::action(ThemeId::Orbit.display_name(), SetThemeOrbit),
                MenuItem::action(ThemeId::Executive.display_name(), SetThemeExecutive),
                MenuItem::action(ThemeId::Nordic.display_name(), SetThemeNordic),
                MenuItem::action(ThemeId::Cyber.display_name(), SetThemeCyber),
                MenuItem::action(ThemeId::Light.display_name(), SetThemeLight),
                MenuItem::action(ThemeId::Retro.display_name(), SetThemeRetro),
            ])),
            MenuItem::separator(),
            MenuItem::action("Reset Studio Layout", ResetStudioLayout),
        ]),
    ]);
}

fn set_paper(app_state: &Entity<PaintAppState>, bg: RgbaColor, cx: &mut App) {
    if let Some((_, doc)) = app_state.read(cx).active_doc() {
        doc.update(cx, |d, cx| {
            d.set_background(bg);
            cx.notify();
        });
    }
}

fn apply_theme(workspace: &Entity<WorkspaceModel>, theme_id: ThemeId, cx: &mut App) {
    workspace.update(cx, |ws, cx| {
        ws.set_theme(theme_id, cx);
    });
    sync_kit_theme(theme_id, cx);
}

pub fn register_menu_action_handlers(
    app_state: Entity<PaintAppState>,
    workspace: Entity<WorkspaceModel>,
    cx: &mut App,
) {
    let s = app_state.clone();
    let w = workspace.clone();
    cx.on_action(move |_: &QuitApp, cx| {
        if let Some(win_handle) = s.read(cx).main_window {
            let s_inner = s.clone();
            let w_inner = w.clone();
            cx.defer(move |cx| {
                let _ = win_handle.update(cx, |_, window, cx| {
                    request_quit_with_dirty_check(s_inner, w_inner, window, cx);
                });
            });
        } else {
            cx.quit();
        }
    });

    let s = app_state.clone();
    let w = workspace.clone();
    cx.on_action(move |_: &NewCanvasDialog, cx| {
        if let Some(win_handle) = s.read(cx).main_window {
            let s_inner = s.clone();
            let w_inner = w.clone();
            cx.defer(move |cx| {
                let _ = win_handle.update(cx, |_, window, cx| {
                    open_new_canvas_dialog(s_inner, w_inner, window, cx);
                });
            });
        } else {
            spawn_new_canvas_tab(&s, &w, None, cx);
        }
    });

    let s = app_state.clone();
    let w = workspace.clone();
    cx.on_action(move |_: &NewCanvasTab, cx| {
        spawn_new_canvas_tab(&s, &w, None, cx);
    });

    let s = app_state.clone();
    let w = workspace.clone();
    cx.on_action(move |_: &NewSquareCanvas, cx| {
        spawn_new_canvas_tab(&s, &w, Some((1080.0, 1080.0)), cx);
    });

    let s = app_state.clone();
    let w = workspace.clone();
    cx.on_action(move |_: &NewHdCanvas, cx| {
        spawn_new_canvas_tab(&s, &w, Some((1280.0, 720.0)), cx);
    });

    let s = app_state.clone();
    let w = workspace.clone();
    cx.on_action(move |_: &OpenProject, cx| {
        open_project_dialog(s.clone(), w.clone(), cx);
    });

    let s = app_state.clone();
    let w = workspace.clone();
    cx.on_action(move |_: &SaveProject, cx| {
        save_active_project(s.clone(), w.clone(), cx);
    });

    let s = app_state.clone();
    let w = workspace.clone();
    cx.on_action(move |_: &SaveProjectAs, cx| {
        save_project_as_dialog(s.clone(), w.clone(), cx);
    });

    let s = app_state.clone();
    let w = workspace.clone();
    cx.on_action(move |_: &ExportPng, cx| {
        export_png_dialog(s.clone(), w.clone(), cx);
    });

    let s = app_state.clone();
    let w = workspace.clone();
    cx.on_action(move |_: &ExportSvg, cx| {
        export_svg_dialog(s.clone(), w.clone(), cx);
    });

    let s = app_state.clone();
    let w = workspace.clone();
    cx.on_action(move |_: &CloseCanvasTab, cx| {
        if let Some((comp_id, _)) = s.read(cx).active_doc() {
            w.update(cx, |ws, cx| ws.close_component(&comp_id, cx));
        }
    });

    let s = app_state.clone();
    cx.on_action(move |_: &UndoEdit, cx| {
        if let Some((_, doc)) = s.read(cx).active_doc() {
            doc.update(cx, |d, cx| {
                d.undo_and_notify(cx);
            });
        }
    });

    let s = app_state.clone();
    cx.on_action(move |_: &RedoEdit, cx| {
        if let Some((_, doc)) = s.read(cx).active_doc() {
            doc.update(cx, |d, cx| {
                d.redo_and_notify(cx);
            });
        }
    });

    let s = app_state.clone();
    cx.on_action(move |_: &SwapColors, cx| {
        s.update(cx, |state, cx| {
            state.tools.swap_colors();
            cx.notify();
        });
    });

    let s = app_state.clone();
    cx.on_action(move |_: &ResetColors, cx| {
        s.update(cx, |state, cx| {
            state.tools.reset_colors();
            cx.notify();
        });
    });

    let s = app_state.clone();
    cx.on_action(move |_: &ClearActiveLayer, cx| {
        if let Some((_, doc)) = s.read(cx).active_doc() {
            doc.update(cx, |d, cx| {
                d.clear_active_layer();
                cx.notify();
            });
        }
    });

    let s = app_state.clone();
    cx.on_action(move |_: &PaperWhite, cx| set_paper(&s, PAPER_OPTIONS[0].1, cx));
    let s = app_state.clone();
    cx.on_action(move |_: &PaperCream, cx| set_paper(&s, PAPER_OPTIONS[1].1, cx));
    let s = app_state.clone();
    cx.on_action(move |_: &PaperSlate, cx| set_paper(&s, PAPER_OPTIONS[2].1, cx));
    let s = app_state.clone();
    cx.on_action(move |_: &PaperBlack, cx| set_paper(&s, PAPER_OPTIONS[3].1, cx));

    let s = app_state.clone();
    cx.on_action(move |_: &AddLayer, cx| {
        if let Some((_, doc)) = s.read(cx).active_doc() {
            doc.update(cx, |d, cx| {
                d.add_layer();
                cx.notify();
            });
        }
    });

    let s = app_state.clone();
    cx.on_action(move |_: &DuplicateLayer, cx| {
        if let Some((_, doc)) = s.read(cx).active_doc() {
            doc.update(cx, |d, cx| {
                let idx = d.active_layer_idx;
                d.duplicate_layer(idx);
                cx.notify();
            });
        }
    });

    let s = app_state.clone();
    cx.on_action(move |_: &DeleteLayer, cx| {
        if let Some((_, doc)) = s.read(cx).active_doc() {
            doc.update(cx, |d, cx| {
                let idx = d.active_layer_idx;
                if d.delete_layer(idx) {
                    cx.notify();
                }
            });
        }
    });

    let s = app_state.clone();
    cx.on_action(move |_: &ZoomIn, cx| {
        if let Some((_, doc)) = s.read(cx).active_doc() {
            doc.update(cx, |d, cx| {
                let next = d.zoom_step(1);
                d.set_zoom(next);
                cx.notify();
            });
        }
    });

    let s = app_state.clone();
    cx.on_action(move |_: &ZoomOut, cx| {
        if let Some((_, doc)) = s.read(cx).active_doc() {
            doc.update(cx, |d, cx| {
                let next = d.zoom_step(-1);
                d.set_zoom(next);
                cx.notify();
            });
        }
    });

    let s = app_state.clone();
    cx.on_action(move |_: &ZoomReset, cx| {
        if let Some((_, doc)) = s.read(cx).active_doc() {
            doc.update(cx, |d, cx| {
                d.set_zoom(1.0);
                d.pan = (0.0, 0.0);
                cx.notify();
            });
        }
    });

    let s = app_state.clone();
    cx.on_action(move |_: &ZoomFit, cx| {
        if let Some((_, doc)) = s.read(cx).active_doc() {
            doc.update(cx, |d, cx| {
                d.needs_auto_fit = true;
                cx.notify();
            });
        }
    });

    let s = app_state.clone();
    cx.on_action(move |_: &ToggleGrid, cx| {
        if let Some((_, doc)) = s.read(cx).active_doc() {
            doc.update(cx, |d, cx| {
                d.show_grid = !d.show_grid;
                cx.notify();
            });
        }
    });

    let w = workspace.clone();
    cx.on_action(move |_: &ResetStudioLayout, cx| {
        w.update(cx, |ws, cx| {
            let _ = ws.load_layout(paint_studio_layout(), cx);
        });
    });

    let w = workspace.clone();
    cx.on_action(move |_: &SetThemeOrbit, cx| apply_theme(&w, ThemeId::Orbit, cx));
    let w = workspace.clone();
    cx.on_action(move |_: &SetThemeExecutive, cx| apply_theme(&w, ThemeId::Executive, cx));
    let w = workspace.clone();
    cx.on_action(move |_: &SetThemeNordic, cx| apply_theme(&w, ThemeId::Nordic, cx));
    let w = workspace.clone();
    cx.on_action(move |_: &SetThemeCyber, cx| apply_theme(&w, ThemeId::Cyber, cx));
    let w = workspace.clone();
    cx.on_action(move |_: &SetThemeLight, cx| apply_theme(&w, ThemeId::Light, cx));
    let w = workspace;
    cx.on_action(move |_: &SetThemeRetro, cx| apply_theme(&w, ThemeId::Retro, cx));

    fn register_tool(tool: ToolKind, app: &Entity<PaintAppState>, cx: &mut App) {
        let s = app.clone();
        match tool {
            ToolKind::Brush => cx.on_action(move |_: &SelectBrush, cx| {
                s.update(cx, |st, cx| st.set_tool(ToolKind::Brush, cx));
            }),
            ToolKind::Pencil => cx.on_action(move |_: &SelectPencil, cx| {
                s.update(cx, |st, cx| st.set_tool(ToolKind::Pencil, cx));
            }),
            ToolKind::Eraser => cx.on_action(move |_: &SelectEraser, cx| {
                s.update(cx, |st, cx| st.set_tool(ToolKind::Eraser, cx));
            }),
            ToolKind::Line => cx.on_action(move |_: &SelectLine, cx| {
                s.update(cx, |st, cx| st.set_tool(ToolKind::Line, cx));
            }),
            ToolKind::Rect => cx.on_action(move |_: &SelectRect, cx| {
                s.update(cx, |st, cx| st.set_tool(ToolKind::Rect, cx));
            }),
            ToolKind::Ellipse => cx.on_action(move |_: &SelectEllipse, cx| {
                s.update(cx, |st, cx| st.set_tool(ToolKind::Ellipse, cx));
            }),
            ToolKind::FillBucket => cx.on_action(move |_: &SelectFill, cx| {
                s.update(cx, |st, cx| st.set_tool(ToolKind::FillBucket, cx));
            }),
            ToolKind::Eyedropper => cx.on_action(move |_: &SelectEyedropper, cx| {
                s.update(cx, |st, cx| st.set_tool(ToolKind::Eyedropper, cx));
            }),
        };
    }
    for tool in ToolKind::ALL {
        register_tool(tool, &app_state, cx);
    }

    let s = app_state.clone();
    cx.on_action(move |_: &BrushSmaller, cx| {
        s.update(cx, |st, cx| {
            st.tools.step_brush_size(-2.0);
            cx.notify();
        });
    });

    let s = app_state;
    cx.on_action(move |_: &BrushLarger, cx| {
        s.update(cx, |st, cx| {
            st.tools.step_brush_size(2.0);
            cx.notify();
        });
    });
}
