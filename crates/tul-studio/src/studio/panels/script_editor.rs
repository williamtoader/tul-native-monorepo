use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::highlighter::{Diagnostic, DiagnosticSeverity};
use gpui_kit::component::input::{
    Editor, EditorState, InputEvent, Position, RopeExt as _, TabSize,
};
use gpui_kit::component::tag::Tag;
use gpui_kit::component::Sizable as _;
use gpui_kit::{
    div, px, rgb, rgba, App, AppContext, Context, CursorStyle, Entity, Focusable as _, FontWeight,
    InteractiveElement, IntoElement, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, TestSupportExt as _, Window,
};
use tul_gpui::ComponentContext;

use crate::js_engine::SuiteScriptKind;
use crate::script::{TestScript, TestStep};
use crate::studio::commands::{effective_shortcut_by_id, format_shortcut_display};
use crate::studio::lsp::{attach_editor_intelligence, LspKind, LspManager, LspServerStatus};
use crate::studio::panels::{panel_toolbar, section_heading, segmented_item, segmented_track, v_divider};
use crate::studio::state::{EditorCommand, ScriptMode, StudioState};

pub struct ScriptEditorPanel {
    ctx: ComponentContext,
    studio: Entity<StudioState>,
    lsp_manager: Arc<LspManager>,
    editor_state: Entity<EditorState>,
    ts_editor_state: Entity<EditorState>,
    synced_revision: u64,
    synced_ts_revision: u64,
    synced_ts_lang: &'static str,
    ts_doc_path: PathBuf,
    last_ts_diag_rev: u64,
    soft_wrap: bool,
    json_error: Option<String>,
    synced_settings_rev: u64,
    last_editor_cmd_seq: u64,
}

impl ScriptEditorPanel {
    fn sync_json_diagnostics(editor: &mut EditorState, raw: &str) -> Option<String> {
        if let Some(diags) = editor.diagnostics_mut() {
            diags.clear();
        }
        match serde_json::from_str::<TestScript>(raw) {
            Ok(_) => None,
            Err(err) => {
                let line_count = editor.text().lines_len();
                if line_count > 0 {
                    let max_line = line_count.saturating_sub(1);
                    let line = err.line().saturating_sub(1).min(max_line) as u32;
                    let col = err.column().saturating_sub(1) as u32;
                    let start = Position::new(line, col);
                    let end = Position::new(line, col.saturating_add(1));
                    if let Some(diags) = editor.diagnostics_mut() {
                        diags.push(
                            Diagnostic::new(start..end, err.to_string())
                                .with_severity(DiagnosticSeverity::Error)
                                .with_source("json"),
                        );
                    }
                }
                Some(format!("Invalid script JSON: {err}"))
            }
        }
    }

    pub fn new(
        ctx: ComponentContext,
        studio: Entity<StudioState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&studio, |_, _, cx| cx.notify()).detach();

        let (
            initial_json,
            rev,
            initial_ts,
            ts_rev,
            ts_doc_path,
            json_doc_path,
            lsp_manager,
            settings,
            settings_rev,
            editor_cmd_seq,
        ) = {
            let s = studio.read(cx);
            let txt = serde_json::to_string_pretty(&s.script).unwrap_or_default();
            let doc_path = s.project_root.join(".tul_studio_script.ts");
            let json_path = s.project_root.join(".tul_studio_script.json");
            (
                txt,
                s.script_revision,
                s.ts_source.clone(),
                s.ts_revision,
                doc_path,
                json_path,
                s.lsp_manager.clone(),
                s.settings.clone(),
                s.settings_revision,
                s.editor_command_seq,
            )
        };

        lsp_manager.did_open(&ts_doc_path, initial_ts.clone());
        let tab_size = settings.effective_tab_size("typescript");

        let studio_for_json_lsp = studio.clone();
        let lsp_for_json = lsp_manager.clone();
        let editor_state = cx.new(|cx| {
            let mut st = EditorState::new(window, cx)
                .default_value(initial_json)
                .language("json")
                .line_number(settings.line_numbers)
                .folding(settings.folding)
                .indent_guides(settings.indent_guides)
                .searchable(true)
                .auto_close(settings.auto_close_brackets)
                .smart_indent(settings.smart_indent)
                .soft_wrap(settings.soft_wrap)
                .tab_size(TabSize {
                    tab_size,
                    hard_tabs: settings.hard_tabs,
                });
            attach_editor_intelligence(
                &mut st,
                lsp_for_json,
                studio_for_json_lsp,
                json_doc_path,
                "json",
                None,
            );
            st
        });

        let studio_for_ts_lsp = studio.clone();
        let ts_path_for_lsp = ts_doc_path.clone();
        let ts_editor_state = cx.new(|cx| {
            let mut st = EditorState::new(window, cx)
                .default_value(initial_ts)
                .language("typescript")
                .line_number(settings.line_numbers)
                .folding(settings.folding)
                .indent_guides(settings.indent_guides)
                .searchable(true)
                .auto_close(settings.auto_close_brackets)
                .smart_indent(settings.smart_indent)
                .soft_wrap(settings.soft_wrap)
                .tab_size(TabSize {
                    tab_size,
                    hard_tabs: settings.hard_tabs,
                });
            attach_editor_intelligence(
                &mut st,
                lsp_manager.clone(),
                studio_for_ts_lsp,
                ts_path_for_lsp,
                "typescript",
                Some(LspKind::TypeScript),
            );
            st
        });

        let st_ts = studio.clone();
        let ts_path_change = ts_doc_path.clone();
        cx.subscribe(&ts_editor_state, move |_, state, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                let val = state.read(cx).value().to_string();
                st_ts.read(cx).lsp_manager.did_change(&ts_path_change, val.clone());
                st_ts.update(cx, |s, _| {
                    s.bump_buffer_rev(&ts_path_change);
                    s.set_ts_source(val);
                });
                cx.notify();
            }
        })
        .detach();

        cx.subscribe(&editor_state, |this, state, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                let raw = state.read(cx).value().to_string();
                let err = state.update(cx, |ed, _| Self::sync_json_diagnostics(ed, &raw));
                this.json_error = err;
                cx.notify();
            }
        })
        .detach();

        Self {
            ctx,
            studio,
            lsp_manager,
            editor_state,
            ts_editor_state,
            synced_revision: rev,
            synced_ts_revision: ts_rev,
            synced_ts_lang: "typescript",
            ts_doc_path,
            last_ts_diag_rev: 0,
            soft_wrap: settings.soft_wrap,
            json_error: None,
            synced_settings_rev: settings_rev,
            last_editor_cmd_seq: editor_cmd_seq,
        }
    }

    fn is_target_editor(&self, window: &Window, cx: &App) -> bool {
        if self.ts_editor_state.read(cx).focus_handle(cx).is_focused(window)
            || self.editor_state.read(cx).focus_handle(cx).is_focused(window)
        {
            return true;
        }
        let ws = self.ctx.workspace.read(cx);
        let active_comp_id = ws
            .engine
            .active_stack()
            .and_then(|sid| ws.engine.node(sid))
            .and_then(|s| s.as_stack().and_then(|st| s.children.get(st.active_child_index)))
            .cloned();
        let active_comp_name = active_comp_id
            .as_ref()
            .and_then(|cid| ws.engine.get_component_by_id(cid))
            .and_then(|n| n.as_component())
            .map(|c| c.component_name.as_str());
        match active_comp_name {
            Some("script_editor") => active_comp_id.as_ref() == Some(&self.ctx.component_id),
            Some("file_editor") => false,
            _ => self.studio.read(cx).active_file_path.is_none(),
        }
    }

    fn apply_editor_json(&mut self, cx: &mut Context<Self>) {
        let raw = self.editor_state.read(cx).value().to_string();
        self.editor_state
            .update(cx, |ed, _| Self::sync_json_diagnostics(ed, &raw));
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
            let mgr = self.studio.read(cx).lsp_manager.clone();
            mgr.did_change(&self.ts_doc_path, ts.clone());
            self.ts_editor_state
                .update(cx, |s, cx| s.set_value(ts, window, cx));
        }

        let (
            ts_diag_rev,
            ts_diags,
            ts_lsp_status,
            settings,
            settings_rev,
            editor_cmd_seq,
            pending_editor_cmd,
        ) = {
            let s = self.studio.read(cx);
            (
                s.lsp_diagnostics_rev,
                s.lsp_diagnostics
                    .get(&self.ts_doc_path)
                    .cloned()
                    .unwrap_or_default(),
                s.lsp_ts_status.clone(),
                s.settings.clone(),
                s.settings_revision,
                s.editor_command_seq,
                s.pending_editor_command,
            )
        };

        if settings_rev != self.synced_settings_rev {
            self.synced_settings_rev = settings_rev;
            self.soft_wrap = settings.soft_wrap;
            let tab_size = settings.effective_tab_size("typescript");
            let hard_tabs = settings.hard_tabs;
            let line_number = settings.line_numbers;
            let folding = settings.folding;
            let indent_guides = settings.indent_guides;
            let auto_close = settings.auto_close_brackets;
            let smart_indent = settings.smart_indent;
            let wrap = settings.soft_wrap;
            for ed_state in [&self.ts_editor_state, &self.editor_state] {
                ed_state.update(cx, |ed, cx| {
                    ed.set_soft_wrap(wrap, window, cx);
                    ed.set_line_number(line_number, window, cx);
                    ed.set_folding(folding, window, cx);
                    ed.set_indent_guides(indent_guides, window, cx);
                    ed.set_auto_close(auto_close, window, cx);
                    ed.set_smart_indent(smart_indent, window, cx);
                    ed.set_tab_size(
                        TabSize {
                            tab_size,
                            hard_tabs,
                        },
                        cx,
                    );
                });
            }
        }

        if editor_cmd_seq != self.last_editor_cmd_seq {
            self.last_editor_cmd_seq = editor_cmd_seq;
            if let Some(cmd) = pending_editor_cmd
                && self.is_target_editor(window, cx)
            {
                let target = if mode == ScriptMode::TypeScript {
                    &self.ts_editor_state
                } else {
                    &self.editor_state
                };
                target.update(cx, |ed, cx| match cmd {
                    EditorCommand::TriggerCompletions => ed.show_completions(window, cx),
                    EditorCommand::FoldAll => ed.fold_all(cx),
                    EditorCommand::UnfoldAll => ed.unfold_all(cx),
                    EditorCommand::OpenFind => {
                        ed.focus(window, cx);
                        ed.open_search(false, cx);
                    }
                    EditorCommand::OpenReplace => {
                        ed.focus(window, cx);
                        ed.open_search(true, cx);
                    }
                    EditorCommand::ToggleSoftWrap => {}
                });
            }
        }
        if ts_diag_rev != self.last_ts_diag_rev {
            self.last_ts_diag_rev = ts_diag_rev;
            self.ts_editor_state.update(cx, |ed, cx| {
                let line_count = ed.text().lines_len();
                if let Some(set) = ed.diagnostics_mut() {
                    set.clear();
                    if line_count > 0 {
                        let max_line = line_count.saturating_sub(1) as u32;
                        for mut d in ts_diags {
                            d.range.start.line = d.range.start.line.min(max_line);
                            d.range.end.line = d.range.end.line.min(max_line);
                            set.push(Diagnostic::from(d));
                        }
                    }
                }
                cx.notify();
            });
        }

        let target_ts_lang = active_suite_idx
            .and_then(|idx| suite_scripts.get(idx))
            .map(|item| match item.kind {
                SuiteScriptKind::JavaScript => "javascript",
                _ => "typescript",
            })
            .unwrap_or("typescript");
        if target_ts_lang != self.synced_ts_lang {
            self.synced_ts_lang = target_ts_lang;
            self.ts_editor_state
                .update(cx, |ed, cx| ed.set_highlighter(target_ts_lang, cx));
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

        let mut templates_left = div()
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
            templates_left = templates_left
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
            templates_left = templates_left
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

        let wrap_btn = if self.soft_wrap {
            Button::new("script-editor-wrap-btn").secondary()
        } else {
            Button::new("script-editor-wrap-btn").ghost()
        }
        .xsmall()
        .label("Wrap")
        .tooltip("Toggle Soft Wrap")
        .on_click(cx.listener(|this, _, window, cx| {
            this.soft_wrap = !this.soft_wrap;
            let wrap = this.soft_wrap;
            this.ts_editor_state
                .update(cx, |ed, cx| ed.set_soft_wrap(wrap, window, cx));
            this.editor_state
                .update(cx, |ed, cx| ed.set_soft_wrap(wrap, window, cx));
            cx.notify();
        }));

        let editor_utils = div()
            .flex_none()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(2.0))
            .child(
                Button::new("script-editor-complete-btn")
                    .ghost()
                    .xsmall()
                    .icon(IconName::Sparkles)
                    .label("Complete")
                    .tooltip(format!(
                        "Trigger Code Completions ({})",
                        effective_shortcut_by_id("editor.trigger_completions", &settings)
                            .map(|s| format_shortcut_display(&s))
                            .unwrap_or_else(|| "Unbound".to_string())
                    ))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let target = if mode == ScriptMode::TypeScript {
                            &this.ts_editor_state
                        } else {
                            &this.editor_state
                        };
                        target.update(cx, |ed, cx| ed.show_completions(window, cx));
                    })),
            )
            .child(
                Button::new("script-editor-find-btn")
                    .ghost()
                    .xsmall()
                    .icon(IconName::Search)
                    .label("Find")
                    .tooltip("Find & Replace (⌘F)")
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let target = if mode == ScriptMode::TypeScript {
                            &this.ts_editor_state
                        } else {
                            &this.editor_state
                        };
                        target.update(cx, |ed, cx| {
                            ed.focus(window, cx);
                            ed.open_search(false, cx);
                        });
                    })),
            )
            .child(wrap_btn)
            .child(
                Button::new("script-editor-fold-btn")
                    .ghost()
                    .xsmall()
                    .label("Fold")
                    .tooltip("Fold All Blocks")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let target = if mode == ScriptMode::TypeScript {
                            &this.ts_editor_state
                        } else {
                            &this.editor_state
                        };
                        target.update(cx, |ed, cx| ed.fold_all(cx));
                    })),
            )
            .child(
                Button::new("script-editor-unfold-btn")
                    .ghost()
                    .xsmall()
                    .label("Unfold")
                    .tooltip("Unfold All Blocks")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let target = if mode == ScriptMode::TypeScript {
                            &this.ts_editor_state
                        } else {
                            &this.editor_state
                        };
                        target.update(cx, |ed, cx| ed.unfold_all(cx));
                    })),
            );

        let templates_strip = div()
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
            .justify_between()
            .gap(px(6.0))
            .child(templates_left)
            .child(editor_utils);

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

        let (cursor_pos, line_count, lang_label) = if mode == ScriptMode::TypeScript {
            let ed = self.ts_editor_state.read(cx);
            let lang = if self.synced_ts_lang == "javascript" {
                "JavaScript"
            } else {
                "TypeScript"
            };
            (ed.cursor_position(), ed.text().lines_len(), lang)
        } else {
            let ed = self.editor_state.read(cx);
            (ed.cursor_position(), ed.text().lines_len(), "JSON")
        };

        let mut status_left = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .child(Tag::secondary().outline().child(lang_label))
            .child(format!("{line_count} lines"));

        if mode == ScriptMode::TypeScript {
            let st_ts_retry = self.studio.clone();
            match ts_lsp_status {
                LspServerStatus::Unavailable(msg) | LspServerStatus::Error(msg) => {
                    let short = if msg.contains("Fallback") || msg.contains("fallback") {
                        "Fallback"
                    } else {
                        "Error"
                    };
                    status_left = status_left.child(
                        Button::new("script-editor-lsp-retry-btn")
                            .ghost()
                            .xsmall()
                            .label(format!("LSP: {short} (Retry)"))
                            .tooltip(msg)
                            .on_click(move |_, _, cx| {
                                st_ts_retry
                                    .read(cx)
                                    .lsp_manager
                                    .clone()
                                    .retry(LspKind::TypeScript);
                            }),
                    );
                }
                other => {
                    status_left = status_left.child(
                        Tag::secondary()
                            .outline()
                            .child(format!("LSP: {}", other.short_label())),
                    );
                }
            }
        } else if self.json_error.is_some() {
                status_left = status_left.child(
                    div()
                        .text_color(rgb(0xfca5a5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("1 error"),
                );
        } else if mode == ScriptMode::Json {
            status_left = status_left.child(
                div()
                    .text_color(rgb(0x4ade80))
                    .child("Valid JSON"),
            );
        }

        let editor_font_size = settings.clamped_font_size();
        let tab_spaces = format!(
            "{}: {}",
            if settings.hard_tabs { "Tabs" } else { "Spaces" },
            settings.effective_tab_size("typescript")
        );
        let status_bar = div()
            .id("tul-studio-script-editor-statusbar")
            .flex_none()
            .px(px(10.0))
            .py(px(3.0))
            .bg(theme.bg_panel)
            .border_t_1()
            .border_color(theme.border)
            .text_size(px(10.5))
            .text_color(theme.text_secondary)
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .child(status_left)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.0))
                    .child(format!(
                        "Ln {}, Col {}",
                        cursor_pos.line + 1,
                        cursor_pos.character + 1
                    ))
                    .child(tab_spaces)
                    .child(if self.soft_wrap {
                        "Wrap: On"
                    } else {
                        "Wrap: Off"
                    }),
            );

        let root = if mode == ScriptMode::TypeScript {
            root.child(
                div()
                    .flex_1()
                    .min_h_0()
                    .size_full()
                    .child(
                        Editor::new(&self.ts_editor_state)
                            .h_full()
                            .bordered(false)
                            .text_size(px(editor_font_size)),
                    ),
            )
        } else {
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
                    .child(
                        Editor::new(&self.editor_state)
                            .h_full()
                            .bordered(false)
                            .text_size(px(editor_font_size)),
                    ),
            )
        };

        root.child(status_bar)
    }
}

impl Drop for ScriptEditorPanel {
    fn drop(&mut self) {
        self.lsp_manager.did_close(&self.ts_doc_path);
    }
}
