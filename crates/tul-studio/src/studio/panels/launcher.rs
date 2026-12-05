use gpui_kit::assets::IconName;
use gpui_kit::base::TestTextExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _, DropdownButton};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::PopupMenuItem;
use gpui_kit::component::separator::Separator;
use gpui_kit::component::tag::Tag;
use gpui_kit::component::{Disableable as _, Sizable as _};
use gpui_kit::{
    div, px, rgb, rgba, Anchor, AppContext, Context, Entity, FontWeight, InteractiveElement,
    IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled,
    TestSupportExt as _, Window,
};
use tul_gpui::{ComponentContext, ThemeId};

use crate::protocol::AgentMode;
use crate::studio::panels::{section_heading, segmented_item, segmented_track, sync_kit_theme};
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
        cx.observe(&studio, |_, _, cx| cx.notify()).detach();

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
        let current_theme_id = self.ctx.theme_id(cx);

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
        } else if is_connected {
            Tag::success().outline().child("Connected")
        } else {
            Tag::secondary().outline().child("Disconnected")
        };

        let status_dot_color = if is_running_script {
            rgb(0xf59e0b).into()
        } else if is_busy {
            theme.accent
        } else if is_connected {
            rgb(0x22c55e).into()
        } else {
            theme.text_secondary
        };

        let mut root = div()
            .id("tul-studio-launcher-scroll")
            .test_support()
            .size_full()
            .p(px(12.0))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .text_color(theme.text_primary);

        // Header + unified connection status card
        let mut status_card = div()
            .id("studio-launcher-status")
            .test_support()
            .px(px(9.0))
            .py(px(7.0))
            .rounded(px(6.0))
            .bg(if is_connected {
                rgba(0x22c55e10).into()
            } else {
                theme.bg_tab
            })
            .border_1()
            .border_color(if is_connected {
                rgba(0x22c55e38).into()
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
                    .child(format!("PID {pid} • {addr}")),
            );
        }

        root = root.child(
            div()
                .flex()
                .flex_col()
                .gap(px(7.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(16.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.accent)
                                .child("TulStudio"),
                        )
                        .child(status_tag),
                )
                .child(status_card),
        );

        if let Some(err) = last_error {
            root = root.child(
                div()
                    .id("studio-launcher-error")
                    .test_support()
                    .p(px(8.0))
                    .rounded(px(6.0))
                    .bg(rgba(0xef444418))
                    .border_1()
                    .border_color(rgba(0xef444455))
                    .text_size(px(11.0))
                    .text_color(rgb(0xfca5a5))
                    .child(div().test_text(err.clone()).child(err)),
            );
        }

        root = root.child(Separator::horizontal());

        // Target application picker
        let st_browse = self.studio.clone();
        let st_self = self.studio.clone();
        let show_adv = self.show_advanced_target;
        let mut target_section = div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(section_heading("TARGET APPLICATION", &theme))
                    .child(
                        Button::new("studio-btn-use-self")
                            .outline()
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
                            .tooltip("Browse executable or .app bundle (⌘⇧O)")
                            .on_click(move |_, _, cx| {
                                StudioState::open_target_app_dialog(st_browse.clone(), cx);
                            }),
                    ),
            )
            .child(
                Button::new("studio-btn-toggle-advanced")
                    .ghost()
                    .xsmall()
                    .icon(if show_adv {
                        IconName::ChevronDown
                    } else {
                        IconName::ChevronRight
                    })
                    .label("Arguments & Working Dir")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.show_advanced_target = !this.show_advanced_target;
                        cx.notify();
                    })),
            );

        if show_adv {
            target_section = target_section
                .child(Label::new("Arguments (optional)").text_xs())
                .child(Input::new(&self.args_input).xsmall())
                .child(Label::new("Working Dir (optional)").text_xs())
                .child(Input::new(&self.cwd_input).xsmall());
        }

        root = root.child(target_section);

        // Launch / Restart / Stop (Launch is the sole primary CTA in the sidebar)
        let st_launch = self.studio.clone();
        let st_restart = self.studio.clone();
        let st_stop = self.studio.clone();
        root = root.child(
            div()
                .flex()
                .flex_row()
                .gap(px(6.0))
                .child(
                    Button::new("studio-btn-launch")
                        .primary()
                        .small()
                        .flex_1()
                        .icon(IconName::Play)
                        .label(if is_connected { "Relaunch" } else { "Launch" })
                        .on_click(move |_, _, cx| {
                            st_launch.update(cx, |s, cx| s.launch(cx));
                        }),
                )
                .child(
                    Button::new("studio-btn-restart")
                        .outline()
                        .small()
                        .disabled(!is_connected)
                        .icon(IconName::RotateCcw)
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
                        .disabled(!is_connected)
                        .icon(IconName::Square)
                        .tooltip("Stop Sandbox Process")
                        .on_click(move |_, _, cx| {
                            st_stop.update(cx, |s, cx| s.stop(cx));
                        }),
                ),
        );

        root = root.child(Separator::horizontal());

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
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(section_heading("AGENT MODE", &theme))
                .child(mode_track),
        );

        root = root.child(Separator::horizontal());

        // Viewport Presets + Custom Dimensions
        let mut vp_chips = div().flex().flex_row().flex_wrap().gap(px(4.0));
        for (idx, &(label, pw, ph)) in VIEWPORT_PRESETS.iter().enumerate() {
            let st_vp = self.studio.clone();
            let active = (vw - pw).abs() < 2.0 && (vh - ph).abs() < 2.0;
            let btn = Button::new(SharedString::from(format!("studio-vp-{idx}")))
                .xsmall()
                .label(label);
            let btn = if active { btn.secondary() } else { btn.ghost() };
            vp_chips = vp_chips.child(btn.on_click(move |_, _, cx| {
                st_vp.update(cx, |s, cx| s.resize_viewport(pw, ph, cx));
            }));
        }

        root = root.child(
            div()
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
                        .child(div().flex_1().child(Input::new(&self.width_input).xsmall()))
                        .child(Label::new("×").text_xs())
                        .child(div().flex_1().child(Input::new(&self.height_input).xsmall()))
                        .child(
                            Button::new("studio-btn-resize")
                                .outline()
                                .xsmall()
                                .label("Apply")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.apply_custom_resize(cx);
                                })),
                        ),
                ),
        );

        root = root.child(Separator::horizontal());

        // Quick Actions
        let st_snap = self.studio.clone();
        let st_shot = self.studio.clone();
        let st_run = self.studio.clone();
        root = root.child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(section_heading("QUICK ACTIONS", &theme))
                .child(
                    div()
                        .flex()
                        .flex_row()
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

        root = root.child(Separator::horizontal());

        // Compact Studio Theme Switcher
        let ctx_cycle = self.ctx.clone();
        let ctx_menu = self.ctx.clone();
        let theme_dropdown = DropdownButton::new("studio-theme-dropdown")
            .outline()
            .xsmall()
            .button(
                Button::new("studio-theme-btn")
                    .icon(IconName::Palette)
                    .label(current_theme_id.display_name())
                    .tooltip("Click to cycle theme or open menu")
                    .on_click(move |_, _, cx| {
                        let idx = ThemeId::ALL
                            .iter()
                            .position(|t| *t == current_theme_id)
                            .unwrap_or(0);
                        let next = ThemeId::ALL[(idx + 1) % ThemeId::ALL.len()];
                        ctx_cycle.set_theme(next, cx);
                        sync_kit_theme(next, cx);
                    }),
            )
            .dropdown_menu_with_anchor(Anchor::TopRight, move |mut menu, _, _| {
                for &tid in &ThemeId::ALL {
                    let ctx_item = ctx_menu.clone();
                    menu = menu.item(
                        PopupMenuItem::new(tid.display_name())
                            .checked(tid == current_theme_id)
                            .on_click(move |_, _, cx| {
                                ctx_item.set_theme(tid, cx);
                                sync_kit_theme(tid, cx);
                            }),
                    );
                }
                menu
            });

        root = root.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(section_heading("THEME", &theme))
                .child(theme_dropdown),
        );

        root
    }
}
