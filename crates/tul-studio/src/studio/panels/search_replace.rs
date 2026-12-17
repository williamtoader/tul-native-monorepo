use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::Sizable as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    div, px, rgba, AppContext as _, ClipboardItem, Context, Entity, FontWeight,
    InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, Window,
};
use tul_gpui::ComponentContext;
use tul_ui::ContextMenuItem;

use crate::studio::panels::{empty_state, panel_toolbar};
use crate::studio::search::{
    apply_workspace_replace, preview_workspace_replace, FileReplacePreview, ReplaceOptions,
};
use crate::studio::state::StudioState;

pub struct SearchReplacePanel {
    ctx: ComponentContext,
    studio: Entity<StudioState>,
    find_input: Entity<InputState>,
    replace_input: Entity<InputState>,
    dir_input: Entity<InputState>,
    case_sensitive: bool,
    whole_word: bool,
    previews: Vec<FileReplacePreview>,
    truncated: bool,
    searching: bool,
    status_msg: Option<String>,
    epoch: Arc<AtomicU64>,
    temp_diff_files: Vec<PathBuf>,
    excluded_folders: std::collections::HashSet<String>,
    last_search_folder_seq: u64,
}

fn write_temp_diff_file(rel_name: &str, diff_txt: &str) -> Option<PathBuf> {
    let dir = std::env::temp_dir().join("tul-studio-diff");
    std::fs::create_dir_all(&dir).ok()?;
    let safe = rel_name.replace(['/', '\\', ':'], "_");
    let path = dir.join(format!("replace-{safe}.diff"));
    std::fs::write(&path, diff_txt).ok()?;
    Some(path)
}

impl Drop for SearchReplacePanel {
    fn drop(&mut self) {
        for p in self.temp_diff_files.drain(..) {
            let _ = std::fs::remove_file(p);
        }
    }
}

impl SearchReplacePanel {
    pub fn new(
        ctx: ComponentContext,
        studio: Entity<StudioState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let find_input = cx.new(|cx| InputState::new(window, cx).placeholder("Find in files…"));
        let replace_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Replace with…"));
        let dir_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Folder filter (e.g. crates/)"));

        for input in [&find_input, &replace_input, &dir_input] {
            cx.subscribe_in(input, window, |this: &mut Self, _, ev: &InputEvent, _, cx| {
                if matches!(ev, InputEvent::Change | InputEvent::PressEnter { .. }) {
                    this.schedule_preview(cx);
                }
            })
            .detach();
        }

        Self {
            ctx,
            studio,
            find_input,
            replace_input,
            dir_input,
            case_sensitive: false,
            whole_word: false,
            previews: Vec::new(),
            truncated: false,
            searching: false,
            status_msg: None,
            epoch: Arc::new(AtomicU64::new(0)),
            temp_diff_files: Vec::new(),
            excluded_folders: std::collections::HashSet::new(),
            last_search_folder_seq: 0,
        }
    }

    fn open_search_context_menu(
        &mut self,
        pos: gpui_kit::Point<gpui_kit::Pixels>,
        abs_path: PathBuf,
        rel_path: String,
        diff_txt: String,
        first_line0: Option<u32>,
        matched_line: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let panel_entity = cx.entity().clone();
        let st = self.studio.clone();
        let folder_rel = std::path::Path::new(&rel_path)
            .parent()
            .and_then(|p| p.to_str())
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        let mut items = Vec::new();
        {
            let st_o = st.clone();
            let abs_o = abs_path.clone();
            items.push(
                ContextMenuItem::action("sr-ctx-open", "Open File", move |_, cx| {
                    st_o.update(cx, |s, cx| {
                        s.open_file_in_workspace(abs_o.clone(), first_line0.map(|l| (l, 0)), cx);
                    });
                })
                .with_icon(IconName::File),
            );
        }
        {
            let pe = panel_entity.clone();
            let rel_d = rel_path.clone();
            let diff_d = diff_txt;
            items.push(ContextMenuItem::action(
                "sr-ctx-diff",
                "Open Diff Preview",
                move |_, cx| {
                    let rel_c = rel_d.clone();
                    let diff_c = diff_d.clone();
                    pe.update(cx, |_, cx| {
                        cx.spawn(async move |weak, cx| {
                            let written = cx
                                .background_executor()
                                .spawn(async move { write_temp_diff_file(&rel_c, &diff_c) })
                                .await;
                            if let Some(p) = written {
                                let _ = weak.update(cx, |this, cx| {
                                    this.temp_diff_files.push(p.clone());
                                    this.studio.update(cx, |s, cx| {
                                        s.open_file_in_workspace(p, None, cx);
                                    });
                                });
                            }
                        })
                        .detach();
                    });
                },
            ));
        }
        {
            let pe = panel_entity.clone();
            let abs_r = abs_path.clone();
            items.push(ContextMenuItem::action(
                "sr-ctx-replace",
                "Replace in This File",
                move |_, cx| {
                    pe.update(cx, |this, cx| this.apply_replace(vec![abs_r.clone()], cx));
                },
            ));
        }
        items.push(ContextMenuItem::Separator);
        {
            let p_str = abs_path.to_string_lossy().into_owned();
            items.push(
                ContextMenuItem::action("sr-ctx-copy-path", "Copy Path", move |_, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(p_str.clone()));
                })
                .with_icon(IconName::Copy),
            );
        }
        if let Some(line_txt) = matched_line {
            items.push(ContextMenuItem::action(
                "sr-ctx-copy-line",
                "Copy Matched Line",
                move |_, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(line_txt.clone()));
                },
            ));
        }
        if let Some(folder) = folder_rel {
            let pe = panel_entity;
            items.push(ContextMenuItem::Separator);
            items.push(ContextMenuItem::action(
                "sr-ctx-exclude",
                format!("Exclude `{folder}`"),
                move |_, cx| {
                    pe.update(cx, |this, cx| {
                        this.excluded_folders.insert(folder.clone());
                        cx.notify();
                    });
                },
            ));
        }

        st.update(cx, |s, cx| s.open_context_menu(pos, items, cx));
    }

    fn current_options(&self, cx: &Context<Self>) -> (String, String, ReplaceOptions) {
        let query = self.find_input.read(cx).value().to_string();
        let replacement = self.replace_input.read(cx).value().to_string();
        let dir_raw = self.dir_input.read(cx).value().trim().to_string();
        let opts = ReplaceOptions {
            case_sensitive: self.case_sensitive,
            whole_word: self.whole_word,
            dir_filter: (!dir_raw.is_empty()).then_some(dir_raw),
        };
        (query, replacement, opts)
    }

    fn schedule_preview(&mut self, cx: &mut Context<Self>) {
        let my_epoch = self.epoch.fetch_add(1, Ordering::AcqRel) + 1;
        let (query, replacement, opts) = self.current_options(cx);
        if query.trim().is_empty() {
            self.previews.clear();
            self.truncated = false;
            self.searching = false;
            self.status_msg = None;
            cx.notify();
            return;
        }
        self.searching = true;
        self.status_msg = None;
        cx.notify();

        let snap = self.studio.read(cx).search_index.snapshot();
        let epoch_ref = self.epoch.clone();
        cx.spawn(async move |weak, cx| {
            let (previews, truncated) = cx
                .background_executor()
                .spawn(async move {
                    preview_workspace_replace(&snap, &query, &replacement, &opts, 80, &epoch_ref, my_epoch)
                })
                .await;
            let _ = weak.update(cx, |this, cx| {
                if this.epoch.load(Ordering::Acquire) == my_epoch {
                    this.previews = previews;
                    this.truncated = truncated;
                    this.searching = false;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn apply_replace(&mut self, files: Vec<PathBuf>, cx: &mut Context<Self>) {
        let (query, replacement, opts) = self.current_options(cx);
        if query.trim().is_empty() || files.is_empty() {
            return;
        }
        let search_index = self.studio.read(cx).search_index.clone();
        cx.spawn(async move |weak, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let out = apply_workspace_replace(&files, &query, &replacement, &opts);
                    for p in &files {
                        search_index.reindex_file(p);
                    }
                    out
                })
                .await;
            let _ = weak.update(cx, |this, cx| {
                match res {
                    Ok((f_cnt, r_cnt)) => {
                        this.status_msg = Some(format!(
                            "Replaced {r_cnt} occurrence(s) across {f_cnt} file(s)"
                        ));
                    }
                    Err(e) => {
                        this.status_msg = Some(format!("Replace failed: {e}"));
                    }
                }
                this.schedule_preview(cx);
            });
        })
        .detach();
    }
}

impl Render for SearchReplacePanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.ctx.theme(cx);
        let (folder_seq, folder_filter) = {
            let s = self.studio.read(cx);
            (s.search_folder_seq, s.search_folder_filter.clone())
        };
        if folder_seq != self.last_search_folder_seq {
            self.last_search_folder_seq = folder_seq;
            if let Some(folder) = folder_filter {
                self.excluded_folders.clear();
                self.dir_input.update(cx, |inp, cx| {
                    inp.set_value(folder, window, cx);
                });
                self.schedule_preview(cx);
            }
        }
        let visible_previews: Vec<&FileReplacePreview> = self
            .previews
            .iter()
            .filter(|p| {
                !self
                    .excluded_folders
                    .iter()
                    .any(|ex| p.relative.starts_with(ex))
            })
            .collect();
        let total_matches: usize = visible_previews.iter().map(|p| p.match_count).sum();
        let file_count = visible_previews.len();
        let all_files: Vec<PathBuf> = visible_previews.iter().map(|p| p.abs_path.clone()).collect();

        let summary = if self.searching {
            "Searching…".to_string()
        } else if let Some(ref msg) = self.status_msg {
            msg.clone()
        } else if file_count == 0 {
            "Enter a query to preview workspace replacements".to_string()
        } else if self.truncated {
            format!("{total_matches}+ matches in {file_count}+ files")
        } else {
            format!("{total_matches} matches in {file_count} file(s)")
        };

        let mut list = div()
            .id("search-replace-results-scroll")
            .flex_1()
            .w_full()
            .min_h_0()
            .overflow_y_scroll()
            .overflow_x_hidden()
            .p(px(8.0))
            .flex()
            .flex_col()
            .gap(px(8.0));

        if visible_previews.is_empty() && !self.searching {
            list = list.child(empty_state(
                IconName::Search,
                "Search & Replace",
                "Enter a pattern to search across workspace files.",
                None,
                &theme,
            ));
        }

        for (f_idx, item) in visible_previews.into_iter().enumerate() {
            let abs = item.abs_path.clone();
            let abs_diff = item.abs_path.clone();
            let abs_ctx = item.abs_path.clone();
            let first_line0 = item
                .preview_lines
                .first()
                .map(|(ln, _, _)| ln.saturating_sub(1));
            let diff_txt = item.unified_diff.clone();
            let diff_txt_ctx = item.unified_diff.clone();
            let rel_name = item.relative.clone();
            let rel_name_ctx = item.relative.clone();
            let mut card = div()
                .flex_none()
                .w_full()
                .rounded(px(6.0))
                .bg(theme.bg_panel)
                .border_1()
                .border_color(theme.border)
                .p(px(6.0))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                        this.open_search_context_menu(
                            ev.position,
                            abs_ctx.clone(),
                            rel_name_ctx.clone(),
                            diff_txt_ctx.clone(),
                            first_line0,
                            None,
                            cx,
                        );
                        cx.stop_propagation();
                    }),
                )
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(4.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(11.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text_primary)
                                .truncate()
                                .child(format!("{} ({})", item.relative, item.match_count)),
                        )
                        .child(
                            div()
                                .flex_none()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(4.0))
                                .child(
                                    Button::new(SharedString::from(format!("sr-diff-{f_idx}")))
                                        .ghost()
                                        .xsmall()
                                        .label("Diff")
                                        .tooltip(format!("Preview replacement diff for {}", item.relative))
                                        .on_click(cx.listener(move |_, _, _, cx| {
                                            let rel_c = rel_name.clone();
                                            let diff_c = diff_txt.clone();
                                            cx.spawn(async move |weak, cx| {
                                                let written = cx
                                                    .background_executor()
                                                    .spawn(async move {
                                                        write_temp_diff_file(&rel_c, &diff_c)
                                                    })
                                                    .await;
                                                if let Some(p) = written {
                                                    let _ = weak.update(cx, |this, cx| {
                                                        this.temp_diff_files.push(p.clone());
                                                        this.studio.update(cx, |s, cx| {
                                                            s.open_file_in_workspace(p, None, cx);
                                                        });
                                                    });
                                                }
                                            })
                                            .detach();
                                        })),
                                )
                                .child(
                                    Button::new(SharedString::from(format!("sr-rep-{f_idx}")))
                                        .outline()
                                        .xsmall()
                                        .label("Replace")
                                        .tooltip(format!("Replace matches in {} on disk", item.relative))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.apply_replace(vec![abs.clone()], cx);
                                        })),
                                ),
                        ),
                );

            for (l_idx, (ln, before, after)) in item.preview_lines.iter().take(6).enumerate() {
                let p_open = abs_diff.clone();
                let p_btn = abs_diff.clone();
                let p_ctx = abs_diff.clone();
                let rel_line_ctx = item.relative.clone();
                let diff_line_ctx = item.unified_diff.clone();
                let matched_line_txt = before.clone();
                let ln0 = ln.saturating_sub(1);
                card = card.child(
                    div()
                        .id(SharedString::from(format!("sr-line-{f_idx}-{l_idx}")))
                        .w_full()
                        .px(px(4.0))
                        .py(px(2.0))
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                this.open_search_context_menu(
                                    ev.position,
                                    p_ctx.clone(),
                                    rel_line_ctx.clone(),
                                    diff_line_ctx.clone(),
                                    Some(ln0),
                                    Some(matched_line_txt.clone()),
                                    cx,
                                );
                                cx.stop_propagation();
                            }),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.studio.update(cx, |s, cx| {
                                s.open_file_in_workspace(p_open.clone(), Some((ln0, 0)), cx);
                            });
                        }))
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(6.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(1.0))
                                .font_family(theme.mono_font_family.clone())
                                .text_size(px(10.5))
                                .child(
                                    div()
                                        .bg(rgba(0xef44441a))
                                        .text_color(theme.danger)
                                        .truncate()
                                        .child(format!("{ln}: - {before}")),
                                )
                                .child(
                                    div()
                                        .bg(rgba(0x22c55e1a))
                                        .text_color(theme.success)
                                        .truncate()
                                        .child(format!("{ln}: + {after}")),
                                ),
                        )
                        .child(
                            div().flex_none().child(
                                Button::new(SharedString::from(format!(
                                    "sr-goto-{f_idx}-{l_idx}"
                                )))
                                .ghost()
                                .xsmall()
                                .min_w(px(22.0))
                                .label("Go to →")
                                .tooltip(format!("Go to {}:{}", item.relative, ln))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.studio.update(cx, |s, cx| {
                                        s.open_file_in_workspace(
                                            p_btn.clone(),
                                            Some((ln0, 0)),
                                            cx,
                                        );
                                    });
                                })),
                            ),
                        ),
                );
            }
            list = list.child(card);
        }

        div()
            .flex_1()
            .size_full()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .flex()
            .flex_col()
            .bg(theme.bg_base)
            .child(
                panel_toolbar(&theme)
                    .child(
                        div()
                            .text_size(px(11.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text_primary)
                            .child("Search & Replace"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(4.0))
                            .child(
                                Button::new("sr-case-btn")
                                    .xsmall()
                                    .when(self.case_sensitive, |b| b.primary())
                                    .when(!self.case_sensitive, |b| b.ghost())
                                    .label("Aa")
                                    .tooltip("Match Case")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.case_sensitive = !this.case_sensitive;
                                        this.schedule_preview(cx);
                                    })),
                            )
                            .child(
                                Button::new("sr-word-btn")
                                    .xsmall()
                                    .when(self.whole_word, |b| b.primary())
                                    .when(!self.whole_word, |b| b.ghost())
                                    .label("W")
                                    .tooltip("Whole Word")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.whole_word = !this.whole_word;
                                        this.schedule_preview(cx);
                                    })),
                            )
                            .child(
                                Button::new("sr-replace-all-btn")
                                    .primary()
                                    .xsmall()
                                    .label("Replace All")
                                    .tooltip("Replace all matching occurrences across listed workspace files")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.apply_replace(all_files.clone(), cx);
                                    })),
                            ),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .p(px(8.0))
                    .border_b_1()
                    .border_color(theme.border)
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(Input::new(&self.find_input).xsmall())
                    .child(Input::new(&self.replace_input).xsmall())
                    .child(Input::new(&self.dir_input).xsmall())
                    .child(
                        div()
                            .text_size(px(10.5))
                            .text_color(theme.text_secondary)
                            .child(summary),
                    ),
            )
            .child(list)
    }
}
