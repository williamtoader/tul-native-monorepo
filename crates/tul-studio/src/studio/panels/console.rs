use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::base::TestTextExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::tag::Tag;
use gpui_kit::component::{Disableable as _, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    div, px, rgb, AppContext, ClipboardItem, Context, Entity, FontWeight, InteractiveElement,
    IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, TestSupportExt as _, Window,
};
use tul_gpui::ComponentContext;
use tul_ui::ContextMenuItem;

use crate::runner::LogSource;
use crate::studio::panels::{empty_state, panel_toolbar, segmented_item, segmented_track};
use crate::studio::state::StudioState;

pub struct ConsolePanel {
    ctx: ComponentContext,
    studio: Entity<StudioState>,
    repl_input: Entity<InputState>,
    search_input: Entity<InputState>,
    last_recalled: Rc<RefCell<Option<String>>>,
    soft_wrap: bool,
}

impl ConsolePanel {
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

        let repl_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("JS REPL (↑↓ history, Tab complete) — e.g. await $('#id').bounds(), await focus()")
        });
        let search_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Filter logs..."));
        let last_recalled: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));

        let st_search = studio.clone();
        cx.subscribe(&search_input, move |_, state, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                let txt = state.read(cx).value().to_string();
                st_search.update(cx, |s, cx| {
                    s.console_search = txt;
                    cx.notify();
                });
            }
        })
        .detach();

        let st_ev = studio.clone();
        let recalled_sub = last_recalled.clone();
        cx.subscribe_in(
            &repl_input,
            window,
            move |_, state, ev: &InputEvent, window, cx| match ev {
                InputEvent::PressEnter { .. } => {
                    let code = state.read(cx).value().to_string();
                    if !code.trim().is_empty() {
                        *recalled_sub.borrow_mut() = Some(String::new());
                        state.update(cx, |s, cx| s.set_value("", window, cx));
                        st_ev.update(cx, |s, cx| s.eval_repl(code, cx));
                    }
                }
                InputEvent::Change => {
                    let current = state.read(cx).value().to_string();
                    let matches_recalled = recalled_sub
                        .borrow()
                        .as_ref()
                        .is_some_and(|r| r == &current);
                    if matches_recalled {
                        *recalled_sub.borrow_mut() = None;
                    } else {
                        *recalled_sub.borrow_mut() = None;
                        st_ev.update(cx, |s, _| s.repl_history.reset_cursor());
                    }
                }
                _ => {}
            },
        )
        .detach();

        Self {
            ctx,
            studio,
            repl_input,
            search_input,
            last_recalled,
            soft_wrap: true,
        }
    }

    fn autocomplete_repl(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.repl_input.read(cx).value().to_string();
        let cands = self.studio.read(cx).repl_complete(&current);
        if cands.is_empty() {
            return;
        }
        let next = if cands.len() == 1 {
            Some(cands[0].clone())
        } else {
            let mut prefix: Vec<char> = cands[0].chars().collect();
            for c in &cands[1..] {
                let cur: Vec<char> = c.chars().collect();
                let common = prefix.iter().zip(cur.iter()).take_while(|(a, b)| a == b).count();
                prefix.truncate(common);
            }
            let lcp: String = prefix.into_iter().collect();
            if lcp.chars().count() > current.chars().count() {
                Some(lcp)
            } else {
                let idx = cands
                    .iter()
                    .position(|c| c == &current)
                    .map_or(0, |i| (i + 1) % cands.len());
                Some(cands[idx].clone())
            }
        };
        if let Some(val) = next {
            self.repl_input.update(cx, |s, cx| s.set_value(val, window, cx));
        }
    }

    fn navigate_history(
        &mut self,
        up: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = self.repl_input.read(cx).value().to_string();
        let next_val = self.studio.update(cx, |s, _| {
            if up {
                s.repl_history.prev_entry(&current).map(str::to_string)
            } else {
                s.repl_history.next_entry().map(str::to_string)
            }
        });
        if let Some(val) = next_val {
            *self.last_recalled.borrow_mut() = Some(val.clone());
            self.repl_input
                .update(cx, |s, cx| s.set_value(val, window, cx));
        }
    }
}

impl Render for ConsolePanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.ctx.theme(cx);
        let (logs, filter, search, event_monitor, repl_busy, is_connected) = {
            let s = self.studio.read(cx);
            (
                s.logs.clone(),
                s.console_filter,
                s.console_search.trim().to_ascii_lowercase(),
                s.event_monitor,
                s.repl_busy,
                s.is_connected(),
            )
        };

        let filtered: Vec<_> = logs
            .into_iter()
            .filter(|entry| filter.is_none_or(|f| entry.source == f))
            .filter(|entry| search.is_empty() || entry.text.to_ascii_lowercase().contains(&search))
            .collect();

        let filters = [
            ("All", None),
            ("Stdout", Some(LogSource::Stdout)),
            ("Stderr", Some(LogSource::Stderr)),
            ("Studio", Some(LogSource::Studio)),
        ];

        let mut filter_bar = segmented_track(&theme);
        for (idx, (label, src)) in filters.into_iter().enumerate() {
            let st_f = self.studio.clone();
            let active = filter == src;
            let b = segmented_item(
                SharedString::from(format!("console-filter-{idx}")),
                label,
                None,
                active,
            );
            filter_bar = filter_bar.child(b.on_click(move |_, _, cx| {
                st_f.update(cx, |s, cx| {
                    s.console_filter = src;
                    cx.notify();
                });
            }));
        }

        let st_clear = self.studio.clone();
        let st_run = self.studio.clone();
        let st_reset = self.studio.clone();
        let st_events = self.studio.clone();
        let repl_input_for_run = self.repl_input.clone();
        let entry_count = filtered.len();

        let soft_wrap = self.soft_wrap;

        let mut list = div()
            .id("tul-studio-console-scroll")
            .flex_1()
            .min_h_0()
            .min_w_0()
            .size_full()
            .when(soft_wrap, |d| d.overflow_y_scroll().overflow_x_hidden())
            .when(!soft_wrap, |d| d.overflow_scroll())
            .p(px(12.0))
            .bg(theme.bg_console)
            .text_color(theme.text_console)
            .font_family(theme.mono_font_family.clone())
            .text_size(px(12.0))
            .flex()
            .flex_col()
            .gap(px(3.0));

        let all_logs_text: String = filtered
            .iter()
            .map(|e| {
                let tag = match e.source {
                    LogSource::Stdout => "[STDOUT]",
                    LogSource::Stderr => "[STDERR]",
                    LogSource::Studio => "[STUDIO]",
                };
                format!("{tag} {}", e.text)
            })
            .collect::<Vec<_>>()
            .join("\n");

        if filtered.is_empty() {
            list = list.child(empty_state(
                IconName::Terminal,
                "DevTools Console & Logs",
                "Evaluate JS expressions below (e.g. await $('#id').bounds(), await audit(), help()) or stream sandbox stdout/stderr.",
                None,
                &theme,
            ));
        } else {
            for (i, entry) in filtered.into_iter().enumerate() {
                let entry_source = entry.source;
                let (tag_str, color) = match entry.source {
                    LogSource::Stdout => ("[STDOUT]", theme.text_console),
                    LogSource::Stderr => ("[STDERR]", rgb(0xf87171).into()),
                    LogSource::Studio => {
                        if entry.text.starts_with('>') {
                            ("[REPL]", theme.text_primary)
                        } else if entry.text.starts_with('←') {
                            ("[REPL]", rgb(0x4ade80).into())
                        } else if entry.text.starts_with('✗') {
                            ("[REPL]", rgb(0xf87171).into())
                        } else {
                            ("[STUDIO]", theme.accent)
                        }
                    }
                };
                let full_line = format!("{tag_str} {}", entry.text);
                let line_copy = full_line.clone();
                let all_copy = all_logs_text.clone();
                let st_ctx = self.studio.clone();
                list = list.child(
                    div()
                        .id(SharedString::from(format!("console-line-{i}")))
                        .test_support()
                        .w_full()
                        .min_w_0()
                        .flex()
                        .flex_row()
                        .items_start()
                        .gap(px(8.0))
                        .on_mouse_down(MouseButton::Right, move |ev: &MouseDownEvent, _, cx| {
                            let line_c = line_copy.clone();
                            let all_c = all_copy.clone();
                            let st_filt = st_ctx.clone();
                            let st_all = st_ctx.clone();
                            let st_clr = st_ctx.clone();
                            let filt_label = match entry_source {
                                LogSource::Stdout => "Filter: Only Stdout",
                                LogSource::Stderr => "Filter: Only Stderr",
                                LogSource::Studio => "Filter: Only Studio",
                            };
                            let items = vec![
                                ContextMenuItem::action("con-copy-line", "Copy Line", move |_, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(line_c.clone()));
                                })
                                .with_icon(IconName::Copy),
                                ContextMenuItem::action(
                                    "con-copy-all",
                                    "Copy All Logs",
                                    move |_, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(all_c.clone()));
                                    },
                                ),
                                ContextMenuItem::Separator,
                                ContextMenuItem::action("con-filter-lvl", filt_label, move |_, cx| {
                                    st_filt.update(cx, |s, cx| {
                                        s.console_filter = Some(entry_source);
                                        cx.notify();
                                    });
                                }),
                                ContextMenuItem::action(
                                    "con-filter-clear",
                                    "Show All Levels",
                                    move |_, cx| {
                                        st_all.update(cx, |s, cx| {
                                            s.console_filter = None;
                                            cx.notify();
                                        });
                                    },
                                ),
                                ContextMenuItem::Separator,
                                ContextMenuItem::action(
                                    "con-clear",
                                    "Clear Console",
                                    move |_, cx| {
                                        st_clr.update(cx, |s, cx| s.clear_logs(cx));
                                    },
                                )
                                .with_danger(true),
                            ];
                            st_ctx.update(cx, |s, cx| s.open_context_menu(ev.position, items, cx));
                            cx.stop_propagation();
                        })
                        .child(
                            div()
                                .flex_none()
                                .whitespace_nowrap()
                                .text_color(color)
                                .child(tag_str),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .when(soft_wrap, |d| d.whitespace_normal())
                                .when(!soft_wrap, |d| d.whitespace_nowrap())
                                .text_color(color)
                                .test_text(full_line)
                                .child(entry.text),
                        ),
                );
            }
        }

        let repl_bar = div()
            .id("console-repl-bar")
            .test_support()
            .flex_none()
            .px(px(10.0))
            .py(px(6.0))
            .bg(theme.bg_tab)
            .border_t_1()
            .border_color(theme.border)
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.0))
            .child(
                div()
                    .flex_none()
                    .font_family(theme.mono_font_family.clone())
                    .font_weight(FontWeight::BOLD)
                    .text_size(px(13.0))
                    .text_color(if is_connected {
                        theme.accent
                    } else {
                        theme.text_secondary
                    })
                    .child(">"),
            )
            .child(
                div()
                    .id("console-repl-input")
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .capture_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                        let m = &ev.keystroke.modifiers;
                        if !m.control && !m.alt && !m.platform && !m.function {
                            match ev.keystroke.key.as_str() {
                                "up" => {
                                    this.navigate_history(true, window, cx);
                                    cx.stop_propagation();
                                }
                                "down" => {
                                    this.navigate_history(false, window, cx);
                                    cx.stop_propagation();
                                }
                                "tab" => {
                                    this.autocomplete_repl(window, cx);
                                    cx.stop_propagation();
                                }
                                _ => {}
                            }
                        }
                    }))
                    .child(Input::new(&self.repl_input).xsmall()),
            )
            .child(
                Button::new("console-repl-run-btn")
                    .secondary()
                    .xsmall()
                    .disabled(repl_busy)
                    .icon(IconName::Play)
                    .label(if repl_busy { "…" } else { "Eval" })
                    .tooltip("Evaluate JavaScript in DevTools REPL (Enter)")
                    .on_click(move |_, window, cx| {
                        let code = repl_input_for_run.read(cx).value().to_string();
                        if !code.trim().is_empty() {
                            repl_input_for_run.update(cx, |s, cx| s.set_value("", window, cx));
                            st_run.update(cx, |s, cx| s.eval_repl(code, cx));
                        }
                    }),
            )
            .child(
                Button::new("console-repl-reset-btn")
                    .ghost()
                    .xsmall()
                    .min_w(px(22.0))
                    .icon(IconName::RotateCcw)
                    .label("Reset")
                    .tooltip("Reset JS REPL Context")
                    .on_click(move |_, _, cx| {
                        st_reset.update(cx, |s, cx| s.reset_repl(cx));
                    }),
            );

        div()
            .id("tul-studio-console-root")
            .test_support()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.bg_console)
            .text_color(theme.text_primary)
            .child(
                panel_toolbar(&theme)
                    .child(filter_bar)
                    .child(
                        div()
                            .id("console-search-input")
                            .w(px(160.0))
                            .child(Input::new(&self.search_input).xsmall()),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .child(Tag::secondary().outline().child(format!("{entry_count} lines")))
                            .child({
                                let b = Button::new("console-events-btn")
                                    .xsmall()
                                    .label(if event_monitor { "Events: On" } else { "Events" })
                                    .tooltip("Monitor live keystrokes & mouse clicks");
                                let b = if event_monitor {
                                    b.info().outline()
                                } else {
                                    b.ghost()
                                };
                                b.on_click(move |_, _, cx| {
                                    st_events.update(cx, |s, cx| s.toggle_event_monitor(cx));
                                })
                            })
                            .child({
                                let b = Button::new("console-wrap-btn")
                                    .xsmall()
                                    .label("Wrap")
                                    .tooltip("Toggle Soft Wrap");
                                let b = if soft_wrap {
                                    b.secondary()
                                } else {
                                    b.ghost()
                                };
                                b.on_click(cx.listener(|this, _, _, cx| {
                                    this.soft_wrap = !this.soft_wrap;
                                    cx.notify();
                                }))
                            })
                            .child(
                                Button::new("console-clear-btn")
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::Trash)
                                    .label("Clear")
                                    .tooltip("Clear Console — discards captured logs")
                                    .on_click(move |_, _, cx| {
                                        st_clear.update(cx, |s, cx| s.clear_logs(cx));
                                    }),
                            ),
                    ),
            )
            .child(list)
            .child(repl_bar)
    }
}
