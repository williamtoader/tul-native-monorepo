use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Editor, EditorState, InputEvent};
use gpui_kit::component::tag::Tag;
use gpui_kit::component::Sizable as _;
use gpui_kit::{
    div, px, rgb, rgba, AppContext, Context, CursorStyle, Entity, FontWeight, InteractiveElement,
    IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled,
    TestSupportExt as _, Window,
};
use tul_gpui::ComponentContext;

use crate::script::TestStep;
use crate::studio::panels::{panel_toolbar, section_heading, segmented_item, segmented_track, v_divider};
use crate::studio::state::{ScriptMode, StudioState};

pub struct ScriptEditorPanel {
    ctx: ComponentContext,
    studio: Entity<StudioState>,
    editor_state: Entity<EditorState>,
    ts_editor_state: Entity<EditorState>,
    synced_revision: u64,
    synced_ts_revision: u64,
    json_error: Option<String>,
}

impl ScriptEditorPanel {
    pub fn new(
        ctx: ComponentContext,
        studio: Entity<StudioState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&studio, |_, _, cx| cx.notify()).detach();

        let (initial_json, rev, initial_ts, ts_rev) = {
            let s = studio.read(cx);
            let txt = serde_json::to_string_pretty(&s.script).unwrap_or_default();
            (txt, s.script_revision, s.ts_source.clone(), s.ts_revision)
        };

        let editor_state = cx.new(|cx| {
            EditorState::new(window, cx)
                .default_value(initial_json)
                .line_number(true)
                .language("json")
        });

        let ts_editor_state = cx.new(|cx| {
            EditorState::new(window, cx)
                .default_value(initial_ts)
                .line_number(true)
                .language("typescript")
        });

        let st_ts = studio.clone();
        cx.subscribe(&ts_editor_state, move |_, state, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                let val = state.read(cx).value().to_string();
                st_ts.update(cx, |s, _| s.set_ts_source(val));
            }
        })
        .detach();

        Self {
            ctx,
            studio,
            editor_state,
            ts_editor_state,
            synced_revision: rev,
            synced_ts_revision: ts_rev,
            json_error: None,
        }
    }

    fn apply_editor_json(&mut self, cx: &mut Context<Self>) {
        let raw = self.editor_state.read(cx).value().to_string();
        let res = self.studio.update(cx, |s, cx| s.apply_script_json(&raw, cx));
        match res {
            Ok(()) => {
                self.json_error = None;
                self.synced_revision = self.studio.read(cx).script_revision;
            }
            Err(err) => {
                self.json_error = Some(err);
            }
        }
        cx.notify();
    }
}

impl Render for ScriptEditorPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.ctx.theme(cx);
        let (
            mode,
            script_name,
            steps,
            rev,
            ts_rev,
            is_running,
            pretty_json,
            next_ts,
            suite_dir_name,
            suite_scripts,
            active_suite_idx,
            suite_results,
        ) = {
            let s = self.studio.read(cx);
            let json = if s.script_revision != self.synced_revision {
                serde_json::to_string_pretty(&s.script).ok()
            } else {
                None
            };
            let ts = if s.ts_revision != self.synced_ts_revision {
                Some(s.ts_source.clone())
            } else {
                None
            };
            let suite_name = s.suite_dir.as_ref().map(|d| {
                d.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| d.display().to_string())
            });
            (
                s.script_mode,
                s.script.name.clone(),
                s.script.steps.clone(),
                s.script_revision,
                s.ts_revision,
                s.is_running_script,
                json,
                ts,
                suite_name,
                s.suite_scripts.clone(),
                s.active_suite_index,
                s.suite_results.clone(),
            )
        };

        if let Some(txt) = pretty_json {
            self.synced_revision = rev;
            self.json_error = None;
            self.editor_state
                .update(cx, |s, cx| s.set_value(txt, window, cx));
        }

        if let Some(ts) = next_ts {
            self.synced_ts_revision = ts_rev;
            self.ts_editor_state
                .update(cx, |s, cx| s.set_value(ts, window, cx));
        }

        let st_mode_ts = self.studio.clone();
        let st_mode_json = self.studio.clone();
        let st_p0 = self.studio.clone();
        let st_p1 = self.studio.clone();
        let st_p2 = self.studio.clone();
        let st_ts0 = self.studio.clone();
        let st_ts1 = self.studio.clone();
        let st_ts2 = self.studio.clone();
        let st_open_folder = self.studio.clone();
        let st_reload_suite = self.studio.clone();
        let st_close_suite = self.studio.clone();
        let st_run_suite = self.studio.clone();
        let st_sync_ts = self.studio.clone();
        let st_run = self.studio.clone();
        let st_clear = self.studio.clone();
        let st_shot_step = self.studio.clone();
        let ts_ed_for_run = self.ts_editor_state.clone();

        let mut step_list = div()
            .id("tul-studio-script-steps")
            .max_h(px(210.0))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(4.0));

        if steps.is_empty() {
            step_list = step_list.child(
                div()
                    .p(px(10.0))
                    .rounded(px(6.0))
                    .bg(theme.bg_tab)
                    .text_size(px(12.0))
                    .text_color(theme.text_secondary)
                    .child("No steps yet. Enable Record mode, pick elements in Inspector, or load a preset."),
            );
        } else {
            for (idx, step) in steps.into_iter().enumerate() {
                let summary = step.summary();
                let step_run = step.clone();
                let st_one = self.studio.clone();
                let st_del = self.studio.clone();

                step_list = step_list.child(
                    div()
                        .id(SharedString::from(format!("script-step-row-{idx}")))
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
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(6.0))
                                .child(Tag::secondary().outline().child(format!("#{}", idx + 1)))
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .overflow_hidden()
                                        .child(summary),
                                ),
                        )
                        .child(
                            div()
                                .flex_none()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(4.0))
                                .child(
                                    Button::new(SharedString::from(format!("step-run-{idx}")))
                                        .outline()
                                        .xsmall()
                                        .icon(IconName::Play)
                                        .on_click(move |_, _, cx| {
                                            st_one.update(cx, |s, cx| {
                                                s.run_single_step(step_run.clone(), cx);
                                            });
                                        }),
                                )
                                .child(
                                    Button::new(SharedString::from(format!("step-del-{idx}")))
                                        .outline()
                                        .xsmall()
                                        .icon(IconName::Trash)
                                        .on_click(move |_, _, cx| {
                                            st_del.update(cx, |s, cx| s.remove_step(idx, cx));
                                        }),
                                ),
                        ),
                );
            }
        }

        let mode_track = segmented_track(&theme)
            .child(
                segmented_item("script-mode-ts", "TypeScript", None, mode == ScriptMode::TypeScript)
                    .on_click(move |_, _, cx| {
                        st_mode_ts.update(cx, |s, cx| s.set_script_mode(ScriptMode::TypeScript, cx));
                    }),
            )
            .child(
                segmented_item("script-mode-json", "JSON Steps", None, mode == ScriptMode::Json)
                    .on_click(move |_, _, cx| {
                        st_mode_json.update(cx, |s, cx| s.set_script_mode(ScriptMode::Json, cx));
                    }),
            );

        let mut right_controls = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(5.0))
            .child(
                Button::new("script-open-folder-btn")
                    .outline()
                    .xsmall()
                    .icon(IconName::FolderOpen)
                    .label("Suite…")
                    .tooltip("Open Test Suite Folder (⌘O)")
                    .on_click(move |_, _, cx| {
                        StudioState::open_suite_folder_dialog(st_open_folder.clone(), cx);
                    }),
            );

        if mode == ScriptMode::TypeScript {
            right_controls = right_controls.child(
                Button::new("script-sync-ts-btn")
                    .outline()
                    .xsmall()
                    .label("Sync → TS")
                    .tooltip("Regenerate TypeScript from JSON steps")
                    .on_click(move |_, _, cx| {
                        st_sync_ts.update(cx, |s, cx| s.sync_steps_to_ts(cx));
                    }),
            );
        } else {
            right_controls = right_controls
                .child(
                    Button::new("script-add-shot-btn")
                        .ghost()
                        .xsmall()
                        .icon(IconName::Image)
                        .label("+ Screenshot")
                        .on_click(move |_, _, cx| {
                            st_shot_step.update(cx, |s, cx| {
                                s.append_step(TestStep::Screenshot { name: None }, cx);
                            });
                        }),
                )
                .child(
                    Button::new("script-clear-btn")
                        .ghost()
                        .xsmall()
                        .label("Clear")
                        .on_click(move |_, _, cx| {
                            st_clear.update(cx, |s, cx| s.clear_steps(cx));
                        }),
                )
                .child(
                    Button::new("script-apply-json-btn")
                        .secondary()
                        .xsmall()
                        .icon(IconName::Check)
                        .label("Apply JSON")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.apply_editor_json(cx);
                        })),
                );
        }

        right_controls = right_controls
            .child(v_divider(&theme))
            .child(
                Button::new("script-run-btn")
                    .primary()
                    .xsmall()
                    .icon(IconName::Play)
                    .label(if is_running { "Running…" } else { "Run Script" })
                    .tooltip("Run Active Script (⌘R)")
                    .on_click(move |_, _, cx| {
                        if mode == ScriptMode::TypeScript {
                            let ts_val = ts_ed_for_run.read(cx).value().to_string();
                            st_run.update(cx, |s, cx| {
                                s.set_ts_source(ts_val);
                                s.run_active_script(cx);
                            });
                        } else {
                            st_run.update(cx, |s, cx| s.run_active_script(cx));
                        }
                    }),
            );

        let mut templates_strip = div()
            .flex_none()
            .px(px(10.0))
            .py(px(4.0))
            .bg(theme.bg_panel)
            .border_b_1()
            .border_color(theme.border)
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(4.0))
            .child(
                div()
                    .text_size(px(10.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text_secondary)
                    .mr(px(2.0))
                    .child("Templates:"),
            );

        if mode == ScriptMode::TypeScript {
            templates_strip = templates_strip
                .child(
                    Button::new("ts-preset-0")
                        .ghost()
                        .xsmall()
                        .label("Demo Form")
                        .on_click(move |_, _, cx| {
                            st_ts0.update(cx, |s, cx| s.load_ts_preset(0, cx));
                        }),
                )
                .child(
                    Button::new("ts-preset-1")
                        .ghost()
                        .xsmall()
                        .label("Tasks & Resize")
                        .on_click(move |_, _, cx| {
                            st_ts1.update(cx, |s, cx| s.load_ts_preset(1, cx));
                        }),
                )
                .child(
                    Button::new("ts-preset-2")
                        .ghost()
                        .xsmall()
                        .label("TulPaint Smoke")
                        .on_click(move |_, _, cx| {
                            st_ts2.update(cx, |s, cx| s.load_ts_preset(2, cx));
                        }),
                );
        } else {
            templates_strip = templates_strip
                .child(
                    Button::new("script-preset-0")
                        .ghost()
                        .xsmall()
                        .label("Demo Form")
                        .on_click(move |_, _, cx| {
                            st_p0.update(cx, |s, cx| s.load_preset_script(0, cx));
                        }),
                )
                .child(
                    Button::new("script-preset-1")
                        .ghost()
                        .xsmall()
                        .label("Tasks & Resize")
                        .on_click(move |_, _, cx| {
                            st_p1.update(cx, |s, cx| s.load_preset_script(1, cx));
                        }),
                )
                .child(
                    Button::new("script-preset-2")
                        .ghost()
                        .xsmall()
                        .label("TulRUST Demo")
                        .on_click(move |_, _, cx| {
                            st_p2.update(cx, |s, cx| s.load_preset_script(2, cx));
                        }),
                )
                .child(v_divider(&theme))
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(theme.text_secondary)
                        .child(script_name),
                );
        }

        let mut root = div()
            .id("tul-studio-script-editor-root")
            .test_support()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.bg_editor)
            .text_color(theme.text_primary)
            .child(panel_toolbar(&theme).child(mode_track).child(right_controls))
            .child(templates_strip);

        if let Some(folder_name) = suite_dir_name {
            let mut suite_tabs = div()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(2.0))
                .px(px(8.0))
                .pt(px(2.0))
                .bg(theme.bg_panel)
                .border_b_1()
                .border_color(theme.border);

            for (idx, item) in suite_scripts.iter().enumerate() {
                let is_active = active_suite_idx == Some(idx);
                let (status_dot, status_color) = match suite_results.get(&idx) {
                    Some(true) => ("✓", rgb(0x22c55e).into()),
                    Some(false) => ("✗", rgb(0xef4444).into()),
                    None => ("•", theme.text_secondary),
                };
                let display_name = if item.relative_path.ends_with(".ts")
                    || item.relative_path.ends_with(".json")
                {
                    item.relative_path.clone()
                } else {
                    format!("{} [{}]", item.relative_path, item.kind.label())
                };
                let st_sel = self.studio.clone();
                let hover_bg = theme.bg_tab;

                let tab = div()
                    .id(SharedString::from(format!("suite-script-{idx}")))
                    .px(px(9.0))
                    .py(px(5.0))
                    .rounded_t(px(5.0))
                    .cursor(CursorStyle::PointingHand)
                    .bg(if is_active {
                        theme.bg_editor
                    } else {
                        theme.bg_panel
                    })
                    .border_b_2()
                    .border_color(if is_active {
                        theme.accent
                    } else {
                        rgba(0x00000000).into()
                    })
                    .hover(move |s| s.bg(hover_bg))
                    .on_click(move |_, _, cx| {
                        st_sel.update(cx, |s, cx| s.select_suite_script(idx, cx));
                    })
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(5.0))
                    .child(
                        div()
                            .text_size(px(11.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(status_color)
                            .child(status_dot),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .font_weight(if is_active {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(if is_active {
                                theme.text_primary
                            } else {
                                theme.text_secondary
                            })
                            .child(display_name),
                    );

                suite_tabs = suite_tabs.child(tab);
            }

            root = root
                .child(
                    div()
                        .flex_none()
                        .px(px(10.0))
                        .py(px(5.0))
                        .bg(theme.bg_panel)
                        .border_b_1()
                        .border_color(theme.border)
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(6.0))
                                .child(section_heading("SUITE", &theme))
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(folder_name),
                                )
                                .child(
                                    Tag::secondary()
                                        .outline()
                                        .child(format!("{} scripts", suite_scripts.len())),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(4.0))
                                .child(
                                    Button::new("suite-run-all-btn")
                                        .outline()
                                        .xsmall()
                                        .icon(IconName::Play)
                                        .label(if is_running { "Running…" } else { "Run Suite" })
                                        .tooltip("Run Entire Test Suite (⌘⇧↵)")
                                        .on_click(move |_, _, cx| {
                                            st_run_suite.update(cx, |s, cx| s.run_suite_all(cx));
                                        }),
                                )
                                .child(
                                    Button::new("suite-reload-btn")
                                        .ghost()
                                        .xsmall()
                                        .icon(IconName::RotateCcw)
                                        .tooltip("Reload Suite Folder (⌘⇧R)")
                                        .on_click(move |_, _, cx| {
                                            st_reload_suite
                                                .update(cx, |s, cx| s.reload_suite_folder(cx));
                                        }),
                                )
                                .child(
                                    Button::new("suite-close-btn")
                                        .ghost()
                                        .xsmall()
                                        .icon(IconName::X)
                                        .tooltip("Close Suite Folder")
                                        .on_click(move |_, _, cx| {
                                            st_close_suite
                                                .update(cx, |s, cx| s.close_suite_folder(cx));
                                        }),
                                ),
                        ),
                )
                .child(suite_tabs);
        }

        if mode == ScriptMode::TypeScript {
            return root.child(
                div()
                    .flex_1()
                    .min_h_0()
                    .size_full()
                    .child(Editor::new(&self.ts_editor_state).h_full().bordered(false)),
            );
        }

        root = root.child(
            div()
                .flex_none()
                .p(px(10.0))
                .border_b_1()
                .border_color(theme.border)
                .bg(theme.bg_panel)
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(section_heading("INTERACTIVE STEPS", &theme))
                .child(step_list),
        );

        if let Some(ref err) = self.json_error {
            root = root.child(
                div()
                    .flex_none()
                    .px(px(12.0))
                    .py(px(6.0))
                    .bg(rgba(0xef444422))
                    .text_color(rgb(0xfca5a5))
                    .text_size(px(11.5))
                    .child(err.clone()),
            );
        }

        root.child(
            div()
                .flex_1()
                .min_h_0()
                .size_full()
                .child(Editor::new(&self.editor_state).h_full().bordered(false)),
        )
    }
}
