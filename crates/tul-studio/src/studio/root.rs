use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::Sizable as _;
use gpui_kit::{
    div, px, AppContext as _, Context, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Render, SharedString, Styled, Window,
};
use tul_gpui::{WorkspaceModel, WorkspaceView};
use tul_ui::{badge_pill, status_bar, v_divider, GAP_S};

use crate::studio::lsp::LspServerStatus;
use crate::studio::panels::CommandPaletteView;
use crate::studio::run_configs::RunConfigKind;
use crate::studio::state::StudioState;

pub struct StudioRootView {
    studio: gpui_kit::Entity<StudioState>,
    workspace_view: gpui_kit::Entity<WorkspaceView>,
    palette: gpui_kit::Entity<CommandPaletteView>,
    run_config_menu_open: bool,
}

impl StudioRootView {
    pub fn new(
        workspace: gpui_kit::Entity<WorkspaceModel>,
        studio: gpui_kit::Entity<StudioState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let chrome_domain = studio.read(cx).chrome_domain.clone();
        cx.observe(&chrome_domain, |_, _, cx| cx.notify()).detach();
        cx.observe(&studio, |_, _, cx| cx.notify()).detach();
        let workspace_view = cx.new(|cx| WorkspaceView::new(workspace, cx));
        let palette = cx.new(|cx| CommandPaletteView::new(studio.clone(), window, cx));
        Self {
            studio,
            workspace_view,
            palette,
            run_config_menu_open: false,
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
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (
            palette_open,
            theme,
            theme_label,
            project_name,
            status_text,
            active_file,
            is_connected,
            is_debugging,
            rust_status,
            ts_status,
            go_status,
            plugin_count,
            run_configs,
            is_sandbox_host,
            debug_plugin_id,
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
                s.is_connected(),
                s.debug_session.is_some(),
                s.lsp_rust_status.clone(),
                s.lsp_ts_status.clone(),
                s.lsp_go_status.clone(),
                plugin_count,
                s.run_configs.clone(),
                s.is_sandbox_host,
                s.debug_plugin_id.clone(),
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

        let mut right_controls = div()
            .flex_none()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(4.0))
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
                    .tooltip("Launch Target with Debugger (⌘⇧D)")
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
                .tooltip("Open Settings (⌘,)")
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
        let global_status = global_status
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .whitespace_nowrap()
                    .truncate()
                    .child(status_text),
            )
            .child(v_divider(&theme))
            .child(div().flex_none().whitespace_nowrap().child(lsp_summary))
            .child(v_divider(&theme))
            .child(div().flex_none().whitespace_nowrap().child(right_summary));

        let mut root = div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(theme.bg_base)
            .child(topbar)
            .child(middle)
            .child(global_status);

        if self.run_config_menu_open {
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
                .top(px(36.0))
                .right(px(130.0))
                .w(px(300.0))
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
                let mut item_btn =
                    Button::new(SharedString::from(format!("ide-run-cfg-item-{}", cfg.id)))
                        .xsmall()
                        .w_full()
                        .label(label);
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
        root
    }
}
