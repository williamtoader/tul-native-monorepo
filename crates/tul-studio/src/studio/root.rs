use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::Sizable as _;
use gpui_kit::{
    canvas, div, px, rgb, AppContext as _, Bounds, Context, FontWeight, InteractiveElement,
    IntoElement, KeyDownEvent, ParentElement, Pixels, Render, SharedString,
    StatefulInteractiveElement, Styled, Window,
};
use tul_gpui::{WorkspaceModel, WorkspaceView};
use tul_ui::{badge_pill, status_bar, v_divider, GAP_S};

use crate::studio::lsp::{LspKind, LspServerStatus};
use crate::studio::panels::CommandPaletteView;
use crate::studio::run_configs::RunConfigKind;
use crate::studio::state::StudioState;
use crate::studio::tooltip::{tooltip_destructive, tooltip_with_shortcut};

pub struct StudioRootView {
    studio: gpui_kit::Entity<StudioState>,
    workspace_view: gpui_kit::Entity<WorkspaceView>,
    palette: gpui_kit::Entity<CommandPaletteView>,
    run_config_menu_open: bool,
    run_config_btn_bounds: std::rc::Rc<std::cell::RefCell<Option<Bounds<Pixels>>>>,
}

impl StudioRootView {
    pub fn new(
        workspace: gpui_kit::Entity<WorkspaceModel>,
        studio: gpui_kit::Entity<StudioState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (chrome_domain, debug_domain, devtools_domain, editor_domain) = {
            let st = studio.read(cx);
            (
                st.chrome_domain.clone(),
                st.debug_domain.clone(),
                st.devtools_domain.clone(),
                st.editor_domain.clone(),
            )
        };
        cx.observe(&chrome_domain, |_, _, cx| cx.notify()).detach();
        cx.observe(&debug_domain, |_, _, cx| cx.notify()).detach();
        cx.observe(&devtools_domain, |_, _, cx| cx.notify()).detach();
        cx.observe(&editor_domain, |_, _, cx| cx.notify()).detach();
        let workspace_view = cx.new(|cx| WorkspaceView::new(workspace, cx));
        let palette = cx.new(|cx| CommandPaletteView::new(studio.clone(), window, cx));
        Self {
            studio,
            workspace_view,
            palette,
            run_config_menu_open: false,
            run_config_btn_bounds: std::rc::Rc::new(std::cell::RefCell::new(None)),
        }
    }
}

fn lsp_short_label(name: &str, status: &LspServerStatus) -> String {
    let state = match status {
        LspServerStatus::Stopped => "off",
        LspServerStatus::Starting => "starting",
        LspServerStatus::Ready(_) => "ready",
        LspServerStatus::Error(_) => "err",
        LspServerStatus::Unavailable(_) => "n/a",
    };
    format!("{name}:{state}")
}

impl Render for StudioRootView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (
            palette_open,
            theme,
            theme_label,
            project_name,
            status_text,
            active_file,
            active_editor_status,
            is_connected,
            is_debugging,
            rust_status,
            ts_status,
            go_status,
            active_lsp,
            lsp_manager,
            plugin_count,
            run_configs,
            is_sandbox_host,
            debug_plugin_id,
            active_context_menu,
            settings_snapshot,
        ) = {
            let s = self.studio.read(cx);
            let pname = s
                .project_root
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("workspace")
                .to_string();
            let active_file = s
                .active_file_path
                .as_ref()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
                .map(ToString::to_string);
            let active_lsp = s
                .active_file_path
                .as_ref()
                .and_then(|p| s.lsp_manager.resolve_language_for_path(p))
                .map(|(_, kind)| {
                    let st = match &kind {
                        LspKind::Rust => s.lsp_rust_status.clone(),
                        LspKind::TypeScript => s.lsp_ts_status.clone(),
                        LspKind::Go => s.lsp_go_status.clone(),
                        LspKind::Plugin(lang) => s
                            .lsp_plugin_statuses
                            .get(lang)
                            .cloned()
                            .unwrap_or(LspServerStatus::Stopped),
                    };
                    (kind, st)
                });
            let active_editor_status = s
                .active_editor_status
                .lock()
                .ok()
                .and_then(|g| g.clone());
            let plugin_count = s
                .plugin_manager
                .lock()
                .map(|g| g.plugins.len())
                .unwrap_or(0);
            let theme_label = s
                .active_plugin_theme
                .as_ref()
                .map(|t| t.name.clone())
                .unwrap_or_else(|| format!("{:?}", s.settings.theme_id()));
            (
                s.command_palette_open,
                s.effective_theme(),
                theme_label,
                pname,
                s.status_text.clone(),
                active_file,
                active_editor_status,
                s.is_connected(),
                s.debug_session.is_some(),
                s.lsp_rust_status.clone(),
                s.lsp_ts_status.clone(),
                s.lsp_go_status.clone(),
                active_lsp,
                s.lsp_manager.clone(),
                plugin_count,
                s.run_configs.clone(),
                s.is_sandbox_host,
                s.debug_plugin_id.clone(),
                s.active_context_menu.clone(),
                s.settings.clone(),
            )
        };

        let can_stop = is_connected || is_debugging;
        let active_cfg_label = run_configs
            .active_config()
            .map(|c| c.name.clone())
            .unwrap_or_else(|| "Select Run Config".to_string());
        let active_cfg_id = run_configs.active_config().map(|c| c.id.clone());

        let st_palette = self.studio.clone();
        let st_run = self.studio.clone();
        let st_debug = self.studio.clone();
        let st_stop = self.studio.clone();
        let st_settings_top = self.studio.clone();

        let btn_bounds_ref = self.run_config_btn_bounds.clone();
        let mut right_controls = div()
            .flex_none()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(4.0))
            .child(
                div()
                    .relative()
                    .flex_none()
                    .child(
                        canvas(
                            move |bounds, _w, _cx| {
                                *btn_bounds_ref.borrow_mut() = Some(bounds);
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .inset_0(),
                    )
                    .child(
                        Button::new("ide-topbar-run-config-selector")
                            .xsmall()
                            .outline()
                            .icon(IconName::ChevronDown)
                            .label(active_cfg_label.clone())
                            .tooltip("Select Active Run Configuration")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.run_config_menu_open = !this.run_config_menu_open;
                                cx.notify();
                            })),
                    ),
            )
            .child(
                Button::new("ide-topbar-run")
                    .xsmall()
                    .primary()
                    .icon(IconName::Play)
                    .label("Run")
                    .tooltip(format!("Run {active_cfg_label}"))
                    .on_click(move |_, _, cx| {
                        st_run.update(cx, |s, cx| {
                            let _ = s.run_active_configuration(cx);
                        });
                    }),
            )
            .child(
                Button::new("ide-topbar-debug")
                    .xsmall()
                    .outline()
                    .icon(IconName::BugPlay)
                    .label("Debug")
                    .tooltip(tooltip_with_shortcut(
                        "Launch Target with Debugger",
                        "sandbox.launch_debug",
                        &settings_snapshot,
                    ))
                    .on_click(move |_, _, cx| {
                        st_debug.update(cx, |s, cx| s.debug_active_context(cx));
                    }),
            );

        if can_stop {
            right_controls = right_controls.child(
                Button::new("ide-topbar-stop")
                    .xsmall()
                    .danger()
                    .outline()
                    .icon(IconName::Square)
                    .label("Stop")
                    .tooltip(tooltip_destructive(
                        "Stop Active Process",
                        "terminates running sandbox or debug session",
                        Some("sandbox.stop"),
                        &settings_snapshot,
                    ))
                    .on_click(move |_, _, cx| {
                        st_stop.update(cx, |s, cx| s.stop(cx));
                    }),
            );
        }

        right_controls = right_controls.child(
            Button::new("ide-topbar-settings")
                .xsmall()
                .ghost()
                .icon(IconName::Settings)
                .label("Settings")
                .tooltip(tooltip_with_shortcut(
                    "Open Settings",
                    "studio.open_settings",
                    &settings_snapshot,
                ))
                .on_click(move |_, _, cx| {
                    st_settings_top.update(cx, |s, cx| s.open_settings(cx));
                }),
        );

        let topbar = div()
            .id("ide-topbar")
            .flex_none()
            .w_full()
            .h(px(34.0))
            .px(px(10.0))
            .bg(theme.bg_panel)
            .border_b_1()
            .border_color(theme.border)
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(GAP_S))
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text_primary)
                            .child("TulStudio"),
                    )
                    .child(badge_pill(project_name, &theme)),
            )
            .child(
                div()
                    .flex_1()
                    .max_w(px(420.0))
                    .min_w(px(180.0))
                    .child(
                        Button::new("ide-topbar-palette")
                            .xsmall()
                            .outline()
                            .w_full()
                            .icon(IconName::Search)
                            .label("Search files & commands… (⌘⇧P)")
                            .tooltip(tooltip_with_shortcut(
                                "Open Command Palette",
                                "studio.command_palette",
                                &settings_snapshot,
                            ))
                            .on_click(move |_, _, cx| {
                                st_palette.update(cx, |s, cx| s.open_command_palette(cx));
                            }),
                    ),
            )
            .child(right_controls);

        let middle = div()
            .flex_1()
            .w_full()
            .min_w_0()
            .min_h_0()
            .child(self.workspace_view.clone());

        let show_go_lsp = !matches!(go_status, LspServerStatus::Stopped)
            || active_file
                .as_deref()
                .is_some_and(|f| f.ends_with(".go"));
        let lsp_summary = if show_go_lsp {
            format!(
                "{} · {} · {}",
                lsp_short_label("rust", &rust_status),
                lsp_short_label("ts", &ts_status),
                lsp_short_label("go", &go_status)
            )
        } else {
            format!(
                "{} · {}",
                lsp_short_label("rust", &rust_status),
                lsp_short_label("ts", &ts_status)
            )
        };
        let right_summary = match active_file {
            Some(f) => format!("{f} · Plugins: {plugin_count} · {theme_label}"),
            None => format!("Plugins: {plugin_count} · {theme_label}"),
        };

        let mut global_status = status_bar(&theme)
            .id("ide-global-status-bar")
            .w_full()
            .min_w_0()
            .overflow_hidden();
        if is_sandbox_host {
            let badge_label = match debug_plugin_id {
                Some(ref pid) => format!("SANDBOX IDE · {pid}"),
                None => "SANDBOX IDE".to_string(),
            };
            global_status = global_status
                .bg(gpui_kit::rgb(0xb91c1c))
                .border_color(gpui_kit::rgb(0x991b1b))
                .text_color(gpui_kit::rgb(0xffffff))
                .child(
                    div()
                        .flex_none()
                        .px(px(6.0))
                        .py(px(1.0))
                        .rounded(px(4.0))
                        .bg(gpui_kit::rgb(0x7f1d1d))
                        .font_weight(FontWeight::BOLD)
                        .whitespace_nowrap()
                        .child(badge_label),
                );
        }
        let status_tip = status_text.clone();
        let mut global_status = global_status.child(
            div()
                .id("ide-status-message")
                .flex_1()
                .min_w_0()
                .whitespace_nowrap()
                .truncate()
                .tooltip(move |w, cx| Tooltip::new(status_tip.clone()).build(w, cx))
                .child(status_text),
        );
        if let Some(ed_status) = active_editor_status {
            let ed_tip = format!("Active editor buffer: {ed_status}");
            global_status = global_status.child(v_divider(&theme)).child(
                div()
                    .id("ide-status-editor")
                    .flex_none()
                    .whitespace_nowrap()
                    .tooltip(move |w, cx| Tooltip::new(ed_tip.clone()).build(w, cx))
                    .child(ed_status),
            );
        }
        let lsp_tip = format!("Language server statuses: {lsp_summary}");
        let lsp_status_el: gpui_kit::AnyElement = match active_lsp {
            Some((kind, st)) => match st {
                LspServerStatus::Ready(name) => div()
                    .id("ide-status-lsp")
                    .flex_none()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(5.0))
                    .whitespace_nowrap()
                    .tooltip(move |w, cx| Tooltip::new(lsp_tip.clone()).build(w, cx))
                    .child(
                        div()
                            .w(px(6.0))
                            .h(px(6.0))
                            .rounded(px(3.0))
                            .bg(rgb(0x22c55e)),
                    )
                    .child(format!("LSP: {name}"))
                    .into_any_element(),
                LspServerStatus::Starting => div()
                    .id("ide-status-lsp")
                    .flex_none()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(5.0))
                    .whitespace_nowrap()
                    .tooltip(move |w, cx| Tooltip::new(lsp_tip.clone()).build(w, cx))
                    .child(
                        div()
                            .w(px(6.0))
                            .h(px(6.0))
                            .rounded(px(3.0))
                            .bg(theme.accent),
                    )
                    .child("LSP: Starting…")
                    .into_any_element(),
                LspServerStatus::Unavailable(ref msg) => {
                    let short = st.short_label();
                    let kind_retry = kind.clone();
                    let mgr_retry = lsp_manager.clone();
                    let mgr_install = lsp_manager.clone();
                    let tip = format!("{msg}\n{lsp_tip}");
                    let mut row = div()
                        .id("ide-status-lsp")
                        .flex_none()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(4.0))
                        .child(
                            Button::new("ide-status-lsp-retry-btn")
                                .ghost()
                                .xsmall()
                                .label(format!("LSP: {short} (Retry)"))
                                .tooltip(tip)
                                .on_click(move |_, _, _| {
                                    mgr_retry.retry(kind_retry.clone());
                                }),
                        );
                    if kind == LspKind::Rust {
                        row = row.child(
                            Button::new("ide-status-lsp-install-ra-btn")
                                .outline()
                                .xsmall()
                                .label("Install rust-analyzer")
                                .tooltip("Run `rustup component add rust-analyzer`")
                                .on_click(move |_, _, _| {
                                    mgr_install.install_rust_analyzer();
                                }),
                        );
                    }
                    row.into_any_element()
                }
                LspServerStatus::Error(ref msg) => {
                    let mgr_retry = lsp_manager.clone();
                    let tip = format!("{msg}\n{lsp_tip}");
                    div()
                        .id("ide-status-lsp")
                        .flex_none()
                        .child(
                            Button::new("ide-status-lsp-retry-btn")
                                .ghost()
                                .xsmall()
                                .text_color(theme.danger)
                                .label("LSP: Error (Retry)")
                                .tooltip(tip)
                                .on_click(move |_, _, _| {
                                    mgr_retry.retry(kind.clone());
                                }),
                        )
                        .into_any_element()
                }
                LspServerStatus::Stopped => div()
                    .id("ide-status-lsp")
                    .flex_none()
                    .whitespace_nowrap()
                    .tooltip(move |w, cx| Tooltip::new(lsp_tip.clone()).build(w, cx))
                    .child("LSP: Idle")
                    .into_any_element(),
            },
            None => div()
                .id("ide-status-lsp")
                .flex_none()
                .whitespace_nowrap()
                .tooltip(move |w, cx| Tooltip::new(lsp_tip.clone()).build(w, cx))
                .child(lsp_summary)
                .into_any_element(),
        };
        let right_tip = format!(
            "Workspace summary: {plugin_count} loaded plugin(s) · Active theme: {theme_label}"
        );
        let global_status = global_status
            .child(v_divider(&theme))
            .child(lsp_status_el)
            .child(v_divider(&theme))
            .child(
                div()
                    .id("ide-status-right")
                    .flex_none()
                    .whitespace_nowrap()
                    .tooltip(move |w, cx| Tooltip::new(right_tip.clone()).build(w, cx))
                    .child(right_summary),
            );

        let mut root = div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(theme.bg_base)
            .capture_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                let has_ctx_menu = this.studio.read(cx).active_context_menu.is_some();
                if has_ctx_menu {
                    match ev.keystroke.key.as_str() {
                        "escape" => {
                            this.studio.update(cx, |s, cx| s.close_context_menu(cx));
                            cx.stop_propagation();
                            return;
                        }
                        "down" => {
                            this.studio.update(cx, |s, cx| {
                                if let Some(ref mut cm) = s.active_context_menu {
                                    cm.move_focus(1);
                                    s.notify_chrome(cx);
                                }
                            });
                            cx.stop_propagation();
                            return;
                        }
                        "up" => {
                            this.studio.update(cx, |s, cx| {
                                if let Some(ref mut cm) = s.active_context_menu {
                                    cm.move_focus(-1);
                                    s.notify_chrome(cx);
                                }
                            });
                            cx.stop_propagation();
                            return;
                        }
                        "enter" => {
                            let act = this.studio.update(cx, |s, cx| {
                                let act = s
                                    .active_context_menu
                                    .as_ref()
                                    .and_then(|cm| cm.active_action());
                                s.close_context_menu(cx);
                                act
                            });
                            if let Some(cb) = act {
                                cb(window, cx);
                            }
                            cx.stop_propagation();
                            return;
                        }
                        _ => {}
                    }
                }
                if this.run_config_menu_open && ev.keystroke.key == "escape" {
                    this.run_config_menu_open = false;
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .child(topbar)
            .child(middle)
            .child(global_status);

        if self.run_config_menu_open {
            let vp = window.viewport_size();
            let vp_w = f32::from(vp.width).max(320.0);
            let popover_w = 300.0_f32;
            let (popover_left, popover_top) =
                if let Some(b) = *self.run_config_btn_bounds.borrow() {
                    let left = (f32::from(b.right()) - popover_w)
                        .clamp(8.0, (vp_w - popover_w - 8.0).max(8.0));
                    let top = f32::from(b.bottom()) + 4.0;
                    (left, top)
                } else {
                    ((vp_w - popover_w - 130.0).max(8.0), 36.0)
                };

            let mut menu = div()
                .id("ide-run-config-popover")
                .occlude()
                .on_scroll(|_, _, cx| {
                    cx.stop_propagation();
                })
                .on_mouse_down(gpui_kit::MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
                .absolute()
                .left(px(popover_left))
                .top(px(popover_top))
                .w(px(popover_w))
                .p(px(6.0))
                .rounded(px(8.0))
                .bg(theme.bg_panel)
                .border_1()
                .border_color(theme.border_active_stack)
                .shadow_lg()
                .flex()
                .flex_col()
                .gap(px(3.0))
                .child(
                    div()
                        .px(px(6.0))
                        .py(px(3.0))
                        .text_size(px(10.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text_secondary)
                        .child("RUN CONFIGURATIONS"),
                );

            for cfg in &run_configs.configs {
                let is_active = active_cfg_id.as_deref() == Some(cfg.id.as_str());
                let kind_badge = match cfg.kind {
                    RunConfigKind::Shell { .. } => "Shell",
                    RunConfigKind::Debug { .. } => "Debug",
                    RunConfigKind::DebugPlugin { .. } => "Plugin",
                    RunConfigKind::Compound { .. } => "Compound",
                };
                let cfg_id = cfg.id.clone();
                let st_pick = self.studio.clone();
                let label = if is_active {
                    format!("✓ {} [{kind_badge}]", cfg.name)
                } else {
                    format!("{} [{kind_badge}]", cfg.name)
                };
                let cfg_tip = format!("Select run configuration `{}` [{kind_badge}]", cfg.name);
                let mut item_btn =
                    Button::new(SharedString::from(format!("ide-run-cfg-item-{}", cfg.id)))
                        .xsmall()
                        .w_full()
                        .label(label)
                        .tooltip(cfg_tip);
                item_btn = if is_active {
                    item_btn.outline()
                } else {
                    item_btn.ghost()
                };
                menu = menu.child(item_btn.on_click(cx.listener(move |this, _, _, cx| {
                    this.run_config_menu_open = false;
                    st_pick.update(cx, |s, cx| s.set_active_run_config(&cfg_id, cx));
                    cx.notify();
                })));
            }

            let st_edit = self.studio.clone();
            menu = menu
                .child(div().w_full().h(px(1.0)).my(px(2.0)).bg(theme.border))
                .child(
                    Button::new("ide-run-cfg-edit")
                        .xsmall()
                        .ghost()
                        .w_full()
                        .icon(IconName::Settings)
                        .label("Edit Configurations…")
                        .tooltip("Open Run/Debug Configurations in Settings")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.run_config_menu_open = false;
                            st_edit.update(cx, |s, cx| s.open_run_configurations(cx));
                            cx.notify();
                        })),
                );

            root = root
                .child(
                    div()
                        .id("ide-run-config-backdrop")
                        .occlude()
                        .absolute()
                        .inset_0()
                        .on_scroll(|_, _, cx| {
                            cx.stop_propagation();
                        })
                        .on_mouse_down(
                            gpui_kit::MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                this.run_config_menu_open = false;
                                cx.notify();
                            }),
                        ),
                )
                .child(menu);
        }

        if palette_open {
            root = root.child(self.palette.clone());
        }
        if let Some(ctx_menu) = active_context_menu {
            let vp = window.viewport_size();
            let vp_w = f32::from(vp.width).max(200.0);
            let vp_h = f32::from(vp.height).max(200.0);
            let st_close = self.studio.clone();
            let on_close = std::rc::Rc::new(move |_w: &mut Window, cx: &mut gpui_kit::App| {
                st_close.update(cx, |s, cx| s.close_context_menu(cx));
            });
            root = root.child(tul_ui::render_context_menu(
                &ctx_menu,
                (vp_w, vp_h),
                &theme,
                on_close,
            ));
        }
        root
    }
}
