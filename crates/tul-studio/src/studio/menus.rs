use std::collections::BTreeMap;

use gpui_kit::component::input::{
    Copy, Cut, GoToDefinition, Paste, Redo, SelectAll, ShowCompletions, Undo,
};
use gpui_kit::{App, Entity, Menu, MenuItem, OsAction, SharedString, SystemMenuType};
use tul_core::TabPosition;
use tul_gpui::{ThemeId, WorkspaceModel};
use tul_plugin_abi::MenuContribution;

use crate::protocol::AgentMode;
pub use crate::studio::commands::{
    apply_studio_keybindings_and_menus, apply_studio_keybindings_and_menus_with_context,
    CaptureSnapshot, CloseActiveTab, CloseAllTabs, CloseCurrentWindow, CycleTheme,
    DebugActiveContext, DebugClearAllBreakpoints, DebugPause, DebugResume, DebugStart,
    DebugStepInto, DebugStepOut, DebugStepOver, DebugStop, DebugToggleMuteBreakpoints,
    DebugToggleStopOnEntry, EditRunConfigs, EditorZoomIn, EditorZoomOut, EditorZoomReset,
    ExportPerfJson, ExportPerfMarkdown, FindInWorkspace, FindReferences, FocusCodegenPanel,
    FocusConsolePanel, FocusDebuggerPanel, FocusInspectorPanel, FocusLauncherPanel,
    FocusLocalHistoryPanel, FocusPerfPanel, FocusPluginPanel, FocusPreviewPanel,
    FocusProjectFilesPanel, FocusReferencesPanel,
    FocusScriptEditorPanel, FocusSearchReplacePanel, FocusStateInspectorPanel, FocusTerminalPanel,
    FocusTracePanel, FocusWelcomePanel, FoldAllEditor, FormatDocument, GoToLine, LaunchSandbox,
    LaunchWithDebugger, MergeAllProjectWindows, NewFile, NewTerminalShell, NextProjectTab,
    OpenCommandPalette, OpenFindInFile,
    OpenPluginManager, OpenProjectFolder, OpenRecentFile, OpenRecentProject, OpenReplaceInFile,
    OpenSettings, OpenSuiteFolder, PopoutActiveStack, PrevProjectTab, QuitApp, ReloadAllPlugins, ReloadSuiteFolder,
    RenameSymbol, ReopenClosedTab, ReplaceInWorkspace, ResetWorkspaceLayout, RestartSandbox,
    RevealActiveFileInFinder, RevertActiveFile, RunActiveConfig, RunActiveScript,
    RunAllSuiteScripts, RunPerfBenchmark, SaveActiveFile, SaveAllFiles, SelectTargetApp,
    SetThemeCyber, SetThemeExecutive, SetThemeLight, SetThemeNordic, SetThemeOrbit, SetThemeRetro,
    ShowCodeActions, ShowKeyboardShortcuts, ShowLocalHistory, ShowWorkspaceDiagnostics, StopActiveProcess,
    StopSandbox, ToggleBottomDock, ToggleDocumentOutline, ToggleEditorSoftWrap, ToggleLeftDock,
    ToggleLineComment, DuplicateLineOrSelection, ToggleLivePreview, ToggleLiveProfiling, ToggleMarkdownPreview,
    ToggleMarkdownSplitPreview, ToggleMaximizeActiveStack, TogglePaintFlashing,
    TogglePickLocator, ToggleRecordMode, ToggleRightDock, TriggerPluginMenuItem,
    UnfoldAllEditor, WindowMinimize, WindowZoom,
};
use crate::studio::settings::StudioSettings;
use crate::studio::state::{EditorCommand, StudioState};

pub fn build_studio_menus(settings: &StudioSettings) -> Vec<Menu> {
    build_studio_menus_with_context(settings, &[], &[])
}

pub fn build_studio_menus_with_context(
    settings: &StudioSettings,
    plugin_menus: &[(String, MenuContribution)],
    plugin_panels: &[(String, String, String)],
) -> Vec<Menu> {
    let active_theme = settings.theme_id();

    let mut recent_items: Vec<MenuItem> = Vec::new();
    for proj in &settings.recent_projects {
        let name = proj
            .file_name()
            .and_then(|n| n.to_str())
            .map(|n| format!("Project: {n}"))
            .unwrap_or_else(|| proj.display().to_string());
        recent_items.push(MenuItem::action(
            SharedString::from(name),
            OpenRecentProject { path: proj.clone() },
        ));
    }
    if !settings.recent_projects.is_empty() && !settings.recent_files.is_empty() {
        recent_items.push(MenuItem::separator());
    }
    for file in &settings.recent_files {
        let name = file
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file")
            .to_string();
        recent_items.push(MenuItem::action(
            SharedString::from(name),
            OpenRecentFile { path: file.clone() },
        ));
    }
    if recent_items.is_empty() {
        recent_items.push(MenuItem::action(
            "Open Project Folder…",
            OpenProjectFolder,
        ));
    }

    let mut panel_items = vec![
        MenuItem::action("Welcome", FocusWelcomePanel),
        MenuItem::action("Sandbox Launcher", FocusLauncherPanel),
        MenuItem::action("Project Files", FocusProjectFilesPanel),
        MenuItem::action("Find & Replace", FocusSearchReplacePanel),
        MenuItem::action("Terminal", FocusTerminalPanel),
        MenuItem::action("Live Preview", FocusPreviewPanel),
        MenuItem::action("Test Script", FocusScriptEditorPanel),
        MenuItem::action("Rust Codegen", FocusCodegenPanel),
        MenuItem::action("Test Trace", FocusTracePanel),
        MenuItem::action("Performance Profiler", FocusPerfPanel),
        MenuItem::action("Console & REPL", FocusConsolePanel),
        MenuItem::action("Debugger", FocusDebuggerPanel),
        MenuItem::action("References", FocusReferencesPanel),
        MenuItem::action("Local History", FocusLocalHistoryPanel),
        MenuItem::action("UI Inspector", FocusInspectorPanel),
        MenuItem::action("App State & Focus", FocusStateInspectorPanel),
    ];
    if !plugin_panels.is_empty() {
        panel_items.push(MenuItem::separator());
        for (pid, panel_id, title) in plugin_panels {
            panel_items.push(MenuItem::action(
                SharedString::from(title.clone()),
                FocusPluginPanel {
                    plugin_id: pid.clone(),
                    panel_id: panel_id.clone(),
                    title: title.clone(),
                },
            ));
        }
    }

    let mut grouped_plugin_menus: BTreeMap<&str, Vec<&MenuContribution>> = BTreeMap::new();
    for (pid, contrib) in plugin_menus {
        grouped_plugin_menus
            .entry(pid.as_str())
            .or_default()
            .push(contrib);
    }
    let mut tools_items: Vec<MenuItem> = Vec::new();
    for (group_idx, (pid, contribs)) in grouped_plugin_menus.into_iter().enumerate() {
        if group_idx > 0 {
            tools_items.push(MenuItem::separator());
        }
        for c in contribs {
            tools_items.push(MenuItem::action(
                SharedString::from(c.label.clone()),
                TriggerPluginMenuItem {
                    plugin_id: pid.to_string(),
                    command: c.command.clone(),
                },
            ));
        }
    }
    if !tools_items.is_empty() {
        tools_items.push(MenuItem::separator());
    }
    tools_items.push(MenuItem::action("Reload All Plugins", ReloadAllPlugins));
    tools_items.push(MenuItem::action("Plugin Manager…", OpenPluginManager));

    vec![
        Menu::new("TulStudio").items([
            MenuItem::action("Command Palette…", OpenCommandPalette),
            MenuItem::action("Settings…", OpenSettings),
            MenuItem::separator(),
            MenuItem::os_submenu("Services", SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action("Quit TulStudio", QuitApp),
        ]),
        Menu::new("File").items([
            MenuItem::action("New File…", NewFile),
            MenuItem::action("Open Project Folder…", OpenProjectFolder),
            MenuItem::submenu(Menu::new("Recent Projects / Files").items(recent_items)),
            MenuItem::separator(),
            MenuItem::action("Save File", SaveActiveFile),
            MenuItem::action("Save All", SaveAllFiles),
            MenuItem::action("Revert File", RevertActiveFile),
            MenuItem::action("Local History…", ShowLocalHistory),
            MenuItem::separator(),
            MenuItem::action("Reopen Closed Tab", ReopenClosedTab),
            MenuItem::action("Close Active Tab", CloseActiveTab),
            MenuItem::action("Close All Tabs", CloseAllTabs),
            MenuItem::separator(),
            MenuItem::action("Reveal in Finder", RevealActiveFileInFinder),
            MenuItem::separator(),
            MenuItem::action("Select Target App…", SelectTargetApp),
            MenuItem::separator(),
            MenuItem::action("Open Test Suite Folder…", OpenSuiteFolder),
            MenuItem::action("Reload Suite Folder", ReloadSuiteFolder),
        ]),
        Menu::new("Edit").items([
            MenuItem::os_action("Undo", Undo, OsAction::Undo),
            MenuItem::os_action("Redo", Redo, OsAction::Redo),
            MenuItem::separator(),
            MenuItem::os_action("Cut", Cut, OsAction::Cut),
            MenuItem::os_action("Copy", Copy, OsAction::Copy),
            MenuItem::os_action("Paste", Paste, OsAction::Paste),
            MenuItem::os_action("Select All", SelectAll, OsAction::SelectAll),
            MenuItem::separator(),
            MenuItem::action("Find in File…", OpenFindInFile),
            MenuItem::action("Find and Replace…", OpenReplaceInFile),
            MenuItem::action("Find in Workspace…", FindInWorkspace),
            MenuItem::action("Replace in Workspace…", ReplaceInWorkspace),
            MenuItem::action("Go to Line…", GoToLine),
            MenuItem::separator(),
            MenuItem::action("Toggle Line Comment", ToggleLineComment),
            MenuItem::action("Duplicate Line or Selection", DuplicateLineOrSelection),
            MenuItem::action("Format Document", FormatDocument),
            MenuItem::separator(),
            MenuItem::action("Go to Definition", GoToDefinition),
            MenuItem::action("Find References", FindReferences),
            MenuItem::action("Rename Symbol", RenameSymbol),
            MenuItem::action("Code Actions…", ShowCodeActions),
            MenuItem::action("Trigger Code Completions", ShowCompletions),
            MenuItem::separator(),
            MenuItem::action("Toggle Soft Wrap", ToggleEditorSoftWrap)
                .checked(settings.soft_wrap),
            MenuItem::action("Fold All Regions", FoldAllEditor),
            MenuItem::action("Unfold All Regions", UnfoldAllEditor),
        ]),
        Menu::new("View").items([
            MenuItem::action("Command Palette…", OpenCommandPalette),
            MenuItem::action("Settings…", OpenSettings),
            MenuItem::separator(),
            MenuItem::submenu(Menu::new("Panels").items(panel_items)),
            MenuItem::submenu(Menu::new("Theme").items([
                MenuItem::action(ThemeId::Orbit.display_name(), SetThemeOrbit)
                    .checked(active_theme == ThemeId::Orbit),
                MenuItem::action(ThemeId::Executive.display_name(), SetThemeExecutive)
                    .checked(active_theme == ThemeId::Executive),
                MenuItem::action(ThemeId::Nordic.display_name(), SetThemeNordic)
                    .checked(active_theme == ThemeId::Nordic),
                MenuItem::action(ThemeId::Cyber.display_name(), SetThemeCyber)
                    .checked(active_theme == ThemeId::Cyber),
                MenuItem::action(ThemeId::Light.display_name(), SetThemeLight)
                    .checked(active_theme == ThemeId::Light),
                MenuItem::action(ThemeId::Retro.display_name(), SetThemeRetro)
                    .checked(active_theme == ThemeId::Retro),
                MenuItem::separator(),
                MenuItem::action("Cycle Color Theme", CycleTheme),
            ])),
            MenuItem::separator(),
            MenuItem::action("Toggle Document Outline", ToggleDocumentOutline),
            MenuItem::action("Toggle Left Dock", ToggleLeftDock),
            MenuItem::action("Toggle Bottom Dock", ToggleBottomDock),
            MenuItem::action("Toggle Right Dock", ToggleRightDock),
            MenuItem::action("Maximize / Restore Active Stack", ToggleMaximizeActiveStack),
            MenuItem::separator(),
            MenuItem::action("Zoom In", EditorZoomIn),
            MenuItem::action("Zoom Out", EditorZoomOut),
            MenuItem::action("Reset Font Size", EditorZoomReset),
            MenuItem::separator(),
            MenuItem::action("Toggle Markdown Preview", ToggleMarkdownPreview),
            MenuItem::action("Toggle Markdown Split Preview", ToggleMarkdownSplitPreview),
            MenuItem::separator(),
            MenuItem::action("Reset Workspace Layout", ResetWorkspaceLayout),
        ]),
        Menu::new("Run").items([
            MenuItem::action("Run Active Configuration", RunActiveConfig),
            MenuItem::action("Debug Active Context", DebugActiveContext),
            MenuItem::action("Stop Active Process", StopActiveProcess),
            MenuItem::separator(),
            MenuItem::action("Edit Run Configurations…", EditRunConfigs),
            MenuItem::action("New Terminal Shell", NewTerminalShell),
        ]),
        Menu::new("Tools").items(tools_items),
        Menu::new("Sandbox").items([
            MenuItem::action("Launch Target Sandbox", LaunchSandbox),
            MenuItem::action("Launch Target with Debugger", LaunchWithDebugger),
            MenuItem::action("Restart Target Sandbox", RestartSandbox),
            MenuItem::action("Stop Target Sandbox", StopSandbox),
            MenuItem::separator(),
            MenuItem::action("Capture Snapshot & Screenshot", CaptureSnapshot),
            MenuItem::action("Toggle Live Preview", ToggleLivePreview),
            MenuItem::action("Toggle Pick Locator", TogglePickLocator),
            MenuItem::action("Toggle Record Mode", ToggleRecordMode),
            MenuItem::action("Toggle Paint Flashing", TogglePaintFlashing),
        ]),
        Menu::new("Test").items([
            MenuItem::action("Run Active Script", RunActiveScript),
            MenuItem::action("Run Entire Suite", RunAllSuiteScripts),
            MenuItem::separator(),
            MenuItem::action("Open Test Suite Folder…", OpenSuiteFolder),
            MenuItem::action("Reload Suite Folder", ReloadSuiteFolder),
        ]),
        Menu::new("Debug").items([
            MenuItem::action("Start / Rerun Rust Debugger", DebugStart),
            MenuItem::action("Resume Program", DebugResume),
            MenuItem::action("Pause Program", DebugPause),
            MenuItem::separator(),
            MenuItem::action("Step Over", DebugStepOver),
            MenuItem::action("Step Into", DebugStepInto),
            MenuItem::action("Step Out", DebugStepOut),
            MenuItem::separator(),
            MenuItem::action("Stop Debugger", DebugStop),
            MenuItem::separator(),
            MenuItem::action("Toggle Mute Breakpoints", DebugToggleMuteBreakpoints),
            MenuItem::action("Stop on Entry by Default", DebugToggleStopOnEntry)
                .checked(settings.debug_stop_on_entry),
            MenuItem::action("Clear All Breakpoints", DebugClearAllBreakpoints),
        ]),
        Menu::new("Performance").items([
            MenuItem::action("Run Burst Benchmark (12×)", RunPerfBenchmark),
            MenuItem::action("Toggle Live Profiling", ToggleLiveProfiling),
            MenuItem::separator(),
            MenuItem::action("Export Perf Report (Markdown)…", ExportPerfMarkdown),
            MenuItem::action("Export Perf Report (JSON)…", ExportPerfJson),
        ]),
        Menu::new("Window").items([
            MenuItem::action("Minimize", WindowMinimize),
            MenuItem::action("Zoom", WindowZoom),
            MenuItem::action("Popout Active Stack", PopoutActiveStack),
            MenuItem::separator(),
            MenuItem::action("Merge All Project Windows", MergeAllProjectWindows),
            MenuItem::action("Next Project Tab", NextProjectTab),
            MenuItem::action("Previous Project Tab", PrevProjectTab),
            MenuItem::separator(),
            MenuItem::action("Close Window", CloseCurrentWindow),
        ]),
        Menu::new("Help").items([
            MenuItem::action("Keyboard Shortcuts Reference", ShowKeyboardShortcuts),
            MenuItem::action("Command Palette…", OpenCommandPalette),
            MenuItem::action("Workspace Diagnostics", ShowWorkspaceDiagnostics),
        ]),
    ]
}

pub fn apply_studio_menus(menus: Vec<Menu>, cx: &mut App) {
    cx.set_menus(menus);
    #[cfg(target_os = "linux")]
    {
        gpui_kit::base::GlobalState::init(cx);
        let owned = cx.get_menus().unwrap_or_default();
        gpui_kit::base::GlobalState::global_mut(cx).set_app_menus(owned);
        crate::studio::window_manager::StudioAppRegistry::reload_menu_bars(cx);
    }
}

pub fn register_studio_keybindings_and_menus(cx: &mut App) {
    let settings = StudioSettings::default();
    apply_studio_keybindings_and_menus(&settings, cx);
}

fn resolve_studio(fallback: &Entity<StudioState>, cx: &App) -> Entity<StudioState> {
    crate::studio::window_manager::StudioAppRegistry::active_studio(cx)
        .unwrap_or_else(|| fallback.clone())
}

fn on_panel_focus<A: gpui_kit::Action>(
    studio: &Entity<StudioState>,
    component_name: &'static str,
    title: &'static str,
    cx: &mut App,
) {
    let st = studio.clone();
    cx.on_action(move |_: &A, cx| {
        resolve_studio(&st, cx).update(cx, |s, cx| s.open_or_activate_panel(component_name, title, cx));
    });
}

fn on_theme_select<A: gpui_kit::Action>(
    studio: &Entity<StudioState>,
    theme_id: ThemeId,
    cx: &mut App,
) {
    let st = studio.clone();
    cx.on_action(move |_: &A, cx| {
        resolve_studio(&st, cx).update(cx, |s, cx| s.apply_theme(theme_id, cx));
    });
}

pub fn bind_studio_menu_handlers(studio: Entity<StudioState>, cx: &mut App) {
    let st_palette = studio.clone();
    cx.on_action(move |_: &OpenCommandPalette, cx| {
        resolve_studio(&st_palette, cx).update(cx, |s, cx| s.toggle_command_palette(cx));
    });

    let st_settings = studio.clone();
    cx.on_action(move |_: &OpenSettings, cx| {
        resolve_studio(&st_settings, cx).update(cx, |s, cx| s.open_settings(cx));
    });

    let st_quit = studio.clone();
    cx.on_action(move |_: &QuitApp, cx| {
        let studios = crate::studio::window_manager::StudioAppRegistry::all_studios(cx);
        if studios.is_empty() {
            resolve_studio(&st_quit, cx).update(cx, |s, cx| {
                s.save_project_workspace_state(Some(cx));
                s.shutdown_background_services();
            });
        } else {
            for st in studios {
                st.update(cx, |s, cx| {
                    s.save_project_workspace_state(Some(cx));
                    s.shutdown_background_services();
                });
            }
        }
        cx.quit();
    });

    let st_new_file = studio.clone();
    cx.on_action(move |_: &NewFile, cx| {
        StudioState::create_new_file_dialog(resolve_studio(&st_new_file, cx), cx);
    });

    let st_proj = studio.clone();
    cx.on_action(move |_: &OpenProjectFolder, cx| {
        StudioState::open_project_folder_dialog(resolve_studio(&st_proj, cx), cx);
    });

    let st_rec_proj = studio.clone();
    cx.on_action(move |act: &OpenRecentProject, cx| {
        let dir = act.path.clone();
        resolve_studio(&st_rec_proj, cx).update(cx, |s, cx| s.request_open_project(dir, cx));
    });

    let st_rec_file = studio.clone();
    cx.on_action(move |act: &OpenRecentFile, cx| {
        let file = act.path.clone();
        resolve_studio(&st_rec_file, cx).update(cx, |s, cx| s.open_file_in_workspace(file, None, cx));
    });

    let st_save = studio.clone();
    cx.on_action(move |_: &SaveActiveFile, cx| {
        resolve_studio(&st_save, cx).update(cx, |s, cx| s.request_save_active_file(cx));
    });

    let st_save_all = studio.clone();
    cx.on_action(move |_: &SaveAllFiles, cx| {
        resolve_studio(&st_save_all, cx).update(cx, |s, cx| s.request_save_all_files(cx));
    });

    let st_revert = studio.clone();
    cx.on_action(move |_: &RevertActiveFile, cx| {
        resolve_studio(&st_revert, cx).update(cx, |s, cx| s.request_revert_active_file(cx));
    });

    let st_lh = studio.clone();
    cx.on_action(move |_: &ShowLocalHistory, cx| {
        resolve_studio(&st_lh, cx).update(cx, |s, cx| s.open_local_history(None, cx));
    });

    let st_reopen = studio.clone();
    cx.on_action(move |_: &ReopenClosedTab, cx| {
        resolve_studio(&st_reopen, cx).update(cx, |s, cx| s.reopen_closed_tab(cx));
    });

    let st_close = studio.clone();
    cx.on_action(move |_: &CloseActiveTab, cx| {
        resolve_studio(&st_close, cx).update(cx, |s, cx| s.close_active_tab(cx));
    });

    let st_close_all = studio.clone();
    cx.on_action(move |_: &CloseAllTabs, cx| {
        resolve_studio(&st_close_all, cx).update(cx, |s, cx| s.close_all_tabs_in_active_stack(cx));
    });

    let st_reveal = studio.clone();
    cx.on_action(move |_: &RevealActiveFileInFinder, cx| {
        let target = resolve_studio(&st_reveal, cx).read(cx).reveal_target_path();
        cx.reveal_path(&target);
    });

    let st_target = studio.clone();
    cx.on_action(move |_: &SelectTargetApp, cx| {
        StudioState::open_target_app_dialog(resolve_studio(&st_target, cx), cx);
    });

    let st_open = studio.clone();
    cx.on_action(move |_: &OpenSuiteFolder, cx| {
        StudioState::open_suite_folder_dialog(resolve_studio(&st_open, cx), cx);
    });

    let st_reload = studio.clone();
    cx.on_action(move |_: &ReloadSuiteFolder, cx| {
        resolve_studio(&st_reload, cx).update(cx, |s, cx| s.reload_suite_folder(cx));
    });

    let st_comp = studio.clone();
    cx.on_action(move |_: &ShowCompletions, cx| {
        resolve_studio(&st_comp, cx).update(cx, |s, cx| {
            s.dispatch_editor_command(EditorCommand::TriggerCompletions, cx)
        });
    });

    let st_find = studio.clone();
    cx.on_action(move |_: &OpenFindInFile, cx| {
        resolve_studio(&st_find, cx).update(cx, |s, cx| {
            s.dispatch_editor_command(EditorCommand::OpenFind, cx)
        });
    });

    let st_rep = studio.clone();
    cx.on_action(move |_: &OpenReplaceInFile, cx| {
        resolve_studio(&st_rep, cx).update(cx, |s, cx| {
            s.dispatch_editor_command(EditorCommand::OpenReplace, cx)
        });
    });

    let st_find_ws = studio.clone();
    cx.on_action(move |_: &FindInWorkspace, cx| {
        resolve_studio(&st_find_ws, cx).update(cx, |s, cx| {
            s.open_command_palette_with_scope(crate::studio::search::SearchScope::Text, cx);
        });
    });

    let st_rep_ws = studio.clone();
    cx.on_action(move |_: &ReplaceInWorkspace, cx| {
        resolve_studio(&st_rep_ws, cx).update(cx, |s, cx| {
            s.open_or_activate_panel("search_replace", "Search", cx);
        });
    });

    let st_goto = studio.clone();
    cx.on_action(move |_: &GoToLine, cx| {
        resolve_studio(&st_goto, cx).update(cx, |s, cx| {
            s.dispatch_editor_command(EditorCommand::GoToLine, cx)
        });
    });

    let st_comment = studio.clone();
    cx.on_action(move |_: &ToggleLineComment, cx| {
        resolve_studio(&st_comment, cx).update(cx, |s, cx| {
            s.dispatch_editor_command(EditorCommand::ToggleLineComment, cx)
        });
    });

    let st_dup = studio.clone();
    cx.on_action(move |_: &DuplicateLineOrSelection, cx| {
        resolve_studio(&st_dup, cx).update(cx, |s, cx| {
            s.dispatch_editor_command(EditorCommand::Duplicate, cx)
        });
    });

    let st_format = studio.clone();
    cx.on_action(move |_: &FormatDocument, cx| {
        resolve_studio(&st_format, cx).update(cx, |s, cx| {
            s.dispatch_editor_command(EditorCommand::FormatDocument, cx)
        });
    });

    let st_def = studio.clone();
    cx.on_action(move |_: &GoToDefinition, cx| {
        resolve_studio(&st_def, cx).update(cx, |s, cx| {
            s.dispatch_editor_command(EditorCommand::GoToDefinition, cx)
        });
    });

    let st_refs = studio.clone();
    cx.on_action(move |_: &FindReferences, cx| {
        resolve_studio(&st_refs, cx).update(cx, |s, cx| {
            s.dispatch_editor_command(EditorCommand::FindReferences, cx)
        });
    });

    let st_rename = studio.clone();
    cx.on_action(move |_: &RenameSymbol, cx| {
        resolve_studio(&st_rename, cx).update(cx, |s, cx| {
            s.dispatch_editor_command(EditorCommand::RenameSymbol, cx)
        });
    });

    let st_ca = studio.clone();
    cx.on_action(move |_: &ShowCodeActions, cx| {
        resolve_studio(&st_ca, cx).update(cx, |s, cx| {
            s.dispatch_editor_command(EditorCommand::ShowCodeActions, cx)
        });
    });

    let st_wrap = studio.clone();
    cx.on_action(move |_: &ToggleEditorSoftWrap, cx| {
        resolve_studio(&st_wrap, cx).update(cx, |s, cx| {
            s.dispatch_editor_command(EditorCommand::ToggleSoftWrap, cx)
        });
    });

    let st_fold = studio.clone();
    cx.on_action(move |_: &FoldAllEditor, cx| {
        resolve_studio(&st_fold, cx).update(cx, |s, cx| {
            s.dispatch_editor_command(EditorCommand::FoldAll, cx)
        });
    });

    let st_unfold = studio.clone();
    cx.on_action(move |_: &UnfoldAllEditor, cx| {
        resolve_studio(&st_unfold, cx).update(cx, |s, cx| {
            s.dispatch_editor_command(EditorCommand::UnfoldAll, cx)
        });
    });

    let st_md_preview = studio.clone();
    cx.on_action(move |_: &ToggleMarkdownPreview, cx| {
        resolve_studio(&st_md_preview, cx).update(cx, |s, cx| {
            s.dispatch_editor_command(EditorCommand::ToggleMarkdownPreview, cx)
        });
    });

    let st_md_split = studio.clone();
    cx.on_action(move |_: &ToggleMarkdownSplitPreview, cx| {
        resolve_studio(&st_md_split, cx).update(cx, |s, cx| {
            s.dispatch_editor_command(EditorCommand::ToggleMarkdownSplitPreview, cx)
        });
    });

    let st_outline = studio.clone();
    cx.on_action(move |_: &ToggleDocumentOutline, cx| {
        resolve_studio(&st_outline, cx).update(cx, |s, cx| {
            s.dispatch_editor_command(EditorCommand::ToggleOutline, cx)
        });
    });

    let st_left_dock = studio.clone();
    cx.on_action(move |_: &ToggleLeftDock, cx| {
        resolve_studio(&st_left_dock, cx).update(cx, |s, cx| s.toggle_dock_by_tab_position(TabPosition::Left, cx));
    });

    let st_bottom_dock = studio.clone();
    cx.on_action(move |_: &ToggleBottomDock, cx| {
        resolve_studio(&st_bottom_dock, cx).update(cx, |s, cx| s.toggle_dock_by_tab_position(TabPosition::Bottom, cx));
    });

    let st_right_dock = studio.clone();
    cx.on_action(move |_: &ToggleRightDock, cx| {
        resolve_studio(&st_right_dock, cx).update(cx, |s, cx| s.toggle_dock_by_tab_position(TabPosition::Right, cx));
    });

    let st_max_stack = studio.clone();
    cx.on_action(move |_: &ToggleMaximizeActiveStack, cx| {
        resolve_studio(&st_max_stack, cx).update(cx, |s, cx| s.toggle_maximize_active_stack(cx));
    });

    let st_zoom_in = studio.clone();
    cx.on_action(move |_: &EditorZoomIn, cx| {
        resolve_studio(&st_zoom_in, cx).update(cx, |s, cx| s.adjust_editor_font_size(1.0, cx));
    });

    let st_zoom_out = studio.clone();
    cx.on_action(move |_: &EditorZoomOut, cx| {
        resolve_studio(&st_zoom_out, cx).update(cx, |s, cx| s.adjust_editor_font_size(-1.0, cx));
    });

    let st_zoom_reset = studio.clone();
    cx.on_action(move |_: &EditorZoomReset, cx| {
        resolve_studio(&st_zoom_reset, cx).update(cx, |s, cx| s.reset_editor_font_size(cx));
    });

    let st_reset_layout = studio.clone();
    cx.on_action(move |_: &ResetWorkspaceLayout, cx| {
        resolve_studio(&st_reset_layout, cx).update(cx, |s, cx| s.reset_workspace_layout(cx));
    });

    on_panel_focus::<FocusWelcomePanel>(&studio, "welcome", "Welcome", cx);
    on_panel_focus::<FocusLauncherPanel>(&studio, "launcher", "Sandbox", cx);
    on_panel_focus::<FocusProjectFilesPanel>(&studio, "project_files", "Project Files", cx);
    on_panel_focus::<FocusSearchReplacePanel>(&studio, "search_replace", "Search", cx);
    on_panel_focus::<FocusTerminalPanel>(&studio, "terminal", "Terminal", cx);
    on_panel_focus::<FocusPreviewPanel>(&studio, "preview", "Live Preview", cx);
    on_panel_focus::<FocusScriptEditorPanel>(&studio, "script_editor", "Test Script", cx);
    on_panel_focus::<FocusCodegenPanel>(&studio, "codegen", "Rust Codegen", cx);
    on_panel_focus::<FocusTracePanel>(&studio, "trace", "Test Trace", cx);
    on_panel_focus::<FocusPerfPanel>(&studio, "perf", "Performance", cx);
    on_panel_focus::<FocusConsolePanel>(&studio, "console", "Console", cx);
    on_panel_focus::<FocusDebuggerPanel>(&studio, "debugger", "Debugger", cx);
    on_panel_focus::<FocusReferencesPanel>(&studio, "references", "References", cx);
    on_panel_focus::<FocusLocalHistoryPanel>(&studio, "local_history", "Local History", cx);
    on_panel_focus::<FocusInspectorPanel>(&studio, "inspector", "UI Inspector", cx);
    on_panel_focus::<FocusStateInspectorPanel>(&studio, "state_inspector", "App State", cx);

    let st_plugin_panel = studio.clone();
    cx.on_action(move |act: &FocusPluginPanel, cx| {
        let comp = format!("plugin:{}:{}", act.plugin_id, act.panel_id);
        let title = act.title.clone();
        resolve_studio(&st_plugin_panel, cx).update(cx, |s, cx| s.open_or_activate_panel(&comp, &title, cx));
    });

    let st_plugin_menu = studio.clone();
    cx.on_action(move |act: &TriggerPluginMenuItem, cx| {
        let pid = act.plugin_id.clone();
        let cmd = act.command.clone();
        resolve_studio(&st_plugin_menu, cx).update(cx, |s, cx| s.dispatch_plugin_command(pid, cmd, cx));
    });

    let st_reload_plugins = studio.clone();
    cx.on_action(move |_: &ReloadAllPlugins, cx| {
        resolve_studio(&st_reload_plugins, cx).update(cx, |s, cx| {
            let _ = s.reload_plugins(None, false, cx);
        });
    });

    let st_plugin_mgr = studio.clone();
    cx.on_action(move |_: &OpenPluginManager, cx| {
        resolve_studio(&st_plugin_mgr, cx).update(cx, |s, cx| s.open_settings_category("plugins", cx));
    });

    let st_cycle_theme = studio.clone();
    cx.on_action(move |_: &CycleTheme, cx| {
        resolve_studio(&st_cycle_theme, cx).update(cx, |s, cx| s.cycle_theme(cx));
    });
    on_theme_select::<SetThemeOrbit>(&studio, ThemeId::Orbit, cx);
    on_theme_select::<SetThemeExecutive>(&studio, ThemeId::Executive, cx);
    on_theme_select::<SetThemeNordic>(&studio, ThemeId::Nordic, cx);
    on_theme_select::<SetThemeCyber>(&studio, ThemeId::Cyber, cx);
    on_theme_select::<SetThemeLight>(&studio, ThemeId::Light, cx);
    on_theme_select::<SetThemeRetro>(&studio, ThemeId::Retro, cx);

    let st_run_cfg = studio.clone();
    cx.on_action(move |_: &RunActiveConfig, cx| {
        resolve_studio(&st_run_cfg, cx).update(cx, |s, cx| {
            let _ = s.run_active_configuration(cx);
        });
    });

    let st_dbg_ctx = studio.clone();
    cx.on_action(move |_: &DebugActiveContext, cx| {
        resolve_studio(&st_dbg_ctx, cx).update(cx, |s, cx| s.debug_active_context(cx));
    });

    let st_stop_proc = studio.clone();
    cx.on_action(move |_: &StopActiveProcess, cx| {
        resolve_studio(&st_stop_proc, cx).update(cx, |s, cx| s.stop(cx));
    });

    let st_edit_rc = studio.clone();
    cx.on_action(move |_: &EditRunConfigs, cx| {
        resolve_studio(&st_edit_rc, cx).update(cx, |s, cx| s.open_run_configurations(cx));
    });

    let st_new_term = studio.clone();
    cx.on_action(move |_: &NewTerminalShell, cx| {
        resolve_studio(&st_new_term, cx).update(cx, |s, cx| {
            if let Ok(sid) = s.spawn_terminal_shell(cx) {
                s.open_terminal_tab(&sid, "Shell", cx);
            } else {
                s.open_or_activate_panel("terminal", "Terminal", cx);
            }
        });
    });

    let st_launch = studio.clone();
    cx.on_action(move |_: &LaunchSandbox, cx| {
        resolve_studio(&st_launch, cx).update(cx, |s, cx| s.launch(cx));
    });

    let st_launch_dbg = studio.clone();
    cx.on_action(move |_: &LaunchWithDebugger, cx| {
        resolve_studio(&st_launch_dbg, cx).update(cx, |s, cx| s.launch_with_debugger(cx));
    });

    let st_restart = studio.clone();
    cx.on_action(move |_: &RestartSandbox, cx| {
        resolve_studio(&st_restart, cx).update(cx, |s, cx| s.restart(cx));
    });

    let st_stop = studio.clone();
    cx.on_action(move |_: &StopSandbox, cx| {
        resolve_studio(&st_stop, cx).update(cx, |s, cx| s.stop(cx));
    });

    let st_snap = studio.clone();
    cx.on_action(move |_: &CaptureSnapshot, cx| {
        resolve_studio(&st_snap, cx).update(cx, |s, cx| s.refresh_snapshot_and_screenshot(cx));
    });

    let st_live = studio.clone();
    cx.on_action(move |_: &ToggleLivePreview, cx| {
        resolve_studio(&st_live, cx).update(cx, |s, cx| s.set_live_preview_enabled(!s.live_preview_enabled, cx));
    });

    let st_pick = studio.clone();
    cx.on_action(move |_: &TogglePickLocator, cx| {
        resolve_studio(&st_pick, cx).update(cx, |s, cx| {
            let next = if s.agent_mode == AgentMode::PickLocator {
                AgentMode::Idle
            } else {
                AgentMode::PickLocator
            };
            s.set_agent_mode(next, cx);
        });
    });

    let st_rec = studio.clone();
    cx.on_action(move |_: &ToggleRecordMode, cx| {
        resolve_studio(&st_rec, cx).update(cx, |s, cx| {
            let next = if s.agent_mode == AgentMode::Record {
                AgentMode::Idle
            } else {
                AgentMode::Record
            };
            s.set_agent_mode(next, cx);
        });
    });

    let st_flash = studio.clone();
    cx.on_action(move |_: &TogglePaintFlashing, cx| {
        resolve_studio(&st_flash, cx).update(cx, |s, cx| s.toggle_paint_flashing(cx));
    });

    let st_run_one = studio.clone();
    cx.on_action(move |_: &RunActiveScript, cx| {
        resolve_studio(&st_run_one, cx).update(cx, |s, cx| s.run_active_script(cx));
    });

    let st_run_all = studio.clone();
    cx.on_action(move |_: &RunAllSuiteScripts, cx| {
        resolve_studio(&st_run_all, cx).update(cx, |s, cx| s.run_suite_all(cx));
    });

    let st_dbg_start = studio.clone();
    cx.on_action(move |_: &DebugStart, cx| {
        resolve_studio(&st_dbg_start, cx).update(cx, |s, cx| s.start_debug(cx));
    });

    let st_dbg_res = studio.clone();
    cx.on_action(move |_: &DebugResume, cx| {
        resolve_studio(&st_dbg_res, cx).update(cx, |s, cx| s.debug_resume(cx));
    });

    let st_dbg_pause = studio.clone();
    cx.on_action(move |_: &DebugPause, cx| {
        resolve_studio(&st_dbg_pause, cx).update(cx, |s, cx| s.debug_pause(cx));
    });

    let st_dbg_over = studio.clone();
    cx.on_action(move |_: &DebugStepOver, cx| {
        resolve_studio(&st_dbg_over, cx).update(cx, |s, cx| s.debug_step_over(cx));
    });

    let st_dbg_into = studio.clone();
    cx.on_action(move |_: &DebugStepInto, cx| {
        resolve_studio(&st_dbg_into, cx).update(cx, |s, cx| s.debug_step_into(cx));
    });

    let st_dbg_out = studio.clone();
    cx.on_action(move |_: &DebugStepOut, cx| {
        resolve_studio(&st_dbg_out, cx).update(cx, |s, cx| s.debug_step_out(cx));
    });

    let st_dbg_stop = studio.clone();
    cx.on_action(move |_: &DebugStop, cx| {
        resolve_studio(&st_dbg_stop, cx).update(cx, |s, cx| s.debug_stop(cx));
    });

    let st_dbg_mute = studio.clone();
    cx.on_action(move |_: &DebugToggleMuteBreakpoints, cx| {
        resolve_studio(&st_dbg_mute, cx).update(cx, |s, cx| s.toggle_mute_breakpoints(cx));
    });

    let st_dbg_entry = studio.clone();
    cx.on_action(move |_: &DebugToggleStopOnEntry, cx| {
        resolve_studio(&st_dbg_entry, cx).update(cx, |s, cx| {
            s.update_settings(|cfg| cfg.debug_stop_on_entry = !cfg.debug_stop_on_entry, cx);
        });
    });

    let st_dbg_clr = studio.clone();
    cx.on_action(move |_: &DebugClearAllBreakpoints, cx| {
        resolve_studio(&st_dbg_clr, cx).update(cx, |s, cx| s.clear_breakpoints(cx));
    });

    let st_bench = studio.clone();
    cx.on_action(move |_: &RunPerfBenchmark, cx| {
        resolve_studio(&st_bench, cx).update(cx, |s, cx| s.run_perf_benchmark(12, cx));
    });

    let st_prof = studio.clone();
    cx.on_action(move |_: &ToggleLiveProfiling, cx| {
        resolve_studio(&st_prof, cx).update(cx, |s, cx| {
            if s.is_profiling {
                s.stop_live_profiling(cx);
            } else {
                s.start_live_profiling(cx);
            }
        });
    });

    let st_exp_md = studio.clone();
    cx.on_action(move |_: &ExportPerfMarkdown, cx| {
        StudioState::export_perf_report_dialog(resolve_studio(&st_exp_md, cx), false, cx);
    });

    let st_exp_json = studio.clone();
    cx.on_action(move |_: &ExportPerfJson, cx| {
        StudioState::export_perf_report_dialog(resolve_studio(&st_exp_json, cx), true, cx);
    });

    cx.on_action(|_: &WindowMinimize, cx| {
        if let Some(win) = cx.active_window() {
            let _ = win.update(cx, |_, window, _| window.minimize_window());
        }
    });

    cx.on_action(|_: &WindowZoom, cx| {
        if let Some(win) = cx.active_window() {
            let _ = win.update(cx, |_, window, _| window.zoom_window());
        }
    });

    let st_popout = studio.clone();
    cx.on_action(move |_: &PopoutActiveStack, cx| {
        let ws_opt = resolve_studio(&st_popout, cx).read(cx).workspace_entity();
        if let Some(ws) = ws_opt {
            let active_sid = ws.read(cx).engine.active_stack().cloned();
            if let Some(sid) = active_sid {
                WorkspaceModel::open_popout(&ws, &sid, cx);
            }
        }
    });

    cx.on_action(|_: &MergeAllProjectWindows, cx| {
        crate::studio::window_manager::StudioAppRegistry::merge_all_project_windows(cx);
    });

    cx.on_action(|_: &NextProjectTab, cx| {
        if let Some((handle, root)) =
            crate::studio::window_manager::StudioAppRegistry::active_root_view(cx)
        {
            let _ = handle.update(cx, |_, _, cx| {
                root.update(cx, |r, cx| r.cycle_project_tab(1, cx));
            });
        }
    });

    cx.on_action(|_: &PrevProjectTab, cx| {
        if let Some((handle, root)) =
            crate::studio::window_manager::StudioAppRegistry::active_root_view(cx)
        {
            let _ = handle.update(cx, |_, _, cx| {
                root.update(cx, |r, cx| r.cycle_project_tab(-1, cx));
            });
        }
    });

    cx.on_action(|_: &CloseCurrentWindow, cx| {
        if let Some(win) = cx.active_window() {
            let _ = win.update(cx, |_, window, _| window.remove_window());
        }
    });

    let st_shortcuts = studio.clone();
    cx.on_action(move |_: &ShowKeyboardShortcuts, cx| {
        resolve_studio(&st_shortcuts, cx).update(cx, |s, cx| s.open_settings_category("keybindings", cx));
    });

    st_shortcuts_diag_bind(studio, cx);
}

fn st_shortcuts_diag_bind(studio: Entity<StudioState>, cx: &mut App) {
    cx.on_action(move |_: &ShowWorkspaceDiagnostics, cx| {
        resolve_studio(&studio, cx).update(cx, |s, cx| {
            s.open_or_activate_panel("state_inspector", "App State", cx);
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn menu_item_labels(items: &[MenuItem]) -> Vec<String> {
        items
            .iter()
            .filter_map(|item| match item {
                MenuItem::Action { name, .. } => Some(name.to_string()),
                MenuItem::Submenu(sub) => Some(sub.name.to_string()),
                MenuItem::SystemMenu(sys) => Some(sys.name.to_string()),
                MenuItem::Separator => None,
            })
            .collect()
    }

    #[test]
    fn studio_menu_bar_includes_all_required_menus_and_items() {
        let mut settings = StudioSettings::default();
        settings.record_recent_project(PathBuf::from("/tmp/example-project"));
        settings.record_recent_file(PathBuf::from("/tmp/example-project/src/main.rs"));

        let plugin_menus = vec![
            (
                "go-lang-rs".to_string(),
                MenuContribution {
                    menu: "Tools".into(),
                    label: "Go: Test Package".into(),
                    command: "go.test".into(),
                    shortcut: None,
                },
            ),
            (
                "tul-plan-rs".to_string(),
                MenuContribution {
                    menu: "Tools".into(),
                    label: "Open TulPlan".into(),
                    command: "tul_plan.open".into(),
                    shortcut: None,
                },
            ),
        ];
        let plugin_panels = vec![(
            "git-studio-rs".to_string(),
            "git_studio".to_string(),
            "Git Studio".to_string(),
        )];

        let menus = build_studio_menus_with_context(&settings, &plugin_menus, &plugin_panels);
        let top_names: Vec<String> = menus.iter().map(|m| m.name.to_string()).collect();
        for expected in [
            "TulStudio",
            "File",
            "Edit",
            "View",
            "Run",
            "Tools",
            "Sandbox",
            "Test",
            "Debug",
            "Performance",
            "Window",
            "Help",
        ] {
            assert!(
                top_names.iter().any(|n| n == expected),
                "missing top-level menu {expected} in {top_names:?}"
            );
        }

        let file_menu = menus.iter().find(|m| m.name == "File").unwrap();
        let file_labels = menu_item_labels(&file_menu.items);
        for item in [
            "New File…",
            "Recent Projects / Files",
            "Save All",
            "Revert File",
            "Reopen Closed Tab",
            "Close All Tabs",
            "Reveal in Finder",
        ] {
            assert!(file_labels.iter().any(|l| l == item), "missing File item {item}");
        }

        let edit_menu = menus.iter().find(|m| m.name == "Edit").unwrap();
        let edit_labels = menu_item_labels(&edit_menu.items);
        for item in [
            "Find in Workspace…",
            "Replace in Workspace…",
            "Go to Line…",
            "Toggle Line Comment",
            "Format Document",
            "Go to Definition",
            "Find References",
            "Rename Symbol",
            "Code Actions…",
        ] {
            assert!(edit_labels.iter().any(|l| l == item), "missing Edit item {item}");
        }

        let view_menu = menus.iter().find(|m| m.name == "View").unwrap();
        let view_labels = menu_item_labels(&view_menu.items);
        for item in [
            "Toggle Document Outline",
            "Toggle Left Dock",
            "Toggle Bottom Dock",
            "Toggle Right Dock",
            "Maximize / Restore Active Stack",
            "Zoom In",
            "Zoom Out",
            "Reset Font Size",
        ] {
            assert!(view_labels.iter().any(|l| l == item), "missing View item {item}");
        }
        let panels_sub = view_menu
            .items
            .iter()
            .find_map(|i| match i {
                MenuItem::Submenu(m) if m.name == "Panels" => Some(m),
                _ => None,
            })
            .unwrap();
        let panel_labels = menu_item_labels(&panels_sub.items);
        assert!(panel_labels.iter().any(|l| l == "Terminal"));
        assert!(panel_labels.iter().any(|l| l == "Welcome"));
        assert!(panel_labels.iter().any(|l| l == "Git Studio"));

        let tools_menu = menus.iter().find(|m| m.name == "Tools").unwrap();
        let tools_labels = menu_item_labels(&tools_menu.items);
        assert!(tools_labels.iter().any(|l| l == "Go: Test Package"));
        assert!(tools_labels.iter().any(|l| l == "Open TulPlan"));
        assert!(tools_labels.iter().any(|l| l == "Reload All Plugins"));
        assert!(tools_labels.iter().any(|l| l == "Plugin Manager…"));
    }
}
