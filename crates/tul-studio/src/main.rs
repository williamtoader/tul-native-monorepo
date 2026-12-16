use std::path::PathBuf;

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::{
    px, size, App, AppContext, Bounds, TitlebarOptions, WindowBounds, WindowOptions,
};
use tul_core::LayoutSettings;
use tul_gpui::{register_keybindings, WorkspaceModel};
use tul_studio::studio::commands::{apply_studio_keybindings_and_menus, snapshot_base_keybindings};
use tul_studio::studio::debugger::DebugSubTab;
use tul_studio::studio::panels::{
    sync_kit_theme, CodegenPanel, ConsolePanel, DebuggerPanel, FileEditorPanel, InspectorPanel,
    LauncherPanel, PerfPanel, PluginPanelView, PreviewPanel, ProjectFilesPanel, ScriptEditorPanel,
    SettingsPanel, StateInspectorPanel, TerminalPanel, TracePanel,
};
use tul_studio::studio::{
    bind_studio_menu_handlers, studio_default_layout, StudioRootView, StudioState,
};

#[derive(Default)]
struct StudioCliArgs {
    target: Option<String>,
    suite: Option<PathBuf>,
    auto_launch: bool,
    auto_debug: bool,
}

fn resolve_cli_path(raw: &str) -> PathBuf {
    let p = PathBuf::from(raw);
    if p.is_absolute() {
        p
    } else if let Ok(cwd) = std::env::current_dir() {
        cwd.join(p)
    } else {
        p
    }
}

fn parse_cli_args() -> StudioCliArgs {
    let mut parsed = StudioCliArgs::default();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--target" => {
                if let Some(val) = args.next() {
                    parsed.target = Some(resolve_cli_path(&val).to_string_lossy().into_owned());
                }
            }
            "--suite" => {
                if let Some(val) = args.next() {
                    parsed.suite = Some(resolve_cli_path(&val));
                }
            }
            "--launch" => parsed.auto_launch = true,
            "--debug" => parsed.auto_debug = true,
            "-h" | "--help" => {
                println!(
                    "tul-studio — GPUI DevTools Workbench\n\n\
                     USAGE:\n  \
                     tul-studio [--target <binary>] [--suite <e2e_dir>] [--launch] [--debug]\n\n\
                     OPTIONS:\n  \
                     --target <path>   Pre-select a target executable or .app bundle\n  \
                     --suite <dir>     Pre-load a TypeScript E2E test suite folder\n  \
                     --launch          Immediately launch the selected target sandbox\n  \
                     --debug           Attach lldb-dap debugger when launching target\n  \
                     -h, --help        Show this help"
                );
                std::process::exit(0);
            }
            _ => {}
        }
    }
    parsed
}

fn main() {
    let cli = parse_cli_args();
    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(move |cx: &mut App| {
            gpui_kit::init(cx);
            tul_studio::agent::attach_if_env(cx);
            Theme::change(ThemeMode::Dark, None, cx);
            register_keybindings(cx);
            tul_studio::studio::panels::terminal::register_terminal_keybindings(cx);
            tul_studio::studio::panels::command_palette::register_palette_keybindings(cx);
            snapshot_base_keybindings(cx);

            let studio = cx.new(StudioState::new);
            let initial_settings = studio.read(cx).settings.clone();
            let initial_theme = initial_settings.theme_id();
            sync_kit_theme(initial_theme, cx);
            apply_studio_keybindings_and_menus(&initial_settings, cx);
            studio.update(cx, |s, cx| {
                if let Some(ref target) = cli.target {
                    s.set_target_binary_path(target.clone(), cx);
                }
                if let Some(ref suite) = cli.suite {
                    s.load_suite_from_dir(suite.clone(), cx);
                }
                if cli.auto_debug {
                    s.launch_with_debugger = true;
                }
                if cli.auto_launch {
                    s.launch(cx);
                }
            });
            bind_studio_menu_handlers(studio.clone(), cx);
            let studio_quit = studio.clone();
            cx.on_app_quit(move |cx| {
                studio_quit.update(cx, |s, cx| {
                    s.save_project_workspace_state(Some(cx));
                    s.shutdown_background_services();
                });
                async {}
            })
            .detach();
            let workspace = cx.new(|_| {
                WorkspaceModel::new(LayoutSettings {
                    only_resize_active_tabs: true,
                    enable_minimize: true,
                    enable_popout: true,
                    has_headers: true,
                })
            });
            studio.update(cx, |s, _| {
                s.workspace = Some(workspace.downgrade());
            });

            workspace.update(cx, |ws, cx| {
                ws.set_theme(initial_theme, cx);
                let s = studio.clone();
                ws.register_component("launcher", move |ctx, w, cx| {
                    let st = s.clone();
                    cx.new(|cx| LauncherPanel::new(ctx, st, w, cx)).into()
                });

                let s = studio.clone();
                ws.register_component("project_files", move |ctx, w, cx| {
                    let st = s.clone();
                    cx.new(|cx| ProjectFilesPanel::new(ctx, st, w, cx)).into()
                });

                let s = studio.clone();
                ws.register_component("file_editor", move |ctx, w, cx| {
                    let st = s.clone();
                    cx.new(|cx| FileEditorPanel::new(ctx, st, w, cx)).into()
                });

                let s = studio.clone();
                ws.register_component("debugger", move |ctx, w, cx| {
                    let st = s.clone();
                    cx.new(|cx| DebuggerPanel::new(ctx, st, w, cx)).into()
                });

                let s = studio.clone();
                ws.register_component("preview", move |ctx, _w, cx| {
                    let st = s.clone();
                    cx.new(|cx| PreviewPanel::new(ctx, st, cx)).into()
                });

                let s = studio.clone();
                ws.register_component("inspector", move |ctx, w, cx| {
                    let st = s.clone();
                    cx.new(|cx| InspectorPanel::new(ctx, st, w, cx)).into()
                });

                let s = studio.clone();
                ws.register_component("state_inspector", move |ctx, _w, cx| {
                    let st = s.clone();
                    cx.new(|cx| StateInspectorPanel::new(ctx, st, cx)).into()
                });

                let s = studio.clone();
                ws.register_component("script_editor", move |ctx, w, cx| {
                    let st = s.clone();
                    cx.new(|cx| ScriptEditorPanel::new(ctx, st, w, cx)).into()
                });

                let s = studio.clone();
                ws.register_component("codegen", move |ctx, w, cx| {
                    let st = s.clone();
                    cx.new(|cx| CodegenPanel::new(ctx, st, w, cx)).into()
                });

                let s = studio.clone();
                ws.register_component("trace", move |ctx, _w, cx| {
                    let st = s.clone();
                    cx.new(|cx| TracePanel::new(ctx, st, cx)).into()
                });

                let s = studio.clone();
                ws.register_component("perf", move |ctx, _w, cx| {
                    let st = s.clone();
                    cx.new(|cx| PerfPanel::new(ctx, st, cx)).into()
                });

                let s = studio.clone();
                ws.register_component("console", move |ctx, w, cx| {
                    let st = s.clone();
                    cx.new(|cx| ConsolePanel::new(ctx, st, w, cx)).into()
                });

                let s = studio.clone();
                ws.register_component("terminal", move |ctx, w, cx| {
                    let st = s.clone();
                    cx.new(|cx| TerminalPanel::new(ctx, st, w, cx)).into()
                });

                let s = studio.clone();
                ws.register_component("settings", move |ctx, w, cx| {
                    let st = s.clone();
                    cx.new(|cx| SettingsPanel::new(ctx, st, w, cx)).into()
                });

                let plugin_panels: Vec<(String, String, String)> = {
                    let pm = studio.read(cx).plugin_manager.clone();
                    let guard = pm.lock().unwrap_or_else(|e| e.into_inner());
                    guard
                        .all_panels()
                        .into_iter()
                        .map(|(pid, p)| (pid.to_string(), p.id.clone(), p.title.clone()))
                        .collect()
                };
                for (pid, panel_id, _title) in &plugin_panels {
                    let s = studio.clone();
                    let p_id = pid.clone();
                    let pan_id = panel_id.clone();
                    let comp_key = format!("plugin:{pid}:{panel_id}");
                    ws.register_component(comp_key, move |ctx, w, cx| {
                        let st = s.clone();
                        let pid_c = p_id.clone();
                        let pan_c = pan_id.clone();
                        cx.new(|cx| PluginPanelView::new(ctx, st, pid_c, pan_c, w, cx))
                            .into()
                    });
                }

                let _ = ws.load_layout(studio_default_layout(), cx);

                for (pid, panel_id, title) in plugin_panels {
                    let target_stack = ws
                        .engine
                        .find_first_stack_with_component_type("inspector")
                        .or_else(|| ws.engine.get_all_stacks().into_iter().next());
                    let cfg = tul_core::ItemConfig::component(
                        format!("plugin:{pid}:{panel_id}"),
                        title,
                    );
                    ws.add_component(target_stack.as_ref(), cfg, cx);
                }
            });

            studio.update(cx, |s, cx| s.restore_pending_project_files(cx));

            {
                let st_studio = studio.clone();
                tul_studio::agent::register_state("studio", move |cx| {
                    let s = st_studio.read(cx);
                    serde_json::json!({
                        "project_root": s.project_root,
                        "status_text": s.status_text,
                        "last_error": s.last_error,
                        "is_connected": s.is_connected(),
                        "debug_status": s.debug_status,
                        "active_file_path": s.active_file_path,
                    })
                });

                let st_dbg = studio.clone();
                tul_studio::agent::register_state("debugger", move |cx| {
                    let s = st_dbg.read(cx);
                    let tail_start = s.debug_console.len().saturating_sub(50);
                    serde_json::json!({
                        "status": s.debug_status,
                        "sub_tab": s.debug_sub_tab,
                        "selected_thread": s.debug_selected_thread,
                        "selected_frame": s.debug_selected_frame,
                        "threads": s.debug_threads,
                        "frames": s.debug_frames,
                        "scopes": s.debug_scopes,
                        "watches": s.debug_watches,
                        "breakpoints_muted": s.debug_breakpoints_muted,
                        "console_tail": &s.debug_console[tail_start..],
                    })
                });

                let st_trace = studio.clone();
                tul_studio::agent::register_state("dap_trace", move |cx| {
                    let s = st_trace.read(cx);
                    let entries = s
                        .debug_session
                        .as_ref()
                        .map(|d| d.dap_trace())
                        .unwrap_or_default();
                    serde_json::to_value(entries).unwrap_or(serde_json::Value::Array(Vec::new()))
                });

                let st_act = studio.clone();
                tul_studio::agent::register_command("debugger.activate", move |_args, cx| {
                    st_act.update(cx, |s, cx| {
                        s.open_or_activate_panel("debugger", "Debugger", cx);
                        s.debug_sub_tab = DebugSubTab::Debugger;
                        cx.notify();
                    });
                    Ok(serde_json::json!({ "ok": true }))
                });

                let st_mock = studio.clone();
                tul_studio::agent::register_command("debugger.load_mock_state", move |args, cx| {
                    let summary = st_mock.update(cx, |s, cx| s.debug_load_mock_state(&args, cx));
                    Ok(summary)
                });

                let st_clr = studio.clone();
                tul_studio::agent::register_command("debugger.clear_state", move |_args, cx| {
                    st_clr.update(cx, |s, cx| s.debug_clear_mock_state(cx));
                    Ok(serde_json::json!({ "ok": true }))
                });

                let st_settings = studio.clone();
                tul_studio::agent::register_state("settings", move |cx| {
                    let s = st_settings.read(cx);
                    serde_json::to_value(&s.settings).unwrap_or(serde_json::Value::Null)
                });

                let st_pal_open = studio.clone();
                tul_studio::agent::register_command("palette.open", move |_args, cx| {
                    st_pal_open.update(cx, |s, cx| s.open_command_palette(cx));
                    Ok(serde_json::json!({ "ok": true }))
                });

                let st_pal_close = studio.clone();
                tul_studio::agent::register_command("palette.close", move |_args, cx| {
                    st_pal_close.update(cx, |s, cx| s.close_command_palette(cx));
                    Ok(serde_json::json!({ "ok": true }))
                });

                let st_set_open = studio.clone();
                tul_studio::agent::register_command("settings.open", move |_args, cx| {
                    st_set_open.update(cx, |s, cx| s.open_settings(cx));
                    Ok(serde_json::json!({ "ok": true }))
                });

                let st_plugins_state = studio.clone();
                tul_studio::agent::register_state("plugins", move |cx| {
                    let pm = st_plugins_state.read(cx).plugin_manager.clone();
                    let guard = pm.lock().unwrap_or_else(|e| e.into_inner());
                    let plugins: Vec<_> = guard
                        .plugins
                        .values()
                        .map(|inst| {
                            let m = inst.manifest();
                            serde_json::json!({
                                "id": m.id,
                                "name": m.name,
                                "version": m.version,
                                "panels": m.panels.iter().map(|p| &p.id).collect::<Vec<_>>(),
                            })
                        })
                        .collect();
                    let load_errors: std::collections::BTreeMap<String, String> = guard
                        .load_errors
                        .iter()
                        .map(|(k, v)| (k.display().to_string(), v.clone()))
                        .collect();
                    serde_json::json!({
                        "plugins": plugins,
                        "load_errors": load_errors,
                    })
                });

                let st_plugins_list = studio.clone();
                tul_studio::agent::register_command("plugins.list", move |_args, cx| {
                    let pm = st_plugins_list.read(cx).plugin_manager.clone();
                    let guard = pm.lock().unwrap_or_else(|e| e.into_inner());
                    let plugins: Vec<_> = guard
                        .plugins
                        .values()
                        .map(|inst| {
                            let m = inst.manifest();
                            serde_json::json!({
                                "id": m.id,
                                "name": m.name,
                                "version": m.version,
                                "panels": m.panels.iter().map(|p| &p.id).collect::<Vec<_>>(),
                            })
                        })
                        .collect();
                    let load_errors: std::collections::BTreeMap<String, String> = guard
                        .load_errors
                        .iter()
                        .map(|(k, v)| (k.display().to_string(), v.clone()))
                        .collect();
                    Ok(serde_json::json!({
                        "plugins": plugins,
                        "load_errors": load_errors,
                    }))
                });

                let st_plugins_reload = studio.clone();
                let ws_plugins_reload = workspace.clone();
                tul_studio::agent::register_command("plugins.reload", move |args, cx| {
                    let plugin_id = args
                        .get("plugin_id")
                        .and_then(serde_json::Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(ToString::to_string);
                    let reset_state = args
                        .get("reset_state")
                        .and_then(serde_json::Value::as_bool)
                        .unwrap_or(false);
                    let report = st_plugins_reload
                        .update(cx, |s, cx| {
                            s.reload_plugins(plugin_id.as_deref(), reset_state, cx)
                        })?;
                    ws_plugins_reload.update(cx, |ws, _cx| {
                        for entry in &report.reloaded {
                            for panel_id in &entry.panels {
                                let st = st_plugins_reload.clone();
                                let pid_c = entry.id.clone();
                                let pan_c = panel_id.clone();
                                let comp_key = format!("plugin:{}:{panel_id}", entry.id);
                                ws.register_component(comp_key, move |ctx, w, cx| {
                                    let st_inner = st.clone();
                                    let pid_inner = pid_c.clone();
                                    let pan_inner = pan_c.clone();
                                    cx.new(|cx| {
                                        PluginPanelView::new(
                                            ctx, st_inner, pid_inner, pan_inner, w, cx,
                                        )
                                    })
                                    .into()
                                });
                            }
                        }
                    });
                    serde_json::to_value(&report).map_err(|e| e.to_string())
                });

                let st_term_state = studio.clone();
                tul_studio::agent::register_state("terminal", move |cx| {
                    let tm = st_term_state.read(cx).terminal_manager.clone();
                    let guard = tm.lock().unwrap_or_else(|e| e.into_inner());
                    guard.snapshot_json()
                });

                let st_rc_state = studio.clone();
                tul_studio::agent::register_state("run_configs", move |cx| {
                    let rc = &st_rc_state.read(cx).run_configs;
                    serde_json::to_value(rc).unwrap_or(serde_json::Value::Null)
                });

                let st_term_new = studio.clone();
                tul_studio::agent::register_command("terminal.new", move |_args, cx| {
                    let id = st_term_new.update(cx, |s, cx| s.spawn_terminal_shell(cx))?;
                    Ok(serde_json::json!({ "id": id }))
                });

                let st_term_send = studio.clone();
                tul_studio::agent::register_command("terminal.send", move |args, cx| {
                    let line = args
                        .get("line")
                        .and_then(serde_json::Value::as_str)
                        .ok_or_else(|| "Missing required `line`".to_string())?;
                    let tm = st_term_send.read(cx).terminal_manager.clone();
                    let guard = tm.lock().map_err(|_| "Terminal lock poisoned".to_string())?;
                    let session = if let Some(id) = args.get("id").and_then(serde_json::Value::as_str) {
                        guard.session_by_id(id)
                    } else {
                        guard.active_session()
                    }
                    .ok_or_else(|| "No matching terminal session".to_string())?;
                    session.send_line(line)?;
                    Ok(serde_json::json!({ "ok": true, "id": session.id }))
                });

                let st_rc_list = studio.clone();
                tul_studio::agent::register_command("run_config.list", move |_args, cx| {
                    let rc = &st_rc_list.read(cx).run_configs;
                    serde_json::to_value(rc).map_err(|e| e.to_string())
                });

                let st_rc_run = studio.clone();
                tul_studio::agent::register_command("run_config.run", move |args, cx| {
                    let id = args
                        .get("id")
                        .and_then(serde_json::Value::as_str)
                        .ok_or_else(|| "Missing required `id`".to_string())?;
                    let launched = st_rc_run.update(cx, |s, cx| s.run_configuration(id, cx))?;
                    Ok(serde_json::json!({ "launched": launched }))
                });

                let st_plg_trace = studio.clone();
                tul_studio::agent::register_command("plugins.trace", move |args, cx| {
                    let pid = args
                        .get("plugin_id")
                        .and_then(serde_json::Value::as_str)
                        .ok_or_else(|| "Missing required `plugin_id`".to_string())?;
                    let pm = st_plg_trace.read(cx).plugin_manager.clone();
                    let mut guard = pm.lock().map_err(|_| "Plugin lock poisoned".to_string())?;
                    let inst = guard
                        .plugins
                        .get_mut(pid)
                        .ok_or_else(|| format!("Plugin `{pid}` not found"))?;
                    if let Some(en) = args.get("enable").and_then(serde_json::Value::as_bool) {
                        inst.set_debug_enabled(en);
                    }
                    if let Some(brk) = args
                        .get("break_on_host_error")
                        .and_then(serde_json::Value::as_bool)
                    {
                        inst.set_break_on_host_error(brk);
                    }
                    if let Some(rec) = args
                        .get("record_events")
                        .and_then(serde_json::Value::as_bool)
                    {
                        inst.set_record_events(rec);
                    }
                    if args.get("clear").and_then(serde_json::Value::as_bool) == Some(true) {
                        inst.clear_debug_trace();
                    }
                    let snap = inst.inspect_snapshot();
                    serde_json::to_value(&snap.recent_traces).map_err(|e| e.to_string())
                });

                let st_plg_inspect = studio.clone();
                tul_studio::agent::register_command("plugins.inspect", move |args, cx| {
                    let pid = args
                        .get("plugin_id")
                        .and_then(serde_json::Value::as_str)
                        .ok_or_else(|| "Missing required `plugin_id`".to_string())?;
                    let pm = st_plg_inspect.read(cx).plugin_manager.clone();
                    let guard = pm.lock().map_err(|_| "Plugin lock poisoned".to_string())?;
                    let inst = guard
                        .plugins
                        .get(pid)
                        .ok_or_else(|| format!("Plugin `{pid}` not found"))?;
                    let snap = inst.inspect_snapshot();
                    serde_json::to_value(&snap).map_err(|e| e.to_string())
                });

                let st_plg_replay = studio.clone();
                tul_studio::agent::register_command("plugins.replay_event", move |args, cx| {
                    let pid = args
                        .get("plugin_id")
                        .and_then(serde_json::Value::as_str)
                        .ok_or_else(|| "Missing required `plugin_id`".to_string())?;
                    let pm = st_plg_replay.read(cx).plugin_manager.clone();
                    let mut guard = pm.lock().map_err(|_| "Plugin lock poisoned".to_string())?;
                    let inst = guard
                        .plugins
                        .get_mut(pid)
                        .ok_or_else(|| format!("Plugin `{pid}` not found"))?;
                    let replayed = if let Some(ev_val) = args.get("event") {
                        let ev: tul_plugin_abi::UiEvent = serde_json::from_value(ev_val.clone())
                            .map_err(|e| format!("Invalid UiEvent: {e}"))?;
                        inst.replay_events(&[ev])?
                    } else {
                        let events = inst.inspect_snapshot().recorded_events;
                        inst.replay_events(&events)?
                    };
                    let snap = inst.inspect_snapshot();
                    Ok(serde_json::json!({ "replayed": replayed, "snapshot": snap }))
                });

                let st_plg_native = studio.clone();
                tul_studio::agent::register_command("plugins.debug_native", move |args, cx| {
                    let pid = args
                        .get("plugin_id")
                        .and_then(serde_json::Value::as_str)
                        .ok_or_else(|| "Missing required `plugin_id`".to_string())?
                        .to_string();
                    st_plg_native.update(cx, |s, cx| {
                        s.build_and_debug_native_plugin(&pid, cx);
                    });
                    Ok(serde_json::json!({ "ok": true, "plugin_id": pid }))
                });

                let st_plg_native_sb = studio.clone();
                tul_studio::agent::register_command(
                    "plugins.debug_native_sandbox",
                    move |args, cx| {
                        let pid = args
                            .get("plugin_id")
                            .and_then(serde_json::Value::as_str)
                            .ok_or_else(|| "Missing required `plugin_id`".to_string())?
                            .to_string();
                        st_plg_native_sb.update(cx, |s, cx| {
                            s.build_and_debug_native_plugin_in_sandbox(&pid, cx);
                        });
                        Ok(serde_json::json!({ "ok": true, "plugin_id": pid }))
                    },
                );
            }

            let bounds = WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(1440.0), px(900.0)),
                cx,
            ));
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(bounds),
                    titlebar: Some(TitlebarOptions {
                        title: Some("TulStudio — GPUI Playwright Sandbox".into()),
                        ..Default::default()
                    }),
                    focus: true,
                    show: true,
                    ..Default::default()
                },
                cx,
                |window, cx| {
                    cx.new(|cx| StudioRootView::new(workspace.clone(), studio.clone(), window, cx))
                },
            )
            .expect("Failed to open TulStudio window");

            cx.activate(true);
        });
}
