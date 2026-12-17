use gpui_kit::assets::IconName;
use gpui_kit::base::TestTextExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::tag::Tag;
use gpui_kit::component::{Disableable as _, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    div, px, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, TestSupportExt as _,
    Window,
};
use tul_gpui::ComponentContext;

use crate::protocol::AgentMode;
use crate::studio::panels::{panel_toolbar, section_heading, segmented_item, segmented_track};
use crate::studio::state::{StudioState, VIEWPORT_PRESETS};

pub struct LauncherPanel {
    ctx: ComponentContext,
    studio: Entity<StudioState>,
    program_input: Entity<InputState>,
    args_input: Entity<InputState>,
    cwd_input: Entity<InputState>,
    width_input: Entity<InputState>,
    height_input: Entity<InputState>,
    synced_dims: (f32, f32),
    synced_program_rev: u64,
    show_advanced_target: bool,
}

impl LauncherPanel {
    pub fn new(
        ctx: ComponentContext,
        studio: Entity<StudioState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (devtools_domain, chrome_domain) = {
            let st = studio.read(cx);
            (st.devtools_domain.clone(), st.chrome_domain.clone())
        };
        cx.observe(&devtools_domain, |_, _, cx| cx.notify()).detach();
        cx.observe(&chrome_domain, |_, _, cx| cx.notify()).detach();

        let (prog, prog_rev, args, cwd, vw, vh) = {
            let s = studio.read(cx);
            (
                s.custom_program.clone(),
                s.program_revision,
                s.custom_args.clone(),
                s.custom_cwd.clone(),
                s.viewport_w,
                s.viewport_h,
            )
        };

        let show_advanced_target = !args.trim().is_empty() || !cwd.trim().is_empty();

        let program_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("/path/to/binary or cargo-bin")
                .default_value(prog)
        });
        let args_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("CLI arguments (space separated)")
                .default_value(args)
        });
        let cwd_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Optional working directory")
                .default_value(cwd)
        });
        let width_input = cx.new(|cx| InputState::new(window, cx).default_value(format!("{vw:.0}")));
        let height_input =
            cx.new(|cx| InputState::new(window, cx).default_value(format!("{vh:.0}")));

        let st_prog = studio.clone();
        cx.subscribe(&program_input, move |_, state, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                let val = state.read(cx).value().to_string();
                st_prog.update(cx, |s, _| s.custom_program = val);
            }
        })
        .detach();

        let st_args = studio.clone();
        cx.subscribe(&args_input, move |_, state, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                let val = state.read(cx).value().to_string();
                st_args.update(cx, |s, _| s.custom_args = val);
            }
        })
        .detach();

        let st_cwd = studio.clone();
        cx.subscribe(&cwd_input, move |_, state, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                let val = state.read(cx).value().to_string();
                st_cwd.update(cx, |s, _| s.custom_cwd = val);
            }
        })
        .detach();

        Self {
            ctx,
            studio,
            program_input,
            args_input,
            cwd_input,
            width_input,
            height_input,
            synced_dims: (vw, vh),
            synced_program_rev: prog_rev,
            show_advanced_target,
        }
    }

    fn apply_custom_resize(&mut self, cx: &mut Context<Self>) {
        let w = self
            .width_input
            .read(cx)
            .value()
            .trim()
            .parse::<f32>()
            .ok()
            .filter(|&v| v >= 200.0);
        let h = self
            .height_input
            .read(cx)
            .value()
            .trim()
            .parse::<f32>()
            .ok()
            .filter(|&v| v >= 200.0);
        if let (Some(w), Some(h)) = (w, h) {
            self.synced_dims = (w, h);
            self.studio
                .update(cx, |s, cx| s.resize_viewport(w, h, cx));
        }
    }
}

impl Render for LauncherPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.ctx.theme(cx);
        let _current_theme_id = self.ctx.theme_id(cx);

        let (
            custom_program,
            program_rev,
            vw,
            vh,
            status_text,
            last_error,
            is_busy,
            is_running_script,
            is_connected,
            is_debugging,
            launch_with_debugger,
            debug_stop_on_entry,
            agent_mode,
            app_info,
        ) = {
            let s = self.studio.read(cx);
            (
                s.custom_program.clone(),
                s.program_revision,
                s.viewport_w,
                s.viewport_h,
                s.status_text.clone(),
                s.last_error.clone(),
                s.is_busy,
                s.is_running_script,
                s.is_connected(),
                s.debug_status.is_active(),
                s.launch_with_debugger,
                s.debug_stop_on_entry,
                s.agent_mode,
                s.session
                    .as_ref()
                    .map(|sess| (sess.app_name().to_string(), sess.app_pid(), sess.listen_addr().to_string())),
            )
        };

        if program_rev != self.synced_program_rev {
            self.synced_program_rev = program_rev;
            self.program_input
                .update(cx, |s, cx| s.set_value(custom_program, window, cx));
        }

        if (self.synced_dims.0 - vw).abs() > 0.5 || (self.synced_dims.1 - vh).abs() > 0.5 {
            self.synced_dims = (vw, vh);
            self.width_input
                .update(cx, |s, cx| s.set_value(format!("{vw:.0}"), window, cx));
            self.height_input
                .update(cx, |s, cx| s.set_value(format!("{vh:.0}"), window, cx));
        }

        let status_tag = if is_running_script {
            Tag::warning().outline().child("Running Script")
        } else if is_busy {
            Tag::info().outline().child("Working")
        } else if is_connected && is_debugging {
            Tag::success().outline().child("Connected · Debug")
        } else if is_debugging {
            Tag::info().outline().child("Debugging")
        } else if is_connected {
            Tag::success().outline().child("Connected")
        } else {
            Tag::secondary().outline().child("Disconnected")
        };

        let status_dot_color = if is_running_script {
            theme.accent_hover
        } else if is_busy {
            theme.accent
        } else if is_connected || is_debugging {
            theme.success
        } else {
            theme.text_secondary
        };

        let mut root = div()
            .id("tul-studio-launcher-scroll")
            .test_support()
            .flex_1()
            .w_full()
            .min_w_0()
            .min_h_0()
            .p(px(10.0))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .text_color(theme.text_primary);

        // Header + unified connection status card
        let mut status_card = div()
            .id("studio-launcher-status")
            .test_support()
            .flex_none()
            .w_full()
            .px(px(10.0))
            .py(px(8.0))
            .rounded(px(6.0))
            .bg(theme.bg_base)
            .border_1()
            .border_color(if is_connected {
                theme.accent
            } else {
                theme.border
            })
            .flex()
            .flex_col()
            .gap(px(3.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(7.0))
                    .child(
                        div()
                            .w(px(7.0))
                            .h(px(7.0))
                            .rounded(px(4.0))
                            .flex_none()
                            .bg(status_dot_color),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(11.5))
                            .font_weight(FontWeight::MEDIUM)
                            .test_text(status_text.clone())
                            .child(status_text),
                    ),
            );

        if let Some((_name, pid, addr)) = app_info {
            status_card = status_card.child(
                div()
                    .pl(px(14.0))
                    .text_size(px(10.5))
                    .font_family(theme.mono_font_family.clone())
                    .text_color(theme.text_secondary)
                    .child(format!("PID {pid} · {addr}")),
            );
        }

        root = root.child(status_card);

        if let Some(err) = last_error {
            root = root.child(
                div()
                    .id("studio-launcher-error")
                    .test_support()
                    .flex_none()
                    .w_full()
                    .p(px(9.0))
                    .rounded(px(6.0))
                    .bg(theme.bg_base)
                    .border_1()
                    .border_color(theme.danger)
                    .text_size(px(11.0))
                    .text_color(theme.danger)
                    .child(div().test_text(err.clone()).child(err)),
            );
        }

        // Target application + session controls card
        let st_browse = self.studio.clone();
        let st_self = self.studio.clone();
        let st_dbg_chk = self.studio.clone();
        let st_stop_entry_chk = self.studio.clone();
        let st_launch = self.studio.clone();
        let st_restart = self.studio.clone();
        let st_stop = self.studio.clone();
        let can_stop = is_connected || is_debugging;
        let show_adv = self.show_advanced_target;

        let mut target_section = div()
            .flex_none()
            .w_full()
            .p(px(10.0))
            .rounded(px(6.0))
            .bg(theme.bg_base)
            .border_1()
            .border_color(theme.border)
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(6.0))
                    .child(section_heading("TARGET APPLICATION", &theme))
                    .child(
                        Button::new("studio-btn-use-self")
                            .ghost()
                            .xsmall()
                            .label("Use TulStudio")
                            .tooltip("Target TulStudio itself for dogfooding")
                            .on_click(move |_, _, cx| {
                                st_self.update(cx, |s, cx| s.reset_target_to_self(cx));
                            }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(5.0))
                    .child(div().flex_1().min_w_0().child(Input::new(&self.program_input).xsmall()))
                    .child(
                        Button::new("studio-btn-browse-app")
                            .outline()
                            .xsmall()
                            .icon(IconName::FolderOpen)
                            .label("Browse")
                            .tooltip("Browse executable or .app bundle (⌘⇧O)")
                            .on_click(move |_, _, cx| {
                                StudioState::open_target_app_dialog(st_browse.clone(), cx);
                            }),
                    ),
            )
            .child(
                div().flex().flex_row().child(
                    Button::new("studio-btn-toggle-advanced")
                        .ghost()
                        .xsmall()
                        .icon(if show_adv {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })
                        .label("Arguments & Working Dir")
                        .tooltip("Show or hide custom executable CLI arguments and working directory")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.show_advanced_target = !this.show_advanced_target;
                            cx.notify();
                        })),
                ),
            );

        if show_adv {
            target_section = target_section
                .child(Label::new("Arguments (optional)").text_xs())
                .child(Input::new(&self.args_input).xsmall())
                .child(Label::new("Working Dir (optional)").text_xs())
                .child(Input::new(&self.cwd_input).xsmall());
        }

        target_section = target_section
            .child(
                div().pt(px(2.0)).child(
                    Checkbox::new("studio-chk-launch-debugger")
                        .label("Launch with Debugger (lldb-dap)")
                        .checked(launch_with_debugger)
                        .on_click(move |checked: &bool, _, cx| {
                            st_dbg_chk.update(cx, |s, cx| {
                                s.launch_with_debugger = *checked;
                                s.save_project_workspace_state(Some(cx));
                                cx.notify();
                            });
                        }),
                ),
            )
            .when(launch_with_debugger, |d| {
                d.child(
                    div().pl(px(18.0)).child(
                        Checkbox::new("studio-chk-stop-on-entry")
                            .label("Pause on start (Stop on Entry)")
                            .checked(debug_stop_on_entry)
                            .on_click(move |checked: &bool, _, cx| {
                                st_stop_entry_chk.update(cx, |s, cx| {
                                    s.debug_stop_on_entry = *checked;
                                    s.save_project_workspace_state(Some(cx));
                                    cx.notify();
                                });
                            }),
                    ),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(5.0))
                    .child(
                        Button::new("studio-btn-launch")
                            .primary()
                            .small()
                            .flex_1()
                            .icon(if launch_with_debugger {
                                IconName::BugPlay
                            } else {
                                IconName::Play
                            })
                            .label(if launch_with_debugger {
                                if can_stop {
                                    "Relaunch Debug"
                                } else {
                                    "Debug"
                                }
                            } else if is_connected {
                                "Relaunch"
                            } else {
                                "Launch"
                            })
                            .tooltip(if launch_with_debugger {
                                "Launch or relaunch target attached to lldb-dap (⌘⇧D)"
                            } else {
                                "Launch or relaunch target application in sandbox (⌘L)"
                            })
                            .on_click(move |_, _, cx| {
                                st_launch.update(cx, |s, cx| s.launch(cx));
                            }),
                    )
                    .child(
                        Button::new("studio-btn-restart")
                            .outline()
                            .small()
                            .disabled(!can_stop)
                            .icon(IconName::RotateCcw)
                            .label("Restart")
                            .tooltip("Restart Sandbox Process")
                            .on_click(move |_, _, cx| {
                                st_restart.update(cx, |s, cx| s.restart(cx));
                            }),
                    )
                    .child(
                        Button::new("studio-btn-stop")
                            .danger()
                            .outline()
                            .small()
                            .disabled(!can_stop)
                            .icon(IconName::Square)
                            .label("Stop")
                            .tooltip("Stop Sandbox Process")
                            .on_click(move |_, _, cx| {
                                st_stop.update(cx, |s, cx| s.stop(cx));
                            }),
                    ),
            );

        root = root.child(target_section);

        // Agent Mode (segmented track)
        let modes = [
            ("Idle", AgentMode::Idle, IconName::Square),
            ("Pick", AgentMode::PickLocator, IconName::Pipette),
            ("Record", AgentMode::Record, IconName::Circle),
        ];
        let mut mode_track = segmented_track(&theme);
        for (idx, (label, mode, icon)) in modes.into_iter().enumerate() {
            let st_mode = self.studio.clone();
            let active = agent_mode == mode;
            let btn = segmented_item(
                SharedString::from(format!("studio-mode-{idx}")),
                label,
                Some(icon),
                active,
            )
            .flex_1();
            mode_track = mode_track.child(btn.on_click(move |_, _, cx| {
                st_mode.update(cx, |s, cx| s.set_agent_mode(mode, cx));
            }));
        }

        root = root.child(
            div()
                .flex_none()
                .w_full()
                .p(px(10.0))
                .rounded(px(6.0))
                .bg(theme.bg_base)
                .border_1()
                .border_color(theme.border)
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(section_heading("AGENT MODE", &theme))
                .child(mode_track),
        );

        // Viewport Presets + Custom Dimensions
        let mut vp_chips = div().flex().flex_row().flex_wrap().gap(px(4.0));
        for (idx, &(label, pw, ph)) in VIEWPORT_PRESETS.iter().enumerate() {
            let st_vp = self.studio.clone();
            let active = (vw - pw).abs() < 2.0 && (vh - ph).abs() < 2.0;
            let btn = Button::new(SharedString::from(format!("studio-vp-{idx}")))
                .xsmall()
                .label(label)
                .tooltip(format!("Resize sandbox window to {label}"));
            let btn = if active { btn.secondary() } else { btn.ghost() };
            vp_chips = vp_chips.child(btn.on_click(move |_, _, cx| {
                st_vp.update(cx, |s, cx| s.resize_viewport(pw, ph, cx));
            }));
        }

        root = root.child(
            div()
                .flex_none()
                .w_full()
                .p(px(10.0))
                .rounded(px(6.0))
                .bg(theme.bg_base)
                .border_1()
                .border_color(theme.border)
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(section_heading("SANDBOX VIEWPORT", &theme))
                .child(vp_chips)
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(5.0))
                        .child(div().flex_1().min_w(px(52.0)).child(Input::new(&self.width_input).xsmall()))
                        .child(Label::new("×").text_xs())
                        .child(div().flex_1().min_w(px(52.0)).child(Input::new(&self.height_input).xsmall()))
                        .child(
                            Button::new("studio-btn-resize")
                                .outline()
                                .xsmall()
                                .label("Apply")
                                .tooltip("Apply custom viewport width and height to running sandbox")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.apply_custom_resize(cx);
                                })),
                        ),
                ),
        );

        // Quick Actions
        let st_snap = self.studio.clone();
        let st_shot = self.studio.clone();
        let st_run = self.studio.clone();
        root = root.child(
            div()
                .flex_none()
                .w_full()
                .p(px(10.0))
                .rounded(px(6.0))
                .bg(theme.bg_base)
                .border_1()
                .border_color(theme.border)
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(section_heading("QUICK ACTIONS", &theme))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(6.0))
                        .child(
                            Button::new("studio-btn-refresh")
                                .outline()
                                .xsmall()
                                .flex_1()
                                .disabled(!is_connected)
                                .icon(IconName::Scan)
                                .label("Refresh")
                                .tooltip("Capture DOM snapshot and screenshot")
                                .on_click(move |_, _, cx| {
                                    st_snap.update(cx, |s, cx| s.refresh_snapshot_and_screenshot(cx));
                                }),
                        )
                        .child(
                            Button::new("studio-btn-shot")
                                .outline()
                                .xsmall()
                                .flex_1()
                                .disabled(!is_connected)
                                .icon(IconName::Image)
                                .label("Screenshot")
                                .tooltip("Capture latest PNG frame")
                                .on_click(move |_, _, cx| {
                                    st_shot.update(cx, |s, cx| s.take_screenshot(cx));
                                }),
                        ),
                )
                .child(
                    Button::new("studio-btn-run-script")
                        .secondary()
                        .small()
                        .w_full()
                        .icon(IconName::Play)
                        .label("Run Active Script")
                        .tooltip("Execute active TypeScript or JSON test (⌘R)")
                        .on_click(move |_, _, cx| {
                            st_run.update(cx, |s, cx| s.run_active_script(cx));
                        }),
                ),
        );

        // Sandbox Views (open Live Preview, Test Script, Codegen in center stack)
        let st_open_preview = self.studio.clone();
        let st_open_script = self.studio.clone();
        let st_open_codegen = self.studio.clone();
        let st_open_trace = self.studio.clone();
        let st_open_perf = self.studio.clone();
        let st_open_console = self.studio.clone();
        root = root.child(
            div()
                .flex_none()
                .w_full()
                .p(px(10.0))
                .rounded(px(6.0))
                .bg(theme.bg_base)
                .border_1()
                .border_color(theme.border)
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(section_heading("SANDBOX VIEWS", &theme))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(4.0))
                        .child(
                            Button::new("studio-open-preview")
                                .outline()
                                .xsmall()
                                .icon(IconName::Eye)
                                .label("Live Preview")
                                .tooltip("Open Live Preview panel (⌘2)")
                                .on_click(move |_, _, cx| {
                                    st_open_preview.update(cx, |s, cx| {
                                        s.open_center_panel("preview", "Live Preview", cx);
                                    });
                                }),
                        )
                        .child(
                            Button::new("studio-open-script")
                                .outline()
                                .xsmall()
                                .icon(IconName::Code)
                                .label("Test Script")
                                .tooltip("Open E2E Test Script Editor panel (⌘3)")
                                .on_click(move |_, _, cx| {
                                    st_open_script.update(cx, |s, cx| {
                                        s.open_center_panel("script_editor", "Test Script", cx);
                                    });
                                }),
                        )
                        .child(
                            Button::new("studio-open-codegen")
                                .outline()
                                .xsmall()
                                .icon(IconName::Sparkles)
                                .label("Codegen")
                                .tooltip("Open Rust E2E Codegen panel")
                                .on_click(move |_, _, cx| {
                                    st_open_codegen.update(cx, |s, cx| {
                                        s.open_center_panel("codegen", "Codegen", cx);
                                    });
                                }),
                        )
                        .child(
                            Button::new("studio-open-trace")
                                .outline()
                                .xsmall()
                                .icon(IconName::ListChecks)
                                .label("Test Trace")
                                .tooltip("Open Test Execution Trace panel")
                                .on_click(move |_, _, cx| {
                                    st_open_trace.update(cx, |s, cx| {
                                        s.open_bottom_panel("trace", "Test Trace", cx);
                                    });
                                }),
                        )
                        .child(
                            Button::new("studio-open-perf")
                                .outline()
                                .xsmall()
                                .icon(IconName::Gauge)
                                .label("Performance")
                                .tooltip("Open Performance Profiler panel")
                                .on_click(move |_, _, cx| {
                                    st_open_perf.update(cx, |s, cx| {
                                        s.open_bottom_panel("perf", "Performance", cx);
                                    });
                                }),
                        )
                        .child(
                            Button::new("studio-open-console")
                                .outline()
                                .xsmall()
                                .icon(IconName::Terminal)
                                .label("Console")
                                .tooltip("Open Console & JS REPL panel (⌘5)")
                                .on_click(move |_, _, cx| {
                                    st_open_console.update(cx, |s, cx| {
                                        s.open_bottom_panel("console", "Console", cx);
                                    });
                                }),
                        ),
                ),
        );

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.bg_panel)
            .text_color(theme.text_primary)
            .child(
                panel_toolbar(&theme)
                    .child(section_heading("SANDBOX LAUNCHER", &theme))
                    .child(status_tag),
            )
            .child(root)
    }
}
