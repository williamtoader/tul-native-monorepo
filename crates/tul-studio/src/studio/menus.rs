use gpui_kit::component::input::{Copy, Cut, Paste, Redo, SelectAll, ShowCompletions, Undo};
use gpui_kit::{App, Entity, Menu, MenuItem, OsAction, SystemMenuType};
use tul_gpui::ThemeId;

use crate::protocol::AgentMode;
pub use crate::studio::commands::{
    apply_studio_keybindings_and_menus, CaptureSnapshot, CloseActiveTab, CycleTheme,
    DebugClearAllBreakpoints, DebugPause, DebugResume, DebugStart, DebugStepInto, DebugStepOut,
    DebugStepOver, DebugStop, DebugToggleMuteBreakpoints, DebugToggleStopOnEntry,
    ExportPerfJson, ExportPerfMarkdown, FocusCodegenPanel, FocusConsolePanel, FocusDebuggerPanel,
    FocusInspectorPanel, FocusLauncherPanel, FocusPerfPanel, FocusPreviewPanel,
    FocusProjectFilesPanel, FocusScriptEditorPanel, FocusStateInspectorPanel, FocusTracePanel,
    FoldAllEditor, LaunchSandbox, LaunchWithDebugger, OpenCommandPalette, OpenFindInFile,
    OpenProjectFolder, OpenReplaceInFile, OpenSettings, OpenSuiteFolder, QuitApp,
    ReloadSuiteFolder, ResetWorkspaceLayout, RestartSandbox, RunActiveScript, RunAllSuiteScripts,
    RunPerfBenchmark, SaveActiveFile, SelectTargetApp, SetThemeCyber, SetThemeExecutive,
    SetThemeLight, SetThemeNordic, SetThemeOrbit, SetThemeRetro, StopSandbox,
    ToggleEditorSoftWrap, ToggleLivePreview, ToggleLiveProfiling, TogglePaintFlashing,
    TogglePickLocator, ToggleRecordMode, UnfoldAllEditor,
};
use crate::studio::settings::StudioSettings;
use crate::studio::state::{EditorCommand, StudioState};

pub fn build_studio_menus(settings: &StudioSettings) -> Vec<Menu> {
    let active_theme = settings.theme_id();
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
            MenuItem::action("Open Project Folder…", OpenProjectFolder),
            MenuItem::action("Save File", SaveActiveFile),
            MenuItem::action("Close Active Tab", CloseActiveTab),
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
            MenuItem::separator(),
            MenuItem::action("Trigger Code Completions", ShowCompletions),
            MenuItem::action("Toggle Soft Wrap", ToggleEditorSoftWrap)
                .checked(settings.soft_wrap),
            MenuItem::action("Fold All Regions", FoldAllEditor),
            MenuItem::action("Unfold All Regions", UnfoldAllEditor),
        ]),
        Menu::new("View").items([
            MenuItem::action("Command Palette…", OpenCommandPalette),
            MenuItem::action("Settings…", OpenSettings),
            MenuItem::separator(),
            MenuItem::submenu(Menu::new("Panels").items([
                MenuItem::action("Sandbox Launcher", FocusLauncherPanel),
                MenuItem::action("Project Files", FocusProjectFilesPanel),
                MenuItem::action("Live Preview", FocusPreviewPanel),
                MenuItem::action("Test Script", FocusScriptEditorPanel),
                MenuItem::action("Rust Codegen", FocusCodegenPanel),
                MenuItem::action("Test Trace", FocusTracePanel),
                MenuItem::action("Performance Profiler", FocusPerfPanel),
                MenuItem::action("Console & REPL", FocusConsolePanel),
                MenuItem::action("Debugger", FocusDebuggerPanel),
                MenuItem::action("UI Inspector", FocusInspectorPanel),
                MenuItem::action("App State & Focus", FocusStateInspectorPanel),
            ])),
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
            MenuItem::action("Reset Workspace Layout", ResetWorkspaceLayout),
        ]),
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
    ]
}

pub fn register_studio_keybindings_and_menus(cx: &mut App) {
    let settings = StudioSettings::default();
    apply_studio_keybindings_and_menus(&settings, cx);
}

fn on_panel_focus<A: gpui_kit::Action>(
    studio: &Entity<StudioState>,
    component_name: &'static str,
    title: &'static str,
    cx: &mut App,
) {
    let st = studio.clone();
    cx.on_action(move |_: &A, cx| {
        st.update(cx, |s, cx| s.open_or_activate_panel(component_name, title, cx));
    });
}

fn on_theme_select<A: gpui_kit::Action>(
    studio: &Entity<StudioState>,
    theme_id: ThemeId,
    cx: &mut App,
) {
    let st = studio.clone();
    cx.on_action(move |_: &A, cx| {
        st.update(cx, |s, cx| s.apply_theme(theme_id, cx));
    });
}

pub fn bind_studio_menu_handlers(studio: Entity<StudioState>, cx: &mut App) {
    let st_palette = studio.clone();
    cx.on_action(move |_: &OpenCommandPalette, cx| {
        st_palette.update(cx, |s, cx| s.toggle_command_palette(cx));
    });

    let st_settings = studio.clone();
    cx.on_action(move |_: &OpenSettings, cx| {
        st_settings.update(cx, |s, cx| s.open_settings(cx));
    });

    let st_quit = studio.clone();
    cx.on_action(move |_: &QuitApp, cx| {
        st_quit.update(cx, |s, _| s.shutdown_background_services());
        cx.quit();
    });

    let st_proj = studio.clone();
    cx.on_action(move |_: &OpenProjectFolder, cx| {
        StudioState::open_project_folder_dialog(st_proj.clone(), cx);
    });

    let st_save = studio.clone();
    cx.on_action(move |_: &SaveActiveFile, cx| {
        st_save.update(cx, |s, cx| s.request_save_active_file(cx));
    });

    let st_close = studio.clone();
    cx.on_action(move |_: &CloseActiveTab, cx| {
        st_close.update(cx, |s, cx| s.close_active_tab(cx));
    });

    let st_target = studio.clone();
    cx.on_action(move |_: &SelectTargetApp, cx| {
        StudioState::open_target_app_dialog(st_target.clone(), cx);
    });

    let st_open = studio.clone();
    cx.on_action(move |_: &OpenSuiteFolder, cx| {
        StudioState::open_suite_folder_dialog(st_open.clone(), cx);
    });

    let st_reload = studio.clone();
    cx.on_action(move |_: &ReloadSuiteFolder, cx| {
        st_reload.update(cx, |s, cx| s.reload_suite_folder(cx));
    });

    let st_comp = studio.clone();
    cx.on_action(move |_: &ShowCompletions, cx| {
        st_comp.update(cx, |s, cx| {
            s.dispatch_editor_command(EditorCommand::TriggerCompletions, cx)
        });
    });

    let st_find = studio.clone();
    cx.on_action(move |_: &OpenFindInFile, cx| {
        st_find.update(cx, |s, cx| {
            s.dispatch_editor_command(EditorCommand::OpenFind, cx)
        });
    });

    let st_rep = studio.clone();
    cx.on_action(move |_: &OpenReplaceInFile, cx| {
        st_rep.update(cx, |s, cx| {
            s.dispatch_editor_command(EditorCommand::OpenReplace, cx)
        });
    });

    let st_wrap = studio.clone();
    cx.on_action(move |_: &ToggleEditorSoftWrap, cx| {
        st_wrap.update(cx, |s, cx| {
            s.dispatch_editor_command(EditorCommand::ToggleSoftWrap, cx)
        });
    });

    let st_fold = studio.clone();
    cx.on_action(move |_: &FoldAllEditor, cx| {
        st_fold.update(cx, |s, cx| {
            s.dispatch_editor_command(EditorCommand::FoldAll, cx)
        });
    });

    let st_unfold = studio.clone();
    cx.on_action(move |_: &UnfoldAllEditor, cx| {
        st_unfold.update(cx, |s, cx| {
            s.dispatch_editor_command(EditorCommand::UnfoldAll, cx)
        });
    });

    let st_reset_layout = studio.clone();
    cx.on_action(move |_: &ResetWorkspaceLayout, cx| {
        st_reset_layout.update(cx, |s, cx| s.reset_workspace_layout(cx));
    });

    on_panel_focus::<FocusLauncherPanel>(&studio, "launcher", "Sandbox", cx);
    on_panel_focus::<FocusProjectFilesPanel>(&studio, "project_files", "Project Files", cx);
    on_panel_focus::<FocusPreviewPanel>(&studio, "preview", "Live Preview", cx);
    on_panel_focus::<FocusScriptEditorPanel>(&studio, "script_editor", "Test Script", cx);
    on_panel_focus::<FocusCodegenPanel>(&studio, "codegen", "Rust Codegen", cx);
    on_panel_focus::<FocusTracePanel>(&studio, "trace", "Test Trace", cx);
    on_panel_focus::<FocusPerfPanel>(&studio, "perf", "Performance", cx);
    on_panel_focus::<FocusConsolePanel>(&studio, "console", "Console", cx);
    on_panel_focus::<FocusDebuggerPanel>(&studio, "debugger", "Debugger", cx);
    on_panel_focus::<FocusInspectorPanel>(&studio, "inspector", "UI Inspector", cx);
    on_panel_focus::<FocusStateInspectorPanel>(&studio, "state_inspector", "App State", cx);

    let st_cycle_theme = studio.clone();
    cx.on_action(move |_: &CycleTheme, cx| {
        st_cycle_theme.update(cx, |s, cx| s.cycle_theme(cx));
    });
    on_theme_select::<SetThemeOrbit>(&studio, ThemeId::Orbit, cx);
    on_theme_select::<SetThemeExecutive>(&studio, ThemeId::Executive, cx);
    on_theme_select::<SetThemeNordic>(&studio, ThemeId::Nordic, cx);
    on_theme_select::<SetThemeCyber>(&studio, ThemeId::Cyber, cx);
    on_theme_select::<SetThemeLight>(&studio, ThemeId::Light, cx);
    on_theme_select::<SetThemeRetro>(&studio, ThemeId::Retro, cx);

    let st_launch = studio.clone();
    cx.on_action(move |_: &LaunchSandbox, cx| {
        st_launch.update(cx, |s, cx| s.launch(cx));
    });

    let st_launch_dbg = studio.clone();
    cx.on_action(move |_: &LaunchWithDebugger, cx| {
        st_launch_dbg.update(cx, |s, cx| s.launch_with_debugger(cx));
    });

    let st_restart = studio.clone();
    cx.on_action(move |_: &RestartSandbox, cx| {
        st_restart.update(cx, |s, cx| s.restart(cx));
    });

    let st_stop = studio.clone();
    cx.on_action(move |_: &StopSandbox, cx| {
        st_stop.update(cx, |s, cx| s.stop(cx));
    });

    let st_snap = studio.clone();
    cx.on_action(move |_: &CaptureSnapshot, cx| {
        st_snap.update(cx, |s, cx| s.refresh_snapshot_and_screenshot(cx));
    });

    let st_live = studio.clone();
    cx.on_action(move |_: &ToggleLivePreview, cx| {
        st_live.update(cx, |s, cx| s.set_live_preview_enabled(!s.live_preview_enabled, cx));
    });

    let st_pick = studio.clone();
    cx.on_action(move |_: &TogglePickLocator, cx| {
        st_pick.update(cx, |s, cx| {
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
        st_rec.update(cx, |s, cx| {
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
        st_flash.update(cx, |s, cx| s.toggle_paint_flashing(cx));
    });

    let st_run_one = studio.clone();
    cx.on_action(move |_: &RunActiveScript, cx| {
        st_run_one.update(cx, |s, cx| s.run_active_script(cx));
    });

    let st_run_all = studio.clone();
    cx.on_action(move |_: &RunAllSuiteScripts, cx| {
        st_run_all.update(cx, |s, cx| s.run_suite_all(cx));
    });

    let st_dbg_start = studio.clone();
    cx.on_action(move |_: &DebugStart, cx| {
        st_dbg_start.update(cx, |s, cx| s.start_debug(cx));
    });

    let st_dbg_res = studio.clone();
    cx.on_action(move |_: &DebugResume, cx| {
        st_dbg_res.update(cx, |s, cx| s.debug_resume(cx));
    });

    let st_dbg_pause = studio.clone();
    cx.on_action(move |_: &DebugPause, cx| {
        st_dbg_pause.update(cx, |s, cx| s.debug_pause(cx));
    });

    let st_dbg_over = studio.clone();
    cx.on_action(move |_: &DebugStepOver, cx| {
        st_dbg_over.update(cx, |s, cx| s.debug_step_over(cx));
    });

    let st_dbg_into = studio.clone();
    cx.on_action(move |_: &DebugStepInto, cx| {
        st_dbg_into.update(cx, |s, cx| s.debug_step_into(cx));
    });

    let st_dbg_out = studio.clone();
    cx.on_action(move |_: &DebugStepOut, cx| {
        st_dbg_out.update(cx, |s, cx| s.debug_step_out(cx));
    });

    let st_dbg_stop = studio.clone();
    cx.on_action(move |_: &DebugStop, cx| {
        st_dbg_stop.update(cx, |s, cx| s.debug_stop(cx));
    });

    let st_dbg_mute = studio.clone();
    cx.on_action(move |_: &DebugToggleMuteBreakpoints, cx| {
        st_dbg_mute.update(cx, |s, cx| s.toggle_mute_breakpoints(cx));
    });

    let st_dbg_entry = studio.clone();
    cx.on_action(move |_: &DebugToggleStopOnEntry, cx| {
        st_dbg_entry.update(cx, |s, cx| {
            s.update_settings(|cfg| cfg.debug_stop_on_entry = !cfg.debug_stop_on_entry, cx);
        });
    });

    let st_dbg_clr = studio.clone();
    cx.on_action(move |_: &DebugClearAllBreakpoints, cx| {
        st_dbg_clr.update(cx, |s, cx| s.clear_breakpoints(cx));
    });

    let st_bench = studio.clone();
    cx.on_action(move |_: &RunPerfBenchmark, cx| {
        st_bench.update(cx, |s, cx| s.run_perf_benchmark(12, cx));
    });

    let st_prof = studio.clone();
    cx.on_action(move |_: &ToggleLiveProfiling, cx| {
        st_prof.update(cx, |s, cx| {
            if s.is_profiling {
                s.stop_live_profiling(cx);
            } else {
                s.start_live_profiling(cx);
            }
        });
    });

    let st_exp_md = studio.clone();
    cx.on_action(move |_: &ExportPerfMarkdown, cx| {
        StudioState::export_perf_report_dialog(st_exp_md.clone(), false, cx);
    });

    cx.on_action(move |_: &ExportPerfJson, cx| {
        StudioState::export_perf_report_dialog(studio.clone(), true, cx);
    });
}
