use gpui_kit::{actions, App, Entity, KeyBinding, Menu, MenuItem, SystemMenuType};

use crate::studio::state::StudioState;

actions!(
    tul_studio,
    [
        QuitApp,
        SelectTargetApp,
        OpenSuiteFolder,
        ReloadSuiteFolder,
        RunActiveScript,
        RunAllSuiteScripts,
        RunPerfBenchmark,
        ExportPerfMarkdown,
        ExportPerfJson,
    ]
);

pub fn register_studio_keybindings_and_menus(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("cmd-q", QuitApp, None),
        KeyBinding::new("cmd-shift-o", SelectTargetApp, None),
        KeyBinding::new("ctrl-shift-o", SelectTargetApp, None),
        KeyBinding::new("cmd-o", OpenSuiteFolder, None),
        KeyBinding::new("ctrl-o", OpenSuiteFolder, None),
        KeyBinding::new("cmd-shift-r", ReloadSuiteFolder, None),
        KeyBinding::new("ctrl-shift-r", ReloadSuiteFolder, None),
        KeyBinding::new("cmd-r", RunActiveScript, None),
        KeyBinding::new("ctrl-r", RunActiveScript, None),
        KeyBinding::new("cmd-shift-enter", RunAllSuiteScripts, None),
        KeyBinding::new("ctrl-shift-enter", RunAllSuiteScripts, None),
    ]);

    cx.set_menus(vec![
        Menu::new("TulStudio").items([
            MenuItem::os_submenu("Services", SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action("Quit TulStudio", QuitApp),
        ]),
        Menu::new("File").items([
            MenuItem::action("Select Target App…", SelectTargetApp),
            MenuItem::separator(),
            MenuItem::action("Open Test Suite Folder…", OpenSuiteFolder),
            MenuItem::action("Reload Suite Folder", ReloadSuiteFolder),
        ]),
        Menu::new("Test").items([
            MenuItem::action("Run Active Script", RunActiveScript),
            MenuItem::action("Run Entire Suite", RunAllSuiteScripts),
        ]),
        Menu::new("Performance").items([
            MenuItem::action("Run Burst Benchmark (12×)", RunPerfBenchmark),
            MenuItem::separator(),
            MenuItem::action("Export Perf Report (Markdown)…", ExportPerfMarkdown),
            MenuItem::action("Export Perf Report (JSON)…", ExportPerfJson),
        ]),
    ]);
}

pub fn bind_studio_menu_handlers(studio: Entity<StudioState>, cx: &mut App) {
    cx.on_action(|_: &QuitApp, cx| cx.quit());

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

    let st_run_one = studio.clone();
    cx.on_action(move |_: &RunActiveScript, cx| {
        st_run_one.update(cx, |s, cx| s.run_active_script(cx));
    });

    let st_run_all = studio.clone();
    cx.on_action(move |_: &RunAllSuiteScripts, cx| {
        st_run_all.update(cx, |s, cx| s.run_suite_all(cx));
    });

    let st_bench = studio.clone();
    cx.on_action(move |_: &RunPerfBenchmark, cx| {
        st_bench.update(cx, |s, cx| s.run_perf_benchmark(12, cx));
    });

    let st_exp_md = studio.clone();
    cx.on_action(move |_: &ExportPerfMarkdown, cx| {
        StudioState::export_perf_report_dialog(st_exp_md.clone(), false, cx);
    });

    cx.on_action(move |_: &ExportPerfJson, cx| {
        StudioState::export_perf_report_dialog(studio.clone(), true, cx);
    });
}
