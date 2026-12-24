use std::path::PathBuf;

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::{App, AppContext as _};
use tul_gpui::register_keybindings;
use tul_studio::studio::commands::snapshot_base_keybindings;
use tul_studio::studio::debugger::DebugSubTab;
use tul_studio::studio::panels::PluginPanelView;
use tul_studio::studio::window_manager::{
    create_project_session, open_project_window, sync_theme_for_studio, StudioAppRegistry,
};
use tul_studio::studio::{bind_studio_menu_handlers, StudioState};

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

fn active_studio(fallback: &gpui_kit::Entity<StudioState>, cx: &App) -> gpui_kit::Entity<StudioState> {
    StudioAppRegistry::active_studio(cx).unwrap_or_else(|| fallback.clone())
}

fn main() {
    let cli = parse_cli_args();
    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(move |cx: &mut App| {
            gpui_kit::init(cx);
            tul_studio::agent::attach_if_env(cx);
            StudioAppRegistry::init(cx);
            Theme::change(ThemeMode::Dark, None, cx);
            register_keybindings(cx);
            tul_studio::studio::panels::terminal::register_terminal_keybindings(cx);
            tul_studio::studio::panels::command_palette::register_palette_keybindings(cx);
            snapshot_base_keybindings(cx);

            let session = create_project_session(None, cx);
            let studio = session.studio.clone();
            let workspace = session.workspace.clone();

            let (initial_settings, init_plugin_menus, init_plugin_panels) = {
                let s = studio.read(cx);
                let (pm, pp) = s.snapshot_plugin_menus_and_panels();
                (s.settings.clone(), pm, pp)
            };
            sync_theme_for_studio(&studio, cx);
            tul_studio::studio::apply_studio_keybindings_and_menus_with_context(
                &initial_settings,
                &init_plugin_menus,
                &init_plugin_panels,
                cx,
            );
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
                let studios = StudioAppRegistry::all_studios(cx);
                if studios.is_empty() {
                    studio_quit.update(cx, |s, cx| {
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
                async {}
            })
            .detach();

            {
                let st_studio = studio.clone();
                tul_studio::agent::register_state("studio", move |cx| {
                    let st = active_studio(&st_studio, cx);
                    let s = st.read(cx);
                    serde_json::json!({
                        "project_root": s.project_root,
                        "status_text": s.status_text,
                        "last_error": s.last_error,
                        "is_connected": s.is_connected(),
                        "debug_status": s.debug_status,
                        "active_file_path": s.active_file_path,
                        "pending_open_project": s.pending_open_project,
                        "window_count": StudioAppRegistry::window_count(cx),
                    })
                });

                tul_studio::agent::register_command("studio.list_projects", move |_args, cx| {
                    let windows = StudioAppRegistry::window_count(cx);
                    let projects: Vec<_> = StudioAppRegistry::all_studios(cx)
                        .into_iter()
                        .map(|st| {
                            let s = st.read(cx);
                            serde_json::json!({
                                "project_root": s.project_root,
                                "active_file_path": s.active_file_path,
                            })
                        })
                        .collect();
                    Ok(serde_json::json!({
                        "window_count": windows,
                        "projects": projects,
                    }))
                });

                let st_req_open = studio.clone();
                tul_studio::agent::register_command(
                    "studio.request_open_project",
                    move |args, cx| {
                        let path = args
                            .get("path")
                            .and_then(serde_json::Value::as_str)
                            .ok_or_else(|| "Missing required `path`".to_string())?;
                        let st = active_studio(&st_req_open, cx);
                        st.update(cx, |s, cx| s.request_open_project(PathBuf::from(path), cx));
                        Ok(serde_json::json!({ "ok": true, "path": path }))
                    },
                );

                tul_studio::agent::register_command(
                    "studio.open_project_new_window",
                    move |args, cx| {
                        let path = args
                            .get("path")
                            .and_then(serde_json::Value::as_str)
                            .ok_or_else(|| "Missing required `path`".to_string())?;
                        let new_session = create_project_session(Some(PathBuf::from(path)), cx);
                        open_project_window(new_session, cx);
                        Ok(serde_json::json!({ "ok": true, "path": path }))
                    },
                );

                tul_studio::agent::register_command(
                    "studio.merge_all_project_windows",
                    move |_args, cx| {
                        let merged = StudioAppRegistry::merge_all_project_windows(cx);
                        Ok(serde_json::json!({
                            "merged": merged,
                            "window_count": StudioAppRegistry::window_count(cx),
                        }))
                    },
                );

                tul_studio::agent::register_command(
                    "studio.select_project_tab",
                    move |args, cx| {
                        let idx = args
                            .get("index")
                            .and_then(serde_json::Value::as_u64)
                            .ok_or_else(|| "Missing required `index`".to_string())?
                            as usize;
                        if let Some((handle, root)) = StudioAppRegistry::active_root_view(cx) {
                            let _ = handle.update(cx, |_, _, cx| {
                                root.update(cx, |r, cx| r.select_project_tab(idx, cx));
                            });
                            Ok(serde_json::json!({ "ok": true, "index": idx }))
                        } else {
                            Err("No active Studio window".to_string())
                        }
                    },
                );

                let st_dbg = studio.clone();
                tul_studio::agent::register_state("debugger", move |cx| {
                    let st = active_studio(&st_dbg, cx);
                    let s = st.read(cx);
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
                    let st = active_studio(&st_trace, cx);
                    let s = st.read(cx);
                    let entries = s
                        .debug_session
                        .as_ref()
                        .map(|d| d.dap_trace())
                        .unwrap_or_default();
                    serde_json::to_value(entries).unwrap_or(serde_json::Value::Array(Vec::new()))
                });

                let st_act = studio.clone();
                tul_studio::agent::register_command("debugger.activate", move |_args, cx| {
                    active_studio(&st_act, cx).update(cx, |s, cx| {
                        s.open_or_activate_panel("debugger", "Debugger", cx);
                        s.debug_sub_tab = DebugSubTab::Debugger;
                        cx.notify();
                    });
                    Ok(serde_json::json!({ "ok": true }))
                });

                let st_mock = studio.clone();
                tul_studio::agent::register_command("debugger.load_mock_state", move |args, cx| {
                    let summary = active_studio(&st_mock, cx)
                        .update(cx, |s, cx| s.debug_load_mock_state(&args, cx));
                    Ok(summary)
                });

                let st_clr = studio.clone();
                tul_studio::agent::register_command("debugger.clear_state", move |_args, cx| {
                    active_studio(&st_clr, cx).update(cx, |s, cx| s.debug_clear_mock_state(cx));
                    Ok(serde_json::json!({ "ok": true }))
                });

                let st_settings = studio.clone();
                tul_studio::agent::register_state("settings", move |cx| {
                    let st = active_studio(&st_settings, cx);
                    let s = st.read(cx);
                    serde_json::to_value(&s.settings).unwrap_or(serde_json::Value::Null)
                });

                let st_pal_open = studio.clone();
                tul_studio::agent::register_command("palette.open", move |_args, cx| {
                    active_studio(&st_pal_open, cx).update(cx, |s, cx| s.open_command_palette(cx));
                    Ok(serde_json::json!({ "ok": true }))
                });

                let st_pal_close = studio.clone();
                tul_studio::agent::register_command("palette.close", move |_args, cx| {
                    active_studio(&st_pal_close, cx)
                        .update(cx, |s, cx| s.close_command_palette(cx));
                    Ok(serde_json::json!({ "ok": true }))
                });

                let st_set_open = studio.clone();
                tul_studio::agent::register_command("settings.open", move |_args, cx| {
                    active_studio(&st_set_open, cx).update(cx, |s, cx| s.open_settings(cx));
                    Ok(serde_json::json!({ "ok": true }))
                });

                let st_plugins_state = studio.clone();
                tul_studio::agent::register_state("plugins", move |cx| {
                    let pm = active_studio(&st_plugins_state, cx)
                        .read(cx)
                        .plugin_manager
                        .clone();
                    let guard = pm.lock().unwrap_or_else(|e| e.into_inner());
                    let plugins: Vec<_> = guard
                        .plugins
                        .values()
                        .map(|inst| {
                            let m = inst.lock().unwrap_or_else(|e| e.into_inner()).manifest().clone();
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
                    let pm = active_studio(&st_plugins_list, cx)
                        .read(cx)
                        .plugin_manager
                        .clone();
                    let guard = pm.lock().unwrap_or_else(|e| e.into_inner());
                    let plugins: Vec<_> = guard
                        .plugins
                        .values()
                        .map(|inst| {
                            let m = inst.lock().unwrap_or_else(|e| e.into_inner()).manifest().clone();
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
                    let st_target = active_studio(&st_plugins_reload, cx);
                    let ws_target = st_target
                        .read(cx)
                        .workspace_entity()
                        .unwrap_or_else(|| ws_plugins_reload.clone());
                    let report = st_target.update(cx, |s, cx| {
                        s.reload_plugins(plugin_id.as_deref(), reset_state, cx)
                    })?;
                    ws_target.update(cx, |ws, _cx| {
                        for entry in &report.reloaded {
                            for panel_id in &entry.panels {
                                let st = st_target.clone();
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
                    let tm = active_studio(&st_term_state, cx)
                        .read(cx)
                        .terminal_manager
                        .clone();
                    let guard = tm.lock().unwrap_or_else(|e| e.into_inner());
                    guard.snapshot_json()
                });

                let st_rc_state = studio.clone();
                tul_studio::agent::register_state("run_configs", move |cx| {
                    let st = active_studio(&st_rc_state, cx);
                    let rc = &st.read(cx).run_configs;
                    serde_json::to_value(rc).unwrap_or(serde_json::Value::Null)
                });

                let st_term_new = studio.clone();
                tul_studio::agent::register_command("terminal.new", move |_args, cx| {
                    let id =
                        active_studio(&st_term_new, cx).update(cx, |s, cx| s.spawn_terminal_shell(cx))?;
                    Ok(serde_json::json!({ "id": id }))
                });

                let st_term_send = studio.clone();
                tul_studio::agent::register_command("terminal.send", move |args, cx| {
                    let line = args
                        .get("line")
                        .and_then(serde_json::Value::as_str)
                        .ok_or_else(|| "Missing required `line`".to_string())?;
                    let tm = active_studio(&st_term_send, cx)
                        .read(cx)
                        .terminal_manager
                        .clone();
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
                    let st = active_studio(&st_rc_list, cx);
                    let rc = &st.read(cx).run_configs;
                    serde_json::to_value(rc).map_err(|e| e.to_string())
                });

                let st_rc_run = studio.clone();
                tul_studio::agent::register_command("run_config.run", move |args, cx| {
                    let id = args
                        .get("id")
                        .and_then(serde_json::Value::as_str)
                        .ok_or_else(|| "Missing required `id`".to_string())?;
                    let launched = active_studio(&st_rc_run, cx)
                        .update(cx, |s, cx| s.run_configuration(id, cx))?;
                    Ok(serde_json::json!({ "launched": launched }))
                });

                let st_plg_trace = studio.clone();
                tul_studio::agent::register_command("plugins.trace", move |args, cx| {
                    let pid = args
                        .get("plugin_id")
                        .and_then(serde_json::Value::as_str)
                        .ok_or_else(|| "Missing required `plugin_id`".to_string())?;
                    let pm = active_studio(&st_plg_trace, cx)
                        .read(cx)
                        .plugin_manager
                        .clone();
                    let inst_arc = {
                        let guard = pm.lock().map_err(|_| "Plugin lock poisoned".to_string())?;
                        guard
                            .plugin_handle(pid)
                            .ok_or_else(|| format!("Plugin `{pid}` not found"))?
                    };
                    let mut inst = inst_arc
                        .lock()
                        .map_err(|_| "Plugin instance lock poisoned".to_string())?;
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
                    let pm = active_studio(&st_plg_inspect, cx)
                        .read(cx)
                        .plugin_manager
                        .clone();
                    let inst_arc = {
                        let guard = pm.lock().map_err(|_| "Plugin lock poisoned".to_string())?;
                        guard
                            .plugin_handle(pid)
                            .ok_or_else(|| format!("Plugin `{pid}` not found"))?
                    };
                    let inst = inst_arc
                        .lock()
                        .map_err(|_| "Plugin instance lock poisoned".to_string())?;
                    let snap = inst.inspect_snapshot();
                    serde_json::to_value(&snap).map_err(|e| e.to_string())
                });

                let st_plg_replay = studio.clone();
                tul_studio::agent::register_command("plugins.replay_event", move |args, cx| {
                    let pid = args
                        .get("plugin_id")
                        .and_then(serde_json::Value::as_str)
                        .ok_or_else(|| "Missing required `plugin_id`".to_string())?;
                    let pm = active_studio(&st_plg_replay, cx)
                        .read(cx)
                        .plugin_manager
                        .clone();
                    let inst_arc = {
                        let guard = pm.lock().map_err(|_| "Plugin lock poisoned".to_string())?;
                        guard
                            .plugin_handle(pid)
                            .ok_or_else(|| format!("Plugin `{pid}` not found"))?
                    };
                    let mut inst = inst_arc
                        .lock()
                        .map_err(|_| "Plugin instance lock poisoned".to_string())?;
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
                    active_studio(&st_plg_native, cx).update(cx, |s, cx| {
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
                        active_studio(&st_plg_native_sb, cx).update(cx, |s, cx| {
                            s.build_and_debug_native_plugin_in_sandbox(&pid, cx);
                        });
                        Ok(serde_json::json!({ "ok": true, "plugin_id": pid }))
                    },
                );
            }

            open_project_window(session, cx);
            cx.activate(true);
        });
}
