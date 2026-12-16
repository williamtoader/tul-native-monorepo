use std::path::PathBuf;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::tag::Tag;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Disableable as _, Icon, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    div, px, rgb, rgba, AppContext, Context, CursorStyle, Entity, FontWeight, InteractiveElement,
    IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled,
    TestSupportExt as _, Window,
};
use tul_gpui::{ComponentContext, Theme};

use crate::studio::debugger::{
    Breakpoint, DebugConsoleCategory, DebugSessionStatus, DebugSubTab, DebugVariable,
};
use crate::studio::panels::{
    empty_state, panel_toolbar, section_heading, segmented_item, segmented_track, v_divider,
};
use crate::studio::state::StudioState;

#[derive(Clone, Copy)]
enum VarTreeTarget {
    Scope(usize),
    Watch(usize),
}

pub struct DebuggerPanel {
    ctx: ComponentContext,
    studio: Entity<StudioState>,
    args_input: Entity<InputState>,
    eval_input: Entity<InputState>,
    repl_input: Entity<InputState>,
    bp_cond_input: Entity<InputState>,
    clear_repl_pending: bool,
}

impl DebuggerPanel {
    pub fn new(
        ctx: ComponentContext,
        studio: Entity<StudioState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&studio, |_, _, cx| cx.notify()).detach();

        let args_input = cx.new(|cx| InputState::new(window, cx).placeholder("Program args..."));
        let eval_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Evaluate expression or add watch..."));
        let repl_input = cx.new(|cx| InputState::new(window, cx).placeholder("(lldb) evaluate or command..."));
        let bp_cond_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Condition for selected/new..."));

        let st_args = studio.clone();
        cx.subscribe(&args_input, move |_, state, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                let txt = state.read(cx).value().to_string();
                st_args.update(cx, |s, _| s.debug_target_args = txt);
            }
        })
        .detach();

        let st_eval = studio.clone();
        cx.subscribe(&eval_input, move |_, state, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::PressEnter { .. }) {
                let expr = state.read(cx).value().to_string();
                st_eval.update(cx, |s, cx| s.debug_evaluate_expression(expr, false, cx));
            }
        })
        .detach();

        let st_repl = studio.clone();
        cx.subscribe(&repl_input, move |this, state, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::PressEnter { .. }) {
                let expr = state.read(cx).value().to_string();
                this.clear_repl_pending = true;
                st_repl.update(cx, |s, cx| s.debug_evaluate_expression(expr, true, cx));
                cx.notify();
            }
        })
        .detach();

        Self {
            ctx,
            studio,
            args_input,
            eval_input,
            repl_input,
            bp_cond_input,
            clear_repl_pending: false,
        }
    }

    fn render_variable_node(
        &self,
        var: &DebugVariable,
        target: VarTreeTarget,
        path: Vec<usize>,
        depth: usize,
        theme: &Theme,
    ) -> gpui_kit::AnyElement {
        let expandable = var.variables_reference > 0 || !var.children.is_empty();
        let chevron = if expandable {
            if var.expanded { "▾" } else { "▸" }
        } else {
            ""
        };
        let display_name = if var.name.is_empty() {
            "(anonymous)".to_string()
        } else {
            var.name.clone()
        };
        let path_slug = path
            .iter()
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join("-");
        let row_id = match target {
            VarTreeTarget::Scope(sidx) => format!("dbg-var-{sidx}-{path_slug}"),
            VarTreeTarget::Watch(widx) => format!("dbg-watch-var-{widx}-{path_slug}"),
        };
        let tip = match var.ty.as_deref().filter(|t| !t.is_empty()) {
            Some(ty) if !var.value.is_empty() => format!("{display_name}: {ty} = {}", var.value),
            Some(ty) => format!("{display_name}: {ty}"),
            None if !var.value.is_empty() => format!("{display_name} = {}", var.value),
            None => display_name.clone(),
        };

        let hover_bg = theme.bg_tab;
        let st_expand = self.studio.clone();
        let click_path = path.clone();

        let mut row = div()
            .id(SharedString::from(row_id))
            .test_support()
            .flex_none()
            .w_full()
            .min_w_0()
            .min_h(px(24.0))
            .overflow_x_hidden()
            .px(px(6.0))
            .py(px(3.5))
            .rounded(px(4.0))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(5.0))
            .font_family(theme.mono_font_family.clone())
            .text_size(px(11.5))
            .line_height(px(16.0))
            .hover(move |s| s.bg(hover_bg))
            .tooltip(move |window, cx| Tooltip::new(SharedString::from(tip.clone())).build(window, cx));

        if expandable {
            row = row
                .cursor(CursorStyle::PointingHand)
                .on_click(move |_, _, cx| {
                    st_expand.update(cx, |s, cx| match target {
                        VarTreeTarget::Scope(sidx) => {
                            s.debug_toggle_expand_variable(sidx, click_path.clone(), cx);
                        }
                        VarTreeTarget::Watch(widx) => {
                            s.debug_toggle_expand_watch(widx, click_path.clone(), cx);
                        }
                    });
                });
        }

        row = row
            .child(
                div()
                    .flex_none()
                    .w(px(12.0))
                    .text_color(theme.text_secondary)
                    .child(chevron),
            )
            .child(
                div()
                    .flex_none()
                    .whitespace_nowrap()
                    .text_color(rgb(0xc084fc))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(display_name),
            );

        if let Some(ref ty) = var.ty
            && !ty.is_empty()
        {
            row = row.child(
                div()
                    .min_w_0()
                    .max_w(px(240.0))
                    .truncate()
                    .text_size(px(10.5))
                    .text_color(theme.text_secondary)
                    .child(format!(": {ty}")),
            );
        }

        if !var.value.is_empty() {
            row = row
                .child(div().flex_none().text_color(theme.text_secondary).child("="))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(60.0))
                        .truncate()
                        .text_color(rgb(0x34d399))
                        .child(var.value.clone()),
                );
        } else if expandable {
            let summary = if var.children_loaded {
                format!("{{{} fields}}", var.children.len())
            } else {
                "{…}".to_string()
            };
            row = row.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(10.5))
                    .text_color(theme.text_secondary)
                    .child(summary),
            );
        }

        let mut container = div()
            .flex_none()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(1.0))
            .child(row);

        if var.expanded {
            let (guide_ml, guide_pl) = if depth < 10 {
                (px(11.0), px(8.0))
            } else {
                (px(4.0), px(4.0))
            };
            let mut children_box = div()
                .flex_none()
                .ml(guide_ml)
                .pl(guide_pl)
                .border_l_1()
                .border_color(theme.border)
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(1.0));

            if !var.children_loaded && var.children.is_empty() {
                children_box = children_box.child(
                    div()
                        .px(px(6.0))
                        .py(px(2.0))
                        .font_family(theme.mono_font_family.clone())
                        .text_size(px(11.0))
                        .text_color(theme.text_secondary)
                        .child("Loading…"),
                );
            } else if var.children.is_empty() {
                children_box = children_box.child(
                    div()
                        .px(px(6.0))
                        .py(px(2.0))
                        .font_family(theme.mono_font_family.clone())
                        .text_size(px(11.0))
                        .text_color(theme.text_secondary)
                        .child("(no fields)"),
                );
            } else {
                for (cidx, child) in var.children.iter().enumerate() {
                    let mut child_path = path.clone();
                    child_path.push(cidx);
                    children_box = children_box.child(self.render_variable_node(
                        child,
                        target,
                        child_path,
                        depth + 1,
                        theme,
                    ));
                }
            }
            container = container.child(children_box);
        }

        container.into_any_element()
    }
}

impl Render for DebuggerPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.clear_repl_pending {
            self.clear_repl_pending = false;
            self.repl_input
                .update(cx, |st, cx| st.set_value("", window, cx));
        }
        let theme = self.ctx.theme(cx);
        let (
            active_target_label,
            active_run_cfg_debug_label,
            stop_on_entry,
            status,
            sub_tab,
            threads,
            selected_thread,
            frames,
            selected_frame,
            scopes,
            watches,
            eval_result,
            console_lines,
            breakpoints_map,
            muted,
            active_loc,
        ) = {
            let s = self.studio.read(cx);
            let cfg_dbg_label = s.run_configs.active_config().and_then(|c| match &c.kind {
                crate::studio::run_configs::RunConfigKind::Debug { binary, .. } => {
                    let p = std::path::Path::new(binary);
                    Some(
                        p.strip_prefix(&s.project_root)
                            .map(|rel| rel.display().to_string())
                            .unwrap_or_else(|_| {
                                p.file_name()
                                    .map(|n| n.to_string_lossy().into_owned())
                                    .unwrap_or_else(|| binary.clone())
                            }),
                    )
                }
                crate::studio::run_configs::RunConfigKind::DebugPlugin { plugin_id, .. } => {
                    Some(format!("plugin:{plugin_id}"))
                }
                _ => None,
            });
            (
                s.debug_active_target_label.clone(),
                cfg_dbg_label,
                s.debug_stop_on_entry,
                s.debug_status.clone(),
                s.debug_sub_tab,
                s.debug_threads.clone(),
                s.debug_selected_thread,
                s.debug_frames.clone(),
                s.debug_selected_frame,
                s.debug_scopes.clone(),
                s.debug_watches.clone(),
                s.debug_eval_result.clone(),
                s.debug_console.clone(),
                s.debug_breakpoints.clone(),
                s.debug_breakpoints_muted,
                s.active_debug_location(),
            )
        };

        let is_active = status.is_active();
        let is_paused = status.is_paused();
        let is_running = matches!(status, DebugSessionStatus::Running);
        let target_label = active_target_label
            .or(active_run_cfg_debug_label)
            .unwrap_or_else(|| "No active binary".to_string());
        let total_bps: usize = breakpoints_map.values().map(Vec::len).sum();

        // Left vertical IntelliJ-style action rail
        let st_start = self.studio.clone();
        let st_resume = self.studio.clone();
        let st_pause = self.studio.clone();
        let st_stop = self.studio.clone();
        let st_bps = self.studio.clone();
        let st_mute = self.studio.clone();

        let left_rail = div()
            .flex_none()
            .w(px(34.0))
            .h_full()
            .overflow_hidden()
            .py(px(6.0))
            .bg(theme.bg_tab)
            .border_r_1()
            .border_color(theme.border)
            .flex()
            .flex_col()
            .items_center()
            .gap(px(5.0))
            .child(
                Button::new("dbg-btn-start")
                    .ghost()
                    .xsmall()
                    .icon(if is_active {
                        IconName::RotateCcw
                    } else {
                        IconName::BugPlay
                    })
                    .text_color(rgb(0x22c55e))
                    .tooltip(if is_active {
                        "Rerun Debug (F5)"
                    } else {
                        "Debug Target (F5)"
                    })
                    .on_click(move |_, _, cx| {
                        st_start.update(cx, |s, cx| {
                            if s.debug_status.is_active() {
                                s.debug_restart(cx);
                            } else {
                                s.rerun_last_debug_binary(cx);
                            }
                        });
                    }),
            )
            .child(
                Button::new("dbg-btn-resume")
                    .ghost()
                    .xsmall()
                    .disabled(!is_paused)
                    .icon(IconName::Play)
                    .text_color(if is_paused {
                        rgb(0x22c55e).into()
                    } else {
                        theme.text_secondary
                    })
                    .tooltip("Resume Program (F9)")
                    .on_click(move |_, _, cx| {
                        st_resume.update(cx, |s, cx| s.debug_resume(cx));
                    }),
            )
            .child(
                Button::new("dbg-btn-pause")
                    .ghost()
                    .xsmall()
                    .disabled(!is_running)
                    .icon(IconName::Pause)
                    .text_color(if is_running {
                        rgb(0xf59e0b).into()
                    } else {
                        theme.text_secondary
                    })
                    .tooltip("Pause Program")
                    .on_click(move |_, _, cx| {
                        st_pause.update(cx, |s, cx| s.debug_pause(cx));
                    }),
            )
            .child(
                Button::new("dbg-btn-stop")
                    .ghost()
                    .xsmall()
                    .disabled(!is_active)
                    .icon(IconName::Square)
                    .text_color(if is_active {
                        rgb(0xef4444).into()
                    } else {
                        theme.text_secondary
                    })
                    .tooltip("Stop (⌘F2)")
                    .on_click(move |_, _, cx| {
                        st_stop.update(cx, |s, cx| s.debug_stop(cx));
                    }),
            )
            .child(div().w(px(20.0)).h(px(1.0)).bg(theme.border).my(px(2.0)))
            .child(
                Button::new("dbg-btn-breakpoints")
                    .ghost()
                    .xsmall()
                    .icon(IconName::CircleDot)
                    .text_color(rgb(0xef4444))
                    .tooltip("View Breakpoints")
                    .on_click(move |_, _, cx| {
                        st_bps.update(cx, |s, cx| {
                            s.debug_sub_tab = DebugSubTab::Breakpoints;
                            cx.notify();
                        });
                    }),
            )
            .child({
                let b = Button::new("dbg-btn-mute")
                    .xsmall()
                    .icon(IconName::Ban)
                    .tooltip("Mute All Breakpoints");
                let b = if muted {
                    b.secondary().text_color(rgb(0xf59e0b))
                } else {
                    b.ghost()
                };
                b.on_click(move |_, _, cx| {
                    st_mute.update(cx, |s, cx| s.toggle_mute_breakpoints(cx));
                })
            });

        // Top IntelliJ toolbar: Active binary pill + Stepping buttons + Sub-tabs
        let st_entry = self.studio.clone();
        let st_over = self.studio.clone();
        let st_into = self.studio.clone();
        let st_out = self.studio.clone();
        let st_run_cur = self.studio.clone();
        let st_tab_dbg = self.studio.clone();
        let st_tab_con = self.studio.clone();
        let st_tab_bps = self.studio.clone();

        let (status_label, status_col) = match &status {
            DebugSessionStatus::Idle => ("Idle".to_string(), theme.text_secondary),
            DebugSessionStatus::Building(n) => (format!("Building {n}…"), rgb(0xf59e0b).into()),
            DebugSessionStatus::Running => ("Running".to_string(), rgb(0x22c55e).into()),
            DebugSessionStatus::Paused { reason, .. } => {
                (format!("Paused ({reason})"), rgb(0x60a5fa).into())
            }
            DebugSessionStatus::Terminated(code) => (
                format!("Exited ({})", code.unwrap_or(0)),
                theme.text_secondary,
            ),
            DebugSessionStatus::Error(_) => ("Error".to_string(), rgb(0xef4444).into()),
        };

        let stepping_col = if is_paused {
            rgb(0x60a5fa).into()
        } else {
            theme.text_secondary
        };

        let top_bar = panel_toolbar(&theme)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(px(5.0))
                    .child(
                        div()
                            .id("dbg-active-target-pill")
                            .h(px(20.0))
                            .px(px(8.0))
                            .rounded(px(999.0))
                            .bg(theme.bg_tab)
                            .border_1()
                            .border_color(theme.border)
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(5.0))
                            .child(Icon::new(IconName::Cpu).size(px(12.0)).text_color(theme.text_secondary))
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme.text_primary)
                                    .child(target_label),
                            ),
                    )
                    .child({
                        let b = Button::new("dbg-stop-entry-btn")
                            .xsmall()
                            .label("Entry")
                            .tooltip("Stop on Entry");
                        let b = if stop_on_entry { b.secondary() } else { b.ghost() };
                        b.on_click(move |_, _, cx| {
                            st_entry.update(cx, |s, cx| {
                                s.debug_stop_on_entry = !s.debug_stop_on_entry;
                                cx.notify();
                            });
                        })
                    })
                    .child(div().w(px(120.0)).child(Input::new(&self.args_input).xsmall()))
                    .child(v_divider(&theme))
                    .child(
                        Button::new("dbg-btn-step-over")
                            .ghost()
                            .xsmall()
                            .disabled(!is_paused)
                            .icon(IconName::Redo2)
                            .text_color(stepping_col)
                            .tooltip("Step Over (F8)")
                            .on_click(move |_, _, cx| {
                                st_over.update(cx, |s, cx| s.debug_step_over(cx));
                            }),
                    )
                    .child(
                        Button::new("dbg-btn-step-into")
                            .ghost()
                            .xsmall()
                            .disabled(!is_paused)
                            .icon(IconName::ArrowDownToLine)
                            .text_color(stepping_col)
                            .tooltip("Step Into (F7)")
                            .on_click(move |_, _, cx| {
                                st_into.update(cx, |s, cx| s.debug_step_into(cx));
                            }),
                    )
                    .child(
                        Button::new("dbg-btn-step-out")
                            .ghost()
                            .xsmall()
                            .disabled(!is_paused)
                            .icon(IconName::ArrowUpFromLine)
                            .text_color(stepping_col)
                            .tooltip("Step Out (⇧F8)")
                            .on_click(move |_, _, cx| {
                                st_out.update(cx, |s, cx| s.debug_step_out(cx));
                            }),
                    )
                    .child(
                        Button::new("dbg-btn-run-cursor")
                            .ghost()
                            .xsmall()
                            .disabled(active_loc.is_none() && !is_paused)
                            .icon(IconName::ArrowRightToLine)
                            .text_color(stepping_col)
                            .tooltip("Run to Cursor")
                            .on_click(move |_, _, cx| {
                                st_run_cur.update(cx, |s, cx| {
                                    if let Some((p, line)) = s.active_debug_location() {
                                        s.debug_run_to_cursor(p, line, cx);
                                    }
                                });
                            }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        segmented_track(&theme)
                            .child(
                                segmented_item(
                                    "dbg-tab-debugger",
                                    "Debugger",
                                    None,
                                    sub_tab == DebugSubTab::Debugger,
                                )
                                .on_click(move |_, _, cx| {
                                    st_tab_dbg.update(cx, |s, cx| {
                                        s.debug_sub_tab = DebugSubTab::Debugger;
                                        cx.notify();
                                    });
                                }),
                            )
                            .child(
                                segmented_item(
                                    "dbg-tab-console",
                                    "Console",
                                    None,
                                    sub_tab == DebugSubTab::Console,
                                )
                                .on_click(move |_, _, cx| {
                                    st_tab_con.update(cx, |s, cx| {
                                        s.debug_sub_tab = DebugSubTab::Console;
                                        cx.notify();
                                    });
                                }),
                            )
                            .child(
                                segmented_item(
                                    "dbg-tab-breakpoints",
                                    format!("Breakpoints ({total_bps})"),
                                    None,
                                    sub_tab == DebugSubTab::Breakpoints,
                                )
                                .on_click(move |_, _, cx| {
                                    st_tab_bps.update(cx, |s, cx| {
                                        s.debug_sub_tab = DebugSubTab::Breakpoints;
                                        cx.notify();
                                    });
                                }),
                            )
                            .child({
                                let st_tab_plg = self.studio.clone();
                                segmented_item(
                                    "dbg-tab-plugin",
                                    "Plugin",
                                    None,
                                    sub_tab == DebugSubTab::Plugin,
                                )
                                .on_click(move |_, _, cx| {
                                    st_tab_plg.update(cx, |s, cx| {
                                        s.debug_sub_tab = DebugSubTab::Plugin;
                                        cx.notify();
                                    });
                                })
                            }),
                    )
                    .child(Tag::secondary().outline().text_color(status_col).child(status_label)),
            );

        let body = match sub_tab {
            DebugSubTab::Debugger => {
                // Left pane: Threads & Call Stack Frames
                let mut threads_section = div()
                    .id("dbg-threads-section")
                    .test_support()
                    .flex_none()
                    .w_full()
                    .min_w_0()
                    .overflow_hidden()
                    .border_b_1()
                    .border_color(theme.border)
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .px(px(8.0))
                            .pt(px(5.0))
                            .pb(px(3.0))
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(6.0))
                            .child(section_heading("THREADS", &theme))
                            .when(!threads.is_empty(), |d| {
                                d.child(
                                    div()
                                        .text_size(px(10.0))
                                        .text_color(theme.text_secondary)
                                        .child(format!("{}", threads.len())),
                                )
                            }),
                    );

                if !threads.is_empty() {
                    let mut threads_list = div()
                        .id("dbg-threads-scroll")
                        .flex_none()
                        .w_full()
                        .min_w_0()
                        .max_h(px(124.0))
                        .overflow_y_scroll()
                        .overflow_x_hidden()
                        .px(px(8.0))
                        .py(px(4.0))
                        .flex()
                        .flex_col()
                        .gap(px(3.0));

                    for t in &threads {
                        let tid = t.id;
                        let is_sel = selected_thread == Some(tid);
                        let st_t = self.studio.clone();
                        let hover_bg = theme.bg_tab;
                        let thread_tip = format!("#{tid} {}", t.name);
                        threads_list = threads_list.child(
                            div()
                                .id(SharedString::from(format!("dbg-thread-{tid}")))
                                .test_support()
                                .flex_none()
                                .w_full()
                                .min_w_0()
                                .min_h(px(24.0))
                                .overflow_x_hidden()
                                .px(px(8.0))
                                .py(px(5.0))
                                .rounded(px(4.0))
                                .cursor(CursorStyle::PointingHand)
                                .bg(if is_sel {
                                    rgba(0x3b82f62a)
                                } else {
                                    rgba(0x00000000)
                                })
                                .hover(move |s| s.bg(hover_bg))
                                .tooltip(move |window, cx| {
                                    Tooltip::new(SharedString::from(thread_tip.clone()))
                                        .build(window, cx)
                                })
                                .on_click(move |_, _, cx| {
                                    st_t.update(cx, |s, cx| s.debug_select_thread(tid, cx));
                                })
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(6.0))
                                .font_family(theme.mono_font_family.clone())
                                .text_size(px(11.0))
                                .line_height(px(16.0))
                                .child(
                                    div()
                                        .flex_none()
                                        .whitespace_nowrap()
                                        .text_color(if is_sel {
                                            rgb(0x93c5fd).into()
                                        } else {
                                            theme.text_secondary
                                        })
                                        .font_weight(if is_sel {
                                            FontWeight::SEMIBOLD
                                        } else {
                                            FontWeight::NORMAL
                                        })
                                        .child(format!("#{tid}")),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_color(if is_sel {
                                            theme.text_primary
                                        } else {
                                            theme.text_secondary
                                        })
                                        .child(t.name.clone()),
                                ),
                        );
                    }
                    threads_section = threads_section.child(threads_list);
                }

                let mut frames_col = div()
                    .id("dbg-frames-scroll")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .min_w_0()
                    .overflow_y_scroll()
                    .overflow_x_hidden()
                    .px(px(8.0))
                    .py(px(6.0))
                    .flex()
                    .flex_col()
                    .gap(px(3.0));

                if frames.is_empty() {
                    frames_col = frames_col.child(empty_state(
                        IconName::Layers,
                        "No Call Stack",
                        "Start debugging or pause at a breakpoint to inspect threads & stack frames.",
                        None,
                        &theme,
                    ));
                } else {
                    for (idx, f) in frames.iter().enumerate() {
                        let is_sel = selected_frame == Some(idx);
                        let st_f = self.studio.clone();
                        let hover_bg = theme.bg_tab;
                        let loc_str = match (&f.source_name, f.line) {
                            (Some(name), l) if l > 0 => format!("{name}:{l}"),
                            (Some(name), _) => name.clone(),
                            _ => String::new(),
                        };
                        let text_col = if f.is_library {
                            theme.text_secondary
                        } else {
                            theme.text_primary
                        };
                        let frame_tip = if loc_str.is_empty() {
                            f.name.clone()
                        } else {
                            format!("{} ({loc_str})", f.name)
                        };

                        frames_col = frames_col.child(
                            div()
                                .id(SharedString::from(format!("dbg-frame-{idx}")))
                                .test_support()
                                .flex_none()
                                .w_full()
                                .min_w_0()
                                .min_h(px(26.0))
                                .overflow_x_hidden()
                                .px(px(8.0))
                                .py(px(5.0))
                                .rounded(px(4.0))
                                .cursor(CursorStyle::PointingHand)
                                .bg(if is_sel {
                                    rgba(0x3b82f62a)
                                } else {
                                    rgba(0x00000000)
                                })
                                .hover(move |s| s.bg(hover_bg))
                                .tooltip(move |window, cx| {
                                    Tooltip::new(SharedString::from(frame_tip.clone()))
                                        .build(window, cx)
                                })
                                .on_click(move |_, _, cx| {
                                    st_f.update(cx, |s, cx| s.debug_select_frame(idx, cx));
                                })
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap(px(6.0))
                                .font_family(theme.mono_font_family.clone())
                                .text_size(px(11.5))
                                .line_height(px(16.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_color(text_col)
                                        .font_weight(if is_sel {
                                            FontWeight::SEMIBOLD
                                        } else {
                                            FontWeight::NORMAL
                                        })
                                        .child(f.name.clone()),
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .max_w(px(120.0))
                                        .truncate()
                                        .text_size(px(10.5))
                                        .text_color(theme.text_secondary)
                                        .child(loc_str),
                                ),
                        );
                    }
                }

                let frames_section = div()
                    .id("dbg-frames-section")
                    .test_support()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .min_w_0()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .when(!frames.is_empty(), |d| {
                        d.child(
                            div()
                                .flex_none()
                                .px(px(8.0))
                                .pt(px(5.0))
                                .pb(px(2.0))
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap(px(6.0))
                                .child(section_heading("CALL STACK", &theme))
                                .child(
                                    div()
                                        .text_size(px(10.0))
                                        .text_color(theme.text_secondary)
                                        .child(format!("{}", frames.len())),
                                ),
                        )
                    })
                    .child(frames_col);

                let left_pane = div()
                    .id("dbg-left-pane")
                    .test_support()
                    .w(px(340.0))
                    .min_w(px(200.0))
                    .max_w(px(340.0))
                    .h_full()
                    .overflow_hidden()
                    .border_r_1()
                    .border_color(theme.border)
                    .flex()
                    .flex_col()
                    .child(threads_section)
                    .child(frames_section);

                // Right pane: Evaluate / Watches / Variables
                let st_eval_btn = self.studio.clone();
                let st_watch_btn = self.studio.clone();
                let eval_in_eval = self.eval_input.clone();
                let eval_in_watch = self.eval_input.clone();

                let eval_bar = div()
                    .flex_none()
                    .w_full()
                    .min_w_0()
                    .overflow_hidden()
                    .px(px(8.0))
                    .py(px(5.0))
                    .border_b_1()
                    .border_color(theme.border)
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(4.0))
                    .child(div().flex_1().min_w_0().child(Input::new(&self.eval_input).xsmall()))
                    .child(
                        Button::new("dbg-eval-btn")
                            .secondary()
                            .xsmall()
                            .label("Eval")
                            .on_click(move |_, _, cx| {
                                let expr = eval_in_eval.read(cx).value().to_string();
                                st_eval_btn.update(cx, |s, cx| {
                                    s.debug_evaluate_expression(expr, false, cx);
                                });
                            }),
                    )
                    .child(
                        Button::new("dbg-add-watch-btn")
                            .outline()
                            .xsmall()
                            .icon(IconName::Eye)
                            .label("+ Watch")
                            .on_click(move |_, _, cx| {
                                let expr = eval_in_watch.read(cx).value().to_string();
                                st_watch_btn.update(cx, |s, cx| s.debug_add_watch(expr, cx));
                            }),
                    );

                let eval_result_panel = eval_result.as_ref().map(|(val, is_err)| {
                    let st_eval_clear = self.studio.clone();
                    div()
                        .id("dbg-eval-result")
                        .test_support()
                        .flex_none()
                        .w_full()
                        .min_w_0()
                        .border_b_1()
                        .border_color(theme.border)
                        .bg(if *is_err {
                            rgba(0xef44441a)
                        } else {
                            rgba(0x3b82f614)
                        })
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .flex_none()
                                .px(px(10.0))
                                .pt(px(5.0))
                                .pb(px(3.0))
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap(px(6.0))
                                .child(section_heading(
                                    if *is_err { "EVAL ERROR" } else { "EVAL RESULT" },
                                    &theme,
                                ))
                                .child(
                                    Button::new("dbg-eval-clear-btn")
                                        .ghost()
                                        .xsmall()
                                        .icon(IconName::X)
                                        .tooltip("Clear Eval Result")
                                        .on_click(move |_, _, cx| {
                                            st_eval_clear.update(cx, |s, cx| {
                                                s.debug_eval_result = None;
                                                cx.notify();
                                            });
                                        }),
                                ),
                        )
                        .child(
                            div()
                                .id("dbg-eval-result-scroll")
                                .w_full()
                                .min_w_0()
                                .min_h(px(48.0))
                                .max_h(px(160.0))
                                .overflow_y_scroll()
                                .overflow_x_hidden()
                                .px(px(10.0))
                                .pb(px(8.0))
                                .font_family(theme.mono_font_family.clone())
                                .text_size(px(11.5))
                                .line_height(px(16.0))
                                .text_color(if *is_err {
                                    rgb(0xfca5a5)
                                } else {
                                    rgb(0x93c5fd)
                                })
                                .child(
                                    div()
                                        .flex_none()
                                        .w_full()
                                        .min_w_0()
                                        .whitespace_normal()
                                        .child(format!("= {val}")),
                                ),
                        )
                });

                let mut vars_scroll = div()
                    .id("dbg-vars-scroll")
                    .test_support()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .min_w_0()
                    .overflow_y_scroll()
                    .overflow_x_hidden()
                    .p(px(6.0))
                    .flex()
                    .flex_col()
                    .gap(px(2.0));

                if !watches.is_empty() {
                    vars_scroll = vars_scroll.child(
                        div()
                            .flex_none()
                            .pt(px(2.0))
                            .pb(px(1.0))
                            .child(section_heading("WATCHES", &theme)),
                    );
                    for (widx, w) in watches.iter().enumerate() {
                        let st_rm = self.studio.clone();
                        let st_w_exp = self.studio.clone();
                        let expandable = w.variables_reference > 0 || !w.children.is_empty();
                        let chevron = if expandable {
                            if w.expanded { "▾" } else { "▸" }
                        } else {
                            ""
                        };
                        let watch_tip = match w.ty.as_deref().filter(|t| !t.is_empty()) {
                            Some(ty) => format!("{}: {ty} = {}", w.expression, w.value),
                            None => format!("{} = {}", w.expression, w.value),
                        };

                        let mut watch_left = div()
                            .id(SharedString::from(format!("dbg-watch-toggle-{widx}")))
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(5.0))
                            .tooltip(move |window, cx| {
                                Tooltip::new(SharedString::from(watch_tip.clone())).build(window, cx)
                            });

                        if expandable {
                            watch_left = watch_left
                                .cursor(CursorStyle::PointingHand)
                                .on_click(move |_, _, cx| {
                                    st_w_exp.update(cx, |s, cx| {
                                        s.debug_toggle_expand_watch(widx, Vec::new(), cx);
                                    });
                                });
                        }

                        watch_left = watch_left
                            .child(
                                div()
                                    .flex_none()
                                    .w(px(12.0))
                                    .text_color(theme.text_secondary)
                                    .child(chevron),
                            )
                            .child(Icon::new(IconName::Eye).xsmall().text_color(rgb(0x60a5fa)))
                            .child(
                                div()
                                    .flex_none()
                                    .max_w(px(180.0))
                                    .truncate()
                                    .text_color(rgb(0xc084fc))
                                    .child(w.expression.clone()),
                            );

                        if let Some(ref ty) = w.ty
                            && !ty.is_empty()
                        {
                            watch_left = watch_left.child(
                                div()
                                    .min_w_0()
                                    .max_w(px(180.0))
                                    .truncate()
                                    .text_size(px(10.5))
                                    .text_color(theme.text_secondary)
                                    .child(format!(": {ty}")),
                            );
                        }

                        watch_left = watch_left
                            .child(div().flex_none().text_color(theme.text_secondary).child("="))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(60.0))
                                    .truncate()
                                    .text_color(if w.is_error {
                                        rgb(0xfca5a5)
                                    } else {
                                        rgb(0x34d399)
                                    })
                                    .child(w.value.clone()),
                            );

                        let watch_row = div()
                            .id(SharedString::from(format!("dbg-watch-{widx}")))
                            .test_support()
                            .flex_none()
                            .w_full()
                            .min_w_0()
                            .min_h(px(24.0))
                            .overflow_x_hidden()
                            .px(px(6.0))
                            .py(px(3.5))
                            .rounded(px(4.0))
                            .bg(theme.bg_tab)
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(6.0))
                            .font_family(theme.mono_font_family.clone())
                            .text_size(px(11.5))
                            .line_height(px(16.0))
                            .child(watch_left)
                            .child(
                                Button::new(SharedString::from(format!("dbg-watch-rm-{widx}")))
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::X)
                                    .on_click(move |_, _, cx| {
                                        st_rm.update(cx, |s, cx| s.debug_remove_watch(widx, cx));
                                    }),
                            );

                        let mut watch_container = div()
                            .flex_none()
                            .w_full()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(1.0))
                            .child(watch_row);

                        if w.expanded {
                            let mut children_box = div()
                                .flex_none()
                                .ml(px(11.0))
                                .pl(px(8.0))
                                .border_l_1()
                                .border_color(theme.border)
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(1.0));

                            if !w.children_loaded && w.children.is_empty() {
                                children_box = children_box.child(
                                    div()
                                        .px(px(6.0))
                                        .py(px(2.0))
                                        .font_family(theme.mono_font_family.clone())
                                        .text_size(px(11.0))
                                        .text_color(theme.text_secondary)
                                        .child("Loading…"),
                                );
                            } else if w.children.is_empty() {
                                children_box = children_box.child(
                                    div()
                                        .px(px(6.0))
                                        .py(px(2.0))
                                        .font_family(theme.mono_font_family.clone())
                                        .text_size(px(11.0))
                                        .text_color(theme.text_secondary)
                                        .child("(no fields)"),
                                );
                            } else {
                                for (cidx, child) in w.children.iter().enumerate() {
                                    children_box = children_box.child(self.render_variable_node(
                                        child,
                                        VarTreeTarget::Watch(widx),
                                        vec![cidx],
                                        1,
                                        &theme,
                                    ));
                                }
                            }
                            watch_container = watch_container.child(children_box);
                        }

                        vars_scroll = vars_scroll.child(watch_container);
                    }
                }

                let has_any_scope_vars = scopes.iter().any(|sc| !sc.variables.is_empty());
                if !has_any_scope_vars {
                    if watches.is_empty() && eval_result.is_none() {
                        vars_scroll = vars_scroll.child(empty_state(
                            IconName::Braces,
                            "No Variables",
                            "Pause execution at a breakpoint or select a stack frame to inspect locals.",
                            None,
                            &theme,
                        ));
                    }
                } else {
                    for (sidx, scope) in scopes.iter().enumerate() {
                        if scope.variables.is_empty() {
                            continue;
                        }
                        vars_scroll = vars_scroll.child(
                            div()
                                .flex_none()
                                .pt(px(2.0))
                                .text_size(px(10.5))
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.text_secondary)
                                .child(scope.name.to_uppercase()),
                        );
                        for (vidx, var) in scope.variables.iter().enumerate() {
                            vars_scroll = vars_scroll.child(self.render_variable_node(
                                var,
                                VarTreeTarget::Scope(sidx),
                                vec![vidx],
                                0,
                                &theme,
                            ));
                        }
                    }
                }

                let right_pane = div()
                    .id("dbg-right-pane")
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .child(eval_bar)
                    .when_some(eval_result_panel, |d, p| d.child(p))
                    .child(vars_scroll);

                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .min_w_0()
                    .overflow_hidden()
                    .flex()
                    .flex_row()
                    .child(left_pane)
                    .child(right_pane)
            }
            DebugSubTab::Console => {
                let st_clr = self.studio.clone();
                let mut log_box = div()
                    .id("dbg-console-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p(px(8.0))
                    .bg(theme.bg_editor)
                    .font_family(theme.mono_font_family.clone())
                    .text_size(px(11.5))
                    .flex()
                    .flex_col()
                    .gap(px(2.0));

                for line in &console_lines {
                    let col = match line.category {
                        DebugConsoleCategory::Stdout => theme.text_primary,
                        DebugConsoleCategory::Stderr | DebugConsoleCategory::Error => {
                            rgb(0xfca5a5).into()
                        }
                        DebugConsoleCategory::Command => rgb(0x93c5fd).into(),
                        DebugConsoleCategory::Console => theme.text_secondary,
                    };
                    log_box = log_box.child(div().text_color(col).child(line.text.clone()));
                }

                let st_repl_send = self.studio.clone();
                let repl_in_btn = self.repl_input.clone();

                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .min_w_0()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex_none()
                            .px(px(8.0))
                            .py(px(4.0))
                            .bg(theme.bg_panel)
                            .border_b_1()
                            .border_color(theme.border)
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(section_heading("DEBUG CONSOLE / LLDB REPL", &theme))
                            .child(
                                Button::new("dbg-console-clear-btn")
                                    .ghost()
                                    .xsmall()
                                    .label("Clear")
                                    .on_click(move |_, _, cx| {
                                        st_clr.update(cx, |s, cx| s.clear_debug_console(cx));
                                    }),
                            ),
                    )
                    .child(log_box)
                    .child(
                        div()
                            .flex_none()
                            .px(px(8.0))
                            .py(px(5.0))
                            .bg(theme.bg_panel)
                            .border_t_1()
                            .border_color(theme.border)
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .font_family(theme.mono_font_family.clone())
                                    .text_size(px(11.5))
                                    .text_color(rgb(0x60a5fa))
                                    .child("(lldb) >"),
                            )
                            .child(div().flex_1().child(Input::new(&self.repl_input).xsmall()))
                            .child(
                                Button::new("dbg-repl-send-btn")
                                    .secondary()
                                    .xsmall()
                                    .label("Run")
                                    .on_click(move |_, window, cx| {
                                        let expr = repl_in_btn.read(cx).value().to_string();
                                        repl_in_btn.update(cx, |st, cx| st.set_value("", window, cx));
                                        st_repl_send.update(cx, |s, cx| {
                                            s.debug_evaluate_expression(expr, true, cx);
                                        });
                                    }),
                            ),
                    )
            }
            DebugSubTab::Breakpoints => {
                let st_clr_bps = self.studio.clone();
                let mut rows_box = div()
                    .id("dbg-bps-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p(px(8.0))
                    .flex()
                    .flex_col()
                    .gap(px(4.0));

                let mut flat_bps: Vec<(PathBuf, Breakpoint)> = Vec::new();
                for (path, list) in &breakpoints_map {
                    for bp in list {
                        flat_bps.push((path.clone(), bp.clone()));
                    }
                }
                flat_bps.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.line.cmp(&b.1.line)));

                if flat_bps.is_empty() {
                    rows_box = rows_box.child(empty_state(
                        IconName::CircleDot,
                        "No Breakpoints",
                        "Click the editor gutter beside any line number to toggle a breakpoint.",
                        None,
                        &theme,
                    ));
                } else {
                    for (path, bp) in flat_bps {
                        let fname = path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("file")
                            .to_string();
                        let st_en = self.studio.clone();
                        let st_jmp = self.studio.clone();
                        let st_cond = self.studio.clone();
                        let st_rm = self.studio.clone();
                        let cond_in = self.bp_cond_input.clone();
                        let jump_path = path.clone();
                        let line0 = bp.line.saturating_sub(1);
                        let bp_id = bp.id;
                        let dot_col = if muted || !bp.enabled {
                            rgb(0x6b7280)
                        } else if bp.condition.is_some() {
                            rgb(0xf59e0b)
                        } else {
                            rgb(0xef4444)
                        };

                        rows_box = rows_box.child(
                            div()
                                .px(px(8.0))
                                .py(px(5.0))
                                .rounded(px(5.0))
                                .bg(theme.bg_tab)
                                .border_1()
                                .border_color(theme.border)
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .id(SharedString::from(format!("bp-jump-{bp_id}")))
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(6.0))
                                        .cursor(CursorStyle::PointingHand)
                                        .on_click(move |_, _, cx| {
                                            st_jmp.update(cx, |s, cx| {
                                                s.open_file_in_workspace(
                                                    jump_path.clone(),
                                                    Some((line0, 0)),
                                                    cx,
                                                );
                                            });
                                        })
                                        .child(Icon::new(IconName::CircleDot).xsmall().text_color(dot_col))
                                        .child(
                                            div()
                                                .font_family(theme.mono_font_family.clone())
                                                .text_size(px(11.5))
                                                .child(format!("{fname}:{}", bp.line)),
                                        )
                                        .when_some(bp.condition.clone(), |d, cond| {
                                            d.child(Tag::warning().outline().child(format!("if {cond}")))
                                        }),
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(4.0))
                                        .child(
                                            Button::new(SharedString::from(format!("bp-en-{bp_id}")))
                                                .outline()
                                                .xsmall()
                                                .label(if bp.enabled { "Enabled" } else { "Disabled" })
                                                .on_click(move |_, _, cx| {
                                                    st_en.update(cx, |s, cx| {
                                                        s.toggle_breakpoint_enabled(bp_id, cx);
                                                    });
                                                }),
                                        )
                                        .child(
                                            Button::new(SharedString::from(format!("bp-cond-{bp_id}")))
                                                .ghost()
                                                .xsmall()
                                                .label("Set Cond")
                                                .on_click(move |_, _, cx| {
                                                    let cond = cond_in.read(cx).value().to_string();
                                                    st_cond.update(cx, |s, cx| {
                                                        s.set_breakpoint_condition(bp_id, cond, cx);
                                                    });
                                                }),
                                        )
                                        .child(
                                            Button::new(SharedString::from(format!("bp-del-{bp_id}")))
                                                .ghost()
                                                .xsmall()
                                                .icon(IconName::Trash)
                                                .on_click(move |_, _, cx| {
                                                    st_rm.update(cx, |s, cx| {
                                                        s.remove_breakpoint(bp_id, cx);
                                                    });
                                                }),
                                        ),
                                ),
                        );
                    }
                }

                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .min_w_0()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex_none()
                            .px(px(8.0))
                            .py(px(5.0))
                            .bg(theme.bg_panel)
                            .border_b_1()
                            .border_color(theme.border)
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .child(div().flex_1().child(Input::new(&self.bp_cond_input).xsmall()))
                            .child(
                                Button::new("dbg-bps-clear-btn")
                                    .ghost()
                                    .xsmall()
                                    .label("Clear All")
                                    .on_click(move |_, _, cx| {
                                        st_clr_bps.update(cx, |s, cx| s.clear_breakpoints(cx));
                                    }),
                            ),
                    )
                    .child(rows_box)
            }
            DebugSubTab::Plugin => {
                let (pm_arc, selected_pid) = {
                    let s = self.studio.read(cx);
                    (s.plugin_manager.clone(), s.debug_plugin_id.clone())
                };
                let (plugin_ids, active_pid, snap_opt) = {
                    let guard = pm_arc.lock().unwrap_or_else(|e| e.into_inner());
                    let ids: Vec<String> = guard.plugins.keys().cloned().collect();
                    let pid = selected_pid
                        .filter(|id| guard.plugins.contains_key(id))
                        .or_else(|| ids.first().cloned());
                    let snap = pid
                        .as_deref()
                        .and_then(|id| guard.plugins.get(id))
                        .map(|inst| inst.inspect_snapshot());
                    (ids, pid, snap)
                };

                let mut selector_row = div()
                    .flex_none()
                    .px(px(10.0))
                    .py(px(6.0))
                    .border_b_1()
                    .border_color(theme.border)
                    .bg(theme.bg_header)
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0));

                let mut pid_pills = div().flex().flex_row().items_center().gap(px(4.0));
                for pid in &plugin_ids {
                    let is_sel = active_pid.as_deref() == Some(pid.as_str());
                    let pid_click = pid.clone();
                    let st_pick = self.studio.clone();
                    let mut btn = Button::new(SharedString::from(format!("dbg-plg-pick-{pid}")))
                        .xsmall()
                        .label(pid.clone());
                    btn = if is_sel { btn.outline() } else { btn.ghost() };
                    pid_pills = pid_pills.child(btn.on_click(move |_, _, cx| {
                        st_pick.update(cx, |s, cx| {
                            s.debug_plugin_id = Some(pid_click.clone());
                            cx.notify();
                        });
                    }));
                }

                let mut actions_row = div().flex().flex_row().items_center().gap(px(4.0));
                if let (Some(pid), Some(snap)) = (active_pid.clone(), snap_opt.as_ref()) {
                    let st_tr = self.studio.clone();
                    let pid_tr = pid.clone();
                    let trace_on = snap.debug_enabled;
                    actions_row = actions_row
                        .child(
                            Button::new("dbg-plugin-trace-toggle")
                                .xsmall()
                                .outline()
                                .label(if trace_on { "Trace: On" } else { "Trace: Off" })
                                .on_click(move |_, _, cx| {
                                    let pm = st_tr.read(cx).plugin_manager.clone();
                                    if let Ok(mut g) = pm.lock()
                                        && let Some(inst) = g.plugins.get_mut(&pid_tr)
                                    {
                                        inst.set_debug_enabled(!trace_on);
                                    }
                                    st_tr.update(cx, |_, cx| cx.notify());
                                }),
                        )
                        .child({
                            let st_rec = self.studio.clone();
                            let pid_rec = pid.clone();
                            let rec_on = snap.record_events;
                            Button::new("dbg-plugin-record-toggle")
                                .xsmall()
                                .ghost()
                                .label(if rec_on { "Rec: On" } else { "Rec: Off" })
                                .on_click(move |_, _, cx| {
                                    let pm = st_rec.read(cx).plugin_manager.clone();
                                    if let Ok(mut g) = pm.lock()
                                        && let Some(inst) = g.plugins.get_mut(&pid_rec)
                                    {
                                        inst.set_record_events(!rec_on);
                                    }
                                    st_rec.update(cx, |_, cx| cx.notify());
                                })
                        })
                        .child({
                            let st_rep = self.studio.clone();
                            let pid_rep = pid.clone();
                            Button::new("dbg-plugin-replay-btn")
                                .xsmall()
                                .ghost()
                                .label(format!("Replay ({})", snap.recorded_events.len()))
                                .on_click(move |_, _, cx| {
                                    let pm = st_rep.read(cx).plugin_manager.clone();
                                    if let Ok(mut g) = pm.lock()
                                        && let Some(inst) = g.plugins.get_mut(&pid_rep)
                                    {
                                        let evs = inst.inspect_snapshot().recorded_events;
                                        let _ = inst.replay_events(&evs);
                                    }
                                    st_rep.update(cx, |_, cx| cx.notify());
                                })
                        })
                        .child({
                            let st_rel = self.studio.clone();
                            let pid_rel = pid.clone();
                            Button::new("dbg-plugin-reload-btn")
                                .xsmall()
                                .ghost()
                                .label("Hot-Reload")
                                .on_click(move |_, _, cx| {
                                    st_rel.update(cx, |s, cx| {
                                        let _ = s.reload_plugins(Some(&pid_rel), false, cx);
                                    });
                                })
                        })
                        .child({
                            let st_sb = self.studio.clone();
                            let pid_sb = pid.clone();
                            Button::new("dbg-plugin-sandbox-btn")
                                .xsmall()
                                .outline()
                                .label("Sandbox IDE Host")
                                .tooltip("Launch isolated second TulStudio instance for this plugin")
                                .on_click(move |_, _, cx| {
                                    st_sb.update(cx, |s, cx| {
                                        s.launch_plugin_sandbox_host(&pid_sb, cx);
                                    });
                                })
                        })
                        .child({
                            let st_nat = self.studio.clone();
                            let pid_nat = pid.clone();
                            Button::new("dbg-plugin-native-btn")
                                .xsmall()
                                .outline()
                                .label("Debug Native")
                                .tooltip("Build native debug binary and start Tier 2 debug proxy")
                                .on_click(move |_, _, cx| {
                                    st_nat.update(cx, |s, cx| {
                                        s.build_and_debug_native_plugin(&pid_nat, cx);
                                    });
                                })
                        })
                        .child({
                            let st_nsb = self.studio.clone();
                            let pid_nsb = pid.clone();
                            Button::new("dbg-plugin-native-sandbox-btn")
                                .xsmall()
                                .outline()
                                .label("Debug Native (Sandbox IDE)")
                                .tooltip("Build native debug binary and debug against a separate Sandbox IDE Host")
                                .on_click(move |_, _, cx| {
                                    st_nsb.update(cx, |s, cx| {
                                        s.build_and_debug_native_plugin_in_sandbox(&pid_nsb, cx);
                                    });
                                })
                        })
                        .child({
                            let st_clr = self.studio.clone();
                            let pid_clr = pid;
                            Button::new("dbg-plugin-clear-btn")
                                .xsmall()
                                .ghost()
                                .label("Clear")
                                .on_click(move |_, _, cx| {
                                    let pm = st_clr.read(cx).plugin_manager.clone();
                                    if let Ok(mut g) = pm.lock()
                                        && let Some(inst) = g.plugins.get_mut(&pid_clr)
                                    {
                                        inst.clear_debug_trace();
                                    }
                                    st_clr.update(cx, |_, cx| cx.notify());
                                })
                        });
                }
                selector_row = selector_row.child(pid_pills).child(actions_row);

                let content = if let Some(snap) = snap_opt {
                    let mut trace_col = div()
                        .id("dbg-plugin-trace-scroll")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .p(px(8.0))
                        .flex()
                        .flex_col()
                        .gap(px(3.0));

                    if snap.recent_traces.is_empty() {
                        trace_col = trace_col.child(
                            div()
                                .flex_none()
                                .text_size(px(11.5))
                                .text_color(theme.text_secondary)
                                .child("No traces yet. Enable Trace and interact with the plugin."),
                        );
                    } else {
                        for tr in snap.recent_traces.iter().rev() {
                            let kind_str = match tr.kind {
                                tul_plugin_host::TraceKind::ExportCall => "EXPORT",
                                tul_plugin_host::TraceKind::HostImport => "HOST",
                                tul_plugin_host::TraceKind::Trap => "TRAP",
                                tul_plugin_host::TraceKind::Lifecycle => "LIFE",
                            };
                            trace_col = trace_col.child(
                                div()
                                    .flex_none()
                                    .w_full()
                                    .px(px(8.0))
                                    .py(px(4.0))
                                    .rounded(px(5.0))
                                    .bg(theme.bg_tab)
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(8.0))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .overflow_x_hidden()
                                            .whitespace_nowrap()
                                            .truncate()
                                            .text_size(px(11.0))
                                            .child(format!(
                                                "#{} [{kind_str}] {} — {}",
                                                tr.seq, tr.name, tr.summary
                                            )),
                                    )
                                    .child(
                                        div()
                                            .flex_none()
                                            .text_size(px(10.0))
                                            .text_color(theme.text_secondary)
                                            .child(format!(
                                                "rc={} · {}f · {}µs",
                                                tr.result_code, tr.fuel_used, tr.duration_us
                                            )),
                                    ),
                            );
                        }
                    }

                    let mut kv_col = div()
                        .id("dbg-plugin-kv-scroll")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .p(px(8.0))
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            div()
                                .flex_none()
                                .text_size(px(11.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text_secondary)
                                .child(format!(
                                    "Fuel: {} calls · peak {} · traps {}",
                                    snap.fuel_stats.total_calls,
                                    snap.fuel_stats.peak_call_fuel,
                                    snap.fuel_stats.total_traps
                                )),
                        );

                    if let Some(ref err) = snap.last_error {
                        kv_col = kv_col.child(
                            div()
                                .flex_none()
                                .p(px(6.0))
                                .rounded(px(5.0))
                                .bg(rgb(0x450a0a))
                                .text_size(px(11.0))
                                .text_color(rgb(0xfca5a5))
                                .child(format!("Last Trap/Error: {err}")),
                        );
                    }

                    for (k, v) in &snap.kv {
                        kv_col = kv_col.child(
                            div()
                                .flex_none()
                                .px(px(6.0))
                                .py(px(3.0))
                                .rounded(px(4.0))
                                .bg(theme.bg_tab)
                                .text_size(px(11.0))
                                .child(format!("KV {k} = {v}")),
                        );
                    }
                    for (k, v) in &snap.settings {
                        kv_col = kv_col.child(
                            div()
                                .flex_none()
                                .px(px(6.0))
                                .py(px(3.0))
                                .rounded(px(4.0))
                                .bg(theme.bg_tab)
                                .text_size(px(11.0))
                                .child(format!("Setting {k} = {v}")),
                        );
                    }

                    div()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .overflow_hidden()
                        .flex()
                        .flex_row()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .h_full()
                                .min_h_0()
                                .overflow_hidden()
                                .border_r_1()
                                .border_color(theme.border)
                                .flex()
                                .flex_col()
                                .child(trace_col),
                        )
                        .child(
                            div()
                                .w(px(340.0))
                                .flex_none()
                                .h_full()
                                .min_h_0()
                                .overflow_hidden()
                                .flex()
                                .flex_col()
                                .child(kv_col),
                        )
                } else {
                    div()
                        .flex_1()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(12.0))
                        .text_color(theme.text_secondary)
                        .child("No WASM plugins loaded.")
                };

                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .child(selector_row)
                    .child(content)
            }
        };

        div()
            .id("tul-studio-debugger-root")
            .test_support()
            .size_full()
            .overflow_hidden()
            .flex()
            .flex_row()
            .bg(theme.bg_panel)
            .text_color(theme.text_primary)
            .child(left_rail)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .child(top_bar)
                    .child(body),
            )
    }
}
