use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum DiffLineKind {
    Context,
    Added,
    Removed,
    Hunk,
    Header,
}

pub(super) fn analyze_diff_lines(content: &str) -> (Vec<DiffLineKind>, Vec<u32>, usize, usize) {
    let mut kinds = Vec::new();
    let mut hunks = Vec::new();
    let mut added = 0usize;
    let mut removed = 0usize;
    for (idx, line) in content.lines().enumerate() {
        let line1 = (idx + 1) as u32;
        let kind = if line.starts_with("@@ ") {
            hunks.push(line1);
            DiffLineKind::Hunk
        } else if line.starts_with("diff --git")
            || line.starts_with("index ")
            || line.starts_with("--- ")
            || line.starts_with("+++ ")
        {
            DiffLineKind::Header
        } else if line.starts_with('+') {
            added += 1;
            DiffLineKind::Added
        } else if line.starts_with('-') {
            removed += 1;
            DiffLineKind::Removed
        } else {
            DiffLineKind::Context
        };
        kinds.push(kind);
    }
    (kinds, hunks, added, removed)
}

pub(super) type DiffHighlightRuns = Vec<(std::ops::Range<usize>, gpui_kit::HighlightStyle)>;

fn highlight_side_lines(
    total_rows: usize,
    items: &[(usize, &str, &str)],
    hl_theme: &gpui_kit::component::highlighter::HighlightTheme,
) -> Vec<DiffHighlightRuns> {
    let mut out = vec![Vec::new(); total_rows];
    let mut by_lang: std::collections::HashMap<&str, Vec<(usize, &str)>> =
        std::collections::HashMap::new();
    for &(row_idx, lang, text) in items {
        if lang.is_empty() || matches!(lang, "text" | "diff" | "plain") {
            continue;
        }
        by_lang.entry(lang).or_default().push((row_idx, text));
    }
    for (lang, lines) in by_lang {
        let mut buf = String::new();
        let mut spans = Vec::with_capacity(lines.len());
        for (row_idx, text) in lines {
            let start = buf.len();
            buf.push_str(text);
            let end = buf.len();
            buf.push('\n');
            spans.push((row_idx, start, end));
        }
        let mut hl = gpui_kit::component::highlighter::SyntaxHighlighter::new(lang);
        let rope = gpui_kit::component::Rope::from(buf.as_str());
        hl.update(None, &rope, Some(std::time::Duration::from_millis(250)));
        for (row_idx, start, end) in spans {
            if start >= end {
                continue;
            }
            let raw = hl.styles(&(start..end), hl_theme);
            let shifted: DiffHighlightRuns = raw
                .into_iter()
                .filter_map(|(r, style)| {
                    let s = r.start.saturating_sub(start);
                    let e = r.end.saturating_sub(start).min(end - start);
                    (s < e).then_some((s..e, style))
                })
                .collect();
            out[row_idx] = shifted;
        }
    }
    out
}

pub(super) fn compute_diff_syntax_highlights(
    pd: &crate::studio::diff_engine::ParsedUnifiedDiff,
    hl_theme: &gpui_kit::component::highlighter::HighlightTheme,
    max_rows: usize,
) -> (
    Vec<DiffHighlightRuns>,
    Vec<(DiffHighlightRuns, DiffHighlightRuns)>,
) {
    use crate::studio::diff_engine::DiffRowKind;
    let lang_for = |fp: Option<&str>| -> &'static str {
        fp.map(|p| crate::studio::lsp::language_for_path(std::path::Path::new(p)))
            .unwrap_or("text")
    };

    let u_len = pd.unified.len().min(max_rows);
    let mut u_old_items = Vec::new();
    let mut u_new_items = Vec::new();
    for (idx, row) in pd.unified.iter().take(u_len).enumerate() {
        if row.is_hunk_header {
            continue;
        }
        let lang = lang_for(row.file_path.as_deref());
        if row.kind == DiffRowKind::Removed {
            u_old_items.push((idx, lang, row.text.as_str()));
        } else {
            u_new_items.push((idx, lang, row.text.as_str()));
        }
    }
    let mut unified = highlight_side_lines(u_len, &u_new_items, hl_theme);
    let u_old = highlight_side_lines(u_len, &u_old_items, hl_theme);
    for (idx, runs) in u_old.into_iter().enumerate() {
        if !runs.is_empty() {
            unified[idx] = runs;
        }
    }

    let s_len = pd.split.len().min(max_rows);
    let mut s_left_items = Vec::new();
    let mut s_right_items = Vec::new();
    for (idx, row) in pd.split.iter().take(s_len).enumerate() {
        if row.is_hunk_header {
            continue;
        }
        let lang = lang_for(row.file_path.as_deref());
        if row.left_kind.is_some() {
            s_left_items.push((idx, lang, row.left_text.as_str()));
        }
        if row.right_kind.is_some() {
            s_right_items.push((idx, lang, row.right_text.as_str()));
        }
    }
    let split_left = highlight_side_lines(s_len, &s_left_items, hl_theme);
    let split_right = highlight_side_lines(s_len, &s_right_items, hl_theme);
    let split = split_left.into_iter().zip(split_right).collect();

    (unified, split)
}

#[derive(Clone, Debug)]
pub(super) struct DiffHoverPopover {
    anchor: gpui_kit::Point<gpui_kit::Pixels>,
    symbol: String,
    hover_text: Option<String>,
    diagnostic: Option<(lsp_types::DiagnosticSeverity, String)>,
    fallback_summary: Option<String>,
}

pub(super) fn measure_mono_char_width(window: &Window, family: &SharedString, font_size: f32) -> f32 {
    let font_id = window.text_system().resolve_font(&gpui_kit::Font {
        family: family.clone(),
        ..Default::default()
    });
    window
        .text_system()
        .advance(font_id, px(font_size), 'm')
        .map(|s| f32::from(s.width))
        .unwrap_or(font_size * 0.6)
        .max(4.0)
}

pub(super) fn format_hover_markdown(hover: &lsp_types::Hover) -> Option<String> {
    let raw = match &hover.contents {
        lsp_types::HoverContents::Scalar(ms) => match ms {
            lsp_types::MarkedString::String(s) => s.clone(),
            lsp_types::MarkedString::LanguageString(ls) => ls.value.clone(),
        },
        lsp_types::HoverContents::Array(items) => items
            .iter()
            .map(|ms| match ms {
                lsp_types::MarkedString::String(s) => s.as_str(),
                lsp_types::MarkedString::LanguageString(ls) => ls.value.as_str(),
            })
            .collect::<Vec<_>>()
            .join("\n"),
        lsp_types::HoverContents::Markup(mc) => mc.value.clone(),
    };
    let lines: Vec<&str> = raw
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty() && !l.starts_with("```"))
        .take(8)
        .collect();
    if lines.is_empty() {
        return None;
    }
    let joined = lines.join("\n");
    if joined.len() > 600 {
        Some(format!("{}…", &joined[..599]))
    } else {
        Some(joined)
    }
}

impl FileEditorPanel {
    pub(super) fn diff_visual_row_for_index(
        &self,
        pd: &crate::studio::diff_engine::ParsedUnifiedDiff,
        raw_idx: usize,
    ) -> usize {
        if self.diff_split_mode {
            let mut vis = 1usize; // Original / Modified header row
            for (idx, row) in pd.split.iter().take(raw_idx).enumerate() {
                if let Some(reg_id) = row.unchanged_region
                    && !self.diff_expanded_unchanged.contains(&reg_id)
                {
                    if pd
                        .unchanged_regions
                        .get(reg_id)
                        .is_some_and(|r| idx == r.split_range.start)
                    {
                        vis += 1;
                    }
                    continue;
                }
                vis += 1;
            }
            vis
        } else {
            let mut vis = 0usize;
            for (idx, row) in pd.unified.iter().take(raw_idx).enumerate() {
                if let Some(reg_id) = row.unchanged_region
                    && !self.diff_expanded_unchanged.contains(&reg_id)
                {
                    if pd
                        .unchanged_regions
                        .get(reg_id)
                        .is_some_and(|r| idx == r.unified_range.start)
                    {
                        vis += 1;
                    }
                    continue;
                }
                vis += 1;
            }
            vis
        }
    }

    pub(super) fn toggle_diff_blame(&mut self, cx: &mut Context<Self>) {
        self.diff_blame_enabled = !self.diff_blame_enabled;
        if !self.diff_blame_enabled || self.diff_blame_loaded || self.diff_blame_loading {
            cx.notify();
            return;
        }
        let Some(target) = self.diff_target_path.clone() else {
            cx.notify();
            return;
        };
        let project_root = self.studio.read(cx).project_root.clone();
        let rel = target
            .strip_prefix(&project_root)
            .unwrap_or(&target)
            .to_path_buf();
        self.diff_blame_loading = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (old_map, new_map) = cx
                .background_executor()
                .spawn(async move {
                    let run_blame = |rev: Option<&str>| {
                        let mut cmd = std::process::Command::new("git");
                        cmd.current_dir(&project_root)
                            .args(["--no-optional-locks", "blame", "--porcelain"]);
                        if let Some(r) = rev {
                            cmd.arg(r);
                        }
                        cmd.arg("--").arg(&rel);
                        match cmd.output() {
                            Ok(out) if out.status.success() => {
                                crate::studio::diff_engine::parse_git_blame_porcelain(
                                    &String::from_utf8_lossy(&out.stdout),
                                )
                            }
                            _ => std::collections::HashMap::new(),
                        }
                    };
                    let new_map = run_blame(None);
                    let old_map = run_blame(Some("HEAD"));
                    (old_map, new_map)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.diff_blame_old = old_map;
                this.diff_blame_new = new_map;
                this.diff_blame_loaded = true;
                this.diff_blame_loading = false;
                cx.notify();
            });
        })
        .detach();
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn schedule_diff_hover(
        &mut self,
        row_key: String,
        rel_path: Option<String>,
        line: Option<u32>,
        is_new_side: bool,
        text: &str,
        mouse_pos: gpui_kit::Point<gpui_kit::Pixels>,
        code_origin_x: f32,
        char_w: f32,
        cmd_held: bool,
        diag: Option<(lsp_types::DiagnosticSeverity, String)>,
        cx: &mut Context<Self>,
    ) {
        let char_col = ((f32::from(mouse_pos.x) - code_origin_x) / char_w)
            .floor()
            .max(0.0) as usize;
        let ident = crate::studio::diff_engine::ident_at_col(text, char_col);
        let new_cmd_row = if cmd_held && ident.is_some() {
            Some(row_key.clone())
        } else {
            None
        };
        if new_cmd_row != self.diff_cmd_hovered_row {
            self.diff_cmd_hovered_row = new_cmd_row;
            cx.notify();
        }
        let Some((sym, col)) = ident else {
            if self.diff_hover_key.is_some() || self.diff_hover_popover.is_some() {
                self.diff_hover_key = None;
                self.diff_hover_popover = None;
                self.diff_hover_epoch += 1;
                cx.notify();
            }
            return;
        };
        let key = (row_key, sym.clone(), col);
        if self.diff_hover_key.as_ref() == Some(&key) {
            return;
        }
        self.diff_hover_key = Some(key);
        self.diff_hover_epoch += 1;
        let epoch = self.diff_hover_epoch;

        let (project_root, search_index) = {
            let s = self.studio.read(cx);
            (s.project_root.clone(), s.search_index.clone())
        };
        let abs_path = rel_path
            .as_deref()
            .map(|r| {
                let p = project_root.join(r);
                std::fs::canonicalize(&p).unwrap_or(p)
            })
            .filter(|p| p.is_file());
        if let Some(ref abs) = abs_path
            && !self.diff_lsp_opened_paths.contains(abs)
            && self.lsp_manager.resolve_language_for_path(abs).is_some()
            && let Ok(src) = std::fs::read_to_string(abs)
        {
            self.lsp_manager.did_open(abs, src);
            self.diff_lsp_opened_paths.push(abs.clone());
        }

        let lsp = self.lsp_manager.clone();
        cx.spawn(async move |weak, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(220))
                .await;
            let still_current = weak
                .read_with(cx, |this, _| this.diff_hover_epoch == epoch)
                .unwrap_or(false);
            if !still_current {
                return;
            }
            let sym_bg = sym.clone();
            let (hover_text, fallback_summary) = cx
                .background_executor()
                .spawn(async move {
                    let hover_text = if is_new_side
                        && let (Some(abs), Some(ln)) = (abs_path.as_ref(), line)
                    {
                        let pos = lsp_types::Position {
                            line: ln.saturating_sub(1),
                            character: col,
                        };
                        lsp.hover(abs, pos, &sym_bg)
                            .ok()
                            .flatten()
                            .and_then(|h| format_hover_markdown(&h))
                    } else {
                        None
                    };
                    let fallback_summary = if hover_text.is_none() {
                        let snap = search_index.snapshot();
                        crate::studio::search::search_symbols(&snap, &sym_bg, 2)
                            .into_iter()
                            .next()
                            .map(|(s, f)| {
                                format!("[{}] {} · {}:{}", s.kind.badge(), s.name, f.relative, s.line)
                            })
                    } else {
                        None
                    };
                    (hover_text, fallback_summary)
                })
                .await;

            if hover_text.is_none() && fallback_summary.is_none() && diag.is_none() {
                return;
            }
            let _ = weak.update(cx, |this, cx| {
                if this.diff_hover_epoch == epoch {
                    this.diff_hover_popover = Some(DiffHoverPopover {
                        anchor: mouse_pos,
                        symbol: sym,
                        hover_text,
                        diagnostic: diag,
                        fallback_summary,
                    });
                    cx.notify();
                }
            });
        })
        .detach();
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn open_diff_context_menu(
        &mut self,
        file_rel: Option<String>,
        line1: Option<u32>,
        is_new_side: bool,
        row_text: String,
        pos: gpui_kit::Point<gpui_kit::Pixels>,
        origin_x: f32,
        char_w: f32,
        cx: &mut Context<Self>,
    ) {
        use tul_ui::ContextMenuItem;
        let project_root = self.studio.read(cx).project_root.clone();
        let target_file = if let Some(ref rel) = file_rel
            && !rel.is_empty()
        {
            let p = project_root.join(rel);
            std::fs::canonicalize(&p).unwrap_or(p)
        } else if let Some(ref p) = self.diff_target_path {
            p.clone()
        } else {
            self.path.clone()
        };
        let panel_entity = cx.entity().clone();
        let st = self.studio.clone();
        let has_lsp = self.lsp_kind.is_some();

        let mut items = Vec::new();
        {
            let pe = panel_entity.clone();
            let fr = file_rel;
            let rt = row_text.clone();
            items.push(
                ContextMenuItem::action("diff-goto-def", "Go to Definition", move |_, cx| {
                    let fr_c = fr.clone();
                    let rt_c = rt.clone();
                    pe.update(cx, |this, cx| {
                        this.goto_diff_definition(
                            fr_c,
                            line1,
                            is_new_side,
                            &rt_c,
                            pos,
                            origin_x,
                            char_w,
                            cx,
                        );
                    });
                })
                .with_icon(IconName::ArrowRight)
                .with_disabled(!has_lsp || line1.is_none()),
            );
        }
        {
            let st_open = st.clone();
            let tf = target_file;
            let ln0 = line1.map(|l| l.saturating_sub(1)).unwrap_or(0);
            items.push(
                ContextMenuItem::action("diff-open-line", "Open File at Line", move |_, cx| {
                    st_open.update(cx, |s, cx| {
                        s.open_file_in_workspace(tf.clone(), Some((ln0, 0)), cx);
                    });
                })
                .with_icon(IconName::File),
            );
        }
        {
            let line_copy = row_text;
            items.push(
                ContextMenuItem::action("diff-copy-line", "Copy Line", move |_, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(line_copy.clone()));
                })
                .with_icon(IconName::Copy),
            );
        }
        items.push(ContextMenuItem::Separator);
        {
            let pe = panel_entity.clone();
            let label = if self.diff_split_mode {
                "Switch to Unified Diff"
            } else {
                "Switch to Split Diff"
            };
            items.push(ContextMenuItem::action("diff-toggle-split", label, move |_, cx| {
                pe.update(cx, |this, cx| {
                    this.diff_split_mode = !this.diff_split_mode;
                    cx.notify();
                });
            }));
        }
        {
            let pe = panel_entity.clone();
            let label = if self.diff_blame_enabled {
                "Hide Git Blame"
            } else {
                "Show Git Blame"
            };
            items.push(ContextMenuItem::action("diff-toggle-blame", label, move |_, cx| {
                pe.update(cx, |this, cx| {
                    this.diff_blame_enabled = !this.diff_blame_enabled;
                    cx.notify();
                });
            }));
        }
        {
            let pe = panel_entity;
            let label = if self.diff_wrap {
                "Disable Line Wrap"
            } else {
                "Enable Line Wrap"
            };
            items.push(ContextMenuItem::action("diff-toggle-wrap", label, move |_, cx| {
                pe.update(cx, |this, cx| {
                    this.diff_wrap = !this.diff_wrap;
                    cx.notify();
                });
            }));
        }

        st.update(cx, |s, cx| s.open_context_menu(pos, items, cx));
    }

    pub(super) fn goto_diff_definition(
        &mut self,
        rel_path: Option<String>,
        line: Option<u32>,
        is_new_side: bool,
        text: &str,
        mouse_pos: gpui_kit::Point<gpui_kit::Pixels>,
        code_origin_x: f32,
        char_w: f32,
        cx: &mut Context<Self>,
    ) {
        let char_col = ((f32::from(mouse_pos.x) - code_origin_x) / char_w)
            .floor()
            .max(0.0) as usize;
        let ident = crate::studio::diff_engine::ident_at_col(text, char_col);
        let (project_root, search_index) = {
            let s = self.studio.read(cx);
            (s.project_root.clone(), s.search_index.clone())
        };
        let abs_path = rel_path
            .as_deref()
            .map(|r| {
                let p = project_root.join(r);
                std::fs::canonicalize(&p).unwrap_or(p)
            })
            .filter(|p| p.is_file());

        let Some((sym, col)) = ident else {
            if let (Some(abs), Some(ln)) = (abs_path, line) {
                self.studio.update(cx, |s, cx| {
                    s.open_file_in_workspace(abs, Some((ln.saturating_sub(1), 0)), cx);
                });
            }
            return;
        };

        if is_new_side
            && let (Some(abs), Some(ln)) = (abs_path.clone(), line)
        {
            if !self.diff_lsp_opened_paths.contains(&abs)
                && self.lsp_manager.resolve_language_for_path(&abs).is_some()
                && let Ok(src) = std::fs::read_to_string(&abs)
            {
                self.lsp_manager.did_open(&abs, src);
                self.diff_lsp_opened_paths.push(abs.clone());
            }
            let lsp = self.lsp_manager.clone();
            let studio = self.studio.clone();
            cx.spawn(async move |_, cx| {
                let target_loc = cx
                    .background_executor()
                    .spawn(async move {
                        let pos = lsp_types::Position {
                            line: ln.saturating_sub(1),
                            character: col,
                        };
                        if let Ok(links) = lsp.definition(&abs, pos)
                            && let Some(link) = links.into_iter().next()
                            && let Some(target) = crate::studio::lsp::uri_to_path(&link.target_uri)
                        {
                            return Some((
                                target,
                                link.target_selection_range.start.line,
                                link.target_selection_range.start.character,
                            ));
                        }
                        let snap = search_index.snapshot();
                        crate::studio::search::search_symbols(&snap, &sym, 1)
                            .into_iter()
                            .next()
                            .map(|(s, f)| (f.abs_path.clone(), s.line.saturating_sub(1), 0))
                    })
                    .await;
                if let Some((target, l, c)) = target_loc {
                    let _ = studio.update(cx, |s, cx| {
                        s.open_file_in_workspace(target, Some((l, c)), cx);
                    });
                }
            })
            .detach();
        } else {
            let snap = search_index.snapshot();
            if let Some((s, f)) = crate::studio::search::search_symbols(&snap, &sym, 1)
                .into_iter()
                .next()
            {
                let target = f.abs_path.clone();
                let l = s.line.saturating_sub(1);
                self.studio.update(cx, |st, cx| {
                    st.open_file_in_workspace(target, Some((l, 0)), cx);
                });
            }
        }
    }

    pub(super) fn render_diff_body(
        &mut self,
        theme: &tul_gpui::Theme,
        editor_font_size: f32,
        diff_char_w: f32,
        diff_bounds_now: gpui_kit::Bounds<gpui_kit::Pixels>,
        diff_bounds_cell: Rc<std::cell::Cell<gpui_kit::Bounds<gpui_kit::Pixels>>>,
        diag_by_line: &std::collections::HashMap<u32, (lsp_types::DiagnosticSeverity, String)>,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
                    let theme_name = cx.theme().theme_name().clone();
                    if theme_name != self.diff_highlight_theme_name
                        && let Some(ref pd) = self.parsed_diff
                    {
                        let (u, s) = compute_diff_syntax_highlights(
                            pd,
                            cx.theme().highlight_theme.as_ref(),
                            5000,
                        );
                        self.diff_unified_highlights = u;
                        self.diff_split_highlights = s;
                        self.diff_highlight_theme_name = theme_name;
                    }
                    if let Some(ref pd) = self.parsed_diff {
                        use crate::studio::diff_engine::DiffRowKind;
                        let diff_wrap = self.diff_wrap;
                        let mut scroll_col = div()
                            .id("file-editor-diff-scroll")
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .h_full()
                            .overflow_y_scroll()
                            .overflow_x_hidden()
                            .track_scroll(&self.diff_scroll_handle)
                            .flex()
                            .flex_col()
                            .font_family(theme.mono_font_family.clone())
                            .text_size(px(editor_font_size));

                        if self.diff_split_mode {
                            scroll_col = scroll_col.child(
                                div()
                                    .flex_none()
                                    .w_full()
                                    .h(px(22.0))
                                    .bg(theme.bg_tab)
                                    .border_b_1()
                                    .border_color(theme.border)
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .text_size(px(11.0))
                                    .text_color(theme.text_secondary)
                                    .child(div().flex_1().px(px(8.0)).child("Original"))
                                    .child(div().w(px(1.0)).h_full().bg(theme.border))
                                    .child(div().flex_1().px(px(8.0)).child("Modified")),
                            );
                            let mut rendered_rows: usize = 0;
                            for (idx, row) in pd.split.iter().enumerate() {
                                if rendered_rows >= 4000 {
                                    scroll_col = scroll_col.child(
                                        div()
                                            .flex_none()
                                            .w_full()
                                            .h(px(22.0))
                                            .px(px(12.0))
                                            .bg(rgba(0x94a3b80d))
                                            .border_t_1()
                                            .border_color(theme.border)
                                            .flex()
                                            .items_center()
                                            .text_size(px(11.0))
                                            .text_color(theme.text_secondary)
                                            .child("… remaining lines truncated (use Open File to view full file)"),
                                    );
                                    break;
                                }
                                if row.is_hunk_header {
                                    rendered_rows += 1;
                                    scroll_col = scroll_col.child(
                                        div()
                                            .flex_none()
                                            .w_full()
                                            .h(px(20.0))
                                            .bg(rgba(0x94a3b80d))
                                            .border_t_1()
                                            .border_color(theme.border)
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .child(div().w(px(41.0)).h_full())
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .whitespace_nowrap()
                                                    .truncate()
                                                    .text_size(px(11.0))
                                                    .text_color(theme.text_secondary)
                                                    .child(row.hunk_label.clone()),
                                            ),
                                    );
                                    continue;
                                }
                                if let Some(reg_id) = row.unchanged_region
                                    && !self.diff_expanded_unchanged.contains(&reg_id)
                                {
                                    if let Some(region) = pd.unchanged_regions.get(reg_id)
                                        && idx == region.split_range.start
                                    {
                                        rendered_rows += 1;
                                        let unit = if region.line_count == 1 { "line" } else { "lines" };
                                        let label = format!(
                                            "{} unchanged {} (lines {}–{})",
                                            region.line_count, unit, region.start_line, region.end_line
                                        );
                                        scroll_col = scroll_col.child(
                                            div()
                                                .id(SharedString::from(format!("diff-split-unchanged-{reg_id}")))
                                                .flex_none()
                                                .w_full()
                                                .h(px(22.0))
                                                .bg(rgba(0x94a3b812))
                                                .hover(|s| s.bg(rgba(0x94a3b824)))
                                                .border_y_1()
                                                .border_color(theme.border)
                                                .cursor_pointer()
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.diff_expanded_unchanged.insert(reg_id);
                                                    cx.notify();
                                                }))
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .child(
                                                    div()
                                                        .flex_none()
                                                        .w(px(41.0))
                                                        .px(px(6.0))
                                                        .text_size(px(11.0))
                                                        .text_color(theme.text_secondary)
                                                        .child("↕"),
                                                )
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .whitespace_nowrap()
                                                        .truncate()
                                                        .text_size(px(11.0))
                                                        .text_color(theme.text_secondary)
                                                        .child(label),
                                                ),
                                        );
                                    }
                                    continue;
                                }
                                rendered_rows += 1;
                                let (l_bg, l_bar, l_fg) = match row.left_kind {
                                    Some(DiffRowKind::Removed) => (
                                        rgba(0xef444422),
                                        rgba(0xf87171ff),
                                        theme.text_primary,
                                    ),
                                    Some(DiffRowKind::Context) => (
                                        rgba(0x00000000),
                                        rgba(0x00000000),
                                        theme.text_primary,
                                    ),
                                    _ => (rgba(0x0f172a44), rgba(0x00000000), theme.text_secondary),
                                };
                                let (r_bg, r_bar, r_fg) = match row.right_kind {
                                    Some(DiffRowKind::Added) => (
                                        rgba(0x22c55e22),
                                        rgba(0x4ade80ff),
                                        theme.text_primary,
                                    ),
                                    Some(DiffRowKind::Context) => (
                                        rgba(0x00000000),
                                        rgba(0x00000000),
                                        theme.text_primary,
                                    ),
                                    _ => (rgba(0x0f172a44), rgba(0x00000000), theme.text_secondary),
                                };
                                let l_num = row
                                    .left_line
                                    .map(|n| format!("{n:>4}"))
                                    .unwrap_or_else(|| "    ".to_string());
                                let r_num = row
                                    .right_line
                                    .map(|n| format!("{n:>4}"))
                                    .unwrap_or_else(|| "    ".to_string());
                                let l_key = format!("split-l-{idx}");
                                let r_key = format!("split-r-{idx}");
                                let l_cmd = self.diff_cmd_hovered_row.as_deref() == Some(l_key.as_str());
                                let r_cmd = self.diff_cmd_hovered_row.as_deref() == Some(r_key.as_str());
                                let r_diag = row.right_line.and_then(|ln| diag_by_line.get(&ln).cloned());
                                let r_diag_color = r_diag.as_ref().map(|(sev, _)| match *sev {
                                    lsp_types::DiagnosticSeverity::ERROR => rgb(0xf87171),
                                    lsp_types::DiagnosticSeverity::WARNING => rgb(0xfbbf24),
                                    _ => rgb(0x60a5fa),
                                });
                                const SPLIT_BLAME_W: f32 = 112.0;
                                let show_blame = self.diff_blame_enabled;
                                let blame_offset = if show_blame { SPLIT_BLAME_W } else { 0.0 };
                                let l_origin_x = f32::from(diff_bounds_now.origin.x) + 41.0 + blame_offset;
                                let r_origin_x = f32::from(diff_bounds_now.origin.x)
                                    + f32::from(diff_bounds_now.size.width) * 0.5
                                    + 41.5
                                    + blame_offset;
                                let l_blame = if show_blame {
                                    row.left_line.and_then(|ln| self.diff_blame_old.get(&ln))
                                } else {
                                    None
                                };
                                let r_blame = if show_blame {
                                    row.right_line.and_then(|ln| self.diff_blame_new.get(&ln))
                                } else {
                                    None
                                };
                                let l_file = row.file_path.clone();
                                let r_file = row.file_path.clone();
                                let l_file_click = row.file_path.clone();
                                let r_file_click = row.file_path.clone();
                                let l_line = row.left_line;
                                let r_line = row.right_line;
                                let l_text = row.left_text.clone();
                                let r_text = row.right_text.clone();
                                let l_text_click = row.left_text.clone();
                                let r_text_click = row.right_text.clone();
                                let l_file_ctx = row.file_path.clone();
                                let r_file_ctx = row.file_path.clone();
                                let l_text_ctx = row.left_text.clone();
                                let r_text_ctx = row.right_text.clone();
                                let l_hl = self.diff_split_highlights.get(idx).map(|(l, _)| l);
                                let r_hl = self.diff_split_highlights.get(idx).map(|(_, r)| r);
                                let l_el: gpui_kit::AnyElement =
                                    if let Some(spans) = l_hl.filter(|s| !s.is_empty())
                                        && !row.left_text.is_empty()
                                    {
                                        gpui_kit::StyledText::new(row.left_text.clone())
                                            .with_highlights(spans.clone())
                                            .into_any_element()
                                    } else {
                                        row.left_text.clone().into_any_element()
                                    };
                                let r_el: gpui_kit::AnyElement =
                                    if let Some(spans) = r_hl.filter(|s| !s.is_empty())
                                        && !row.right_text.is_empty()
                                    {
                                        gpui_kit::StyledText::new(row.right_text.clone())
                                            .with_highlights(spans.clone())
                                            .into_any_element()
                                    } else {
                                        row.right_text.clone().into_any_element()
                                    };
                                scroll_col = scroll_col.child(
                                    div()
                                        .flex_none()
                                        .w_full()
                                        .when(diff_wrap, |d| d.min_h(px(20.0)).items_stretch())
                                        .when(!diff_wrap, |d| d.h(px(20.0)).items_center())
                                        .flex()
                                        .flex_row()
                                        .child(
                                            div()
                                                .id(SharedString::from(l_key.clone()))
                                                .flex_1()
                                                .min_w_0()
                                                .when(diff_wrap, |d| d.min_h_full().items_start().py(px(1.5)))
                                                .when(!diff_wrap, |d| d.h_full().items_center())
                                                .bg(l_bg)
                                                .when(l_cmd, |d| d.cursor_pointer())
                                                .when(!l_cmd, |d| d.cursor_text())
                                                .on_mouse_move(cx.listener(move |this, ev: &gpui_kit::MouseMoveEvent, _, cx| {
                                                    let cmd = ev.modifiers.platform || ev.modifiers.control;
                                                    this.schedule_diff_hover(
                                                        l_key.clone(),
                                                        l_file.clone(),
                                                        l_line,
                                                        false,
                                                        &l_text,
                                                        ev.position,
                                                        l_origin_x,
                                                        diff_char_w,
                                                        cmd,
                                                        None,
                                                        cx,
                                                    );
                                                }))
                                                .on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &gpui_kit::MouseDownEvent, _, cx| {
                                                    this.open_diff_context_menu(
                                                        l_file_ctx.clone(),
                                                        l_line,
                                                        false,
                                                        l_text_ctx.clone(),
                                                        ev.position,
                                                        l_origin_x,
                                                        diff_char_w,
                                                        cx,
                                                    );
                                                    cx.stop_propagation();
                                                }))
                                                .on_mouse_down(MouseButton::Left, cx.listener(move |this, ev: &gpui_kit::MouseDownEvent, _, cx| {
                                                    if ev.modifiers.platform || ev.modifiers.control {
                                                        this.goto_diff_definition(
                                                            l_file_click.clone(),
                                                            l_line,
                                                            false,
                                                            &l_text_click,
                                                            ev.position,
                                                            l_origin_x,
                                                            diff_char_w,
                                                            cx,
                                                        );
                                                    }
                                                }))
                                                .flex()
                                                .flex_row()
                                                .overflow_hidden()
                                                .child(div().flex_none().w(px(3.0)).self_stretch().bg(l_bar))
                                                .when(show_blame, |d| {
                                                    let label = l_blame
                                                        .map(|b| b.short_label(8))
                                                        .unwrap_or_default();
                                                    d.child(
                                                        div()
                                                            .flex_none()
                                                            .w(px(SPLIT_BLAME_W))
                                                            .self_stretch()
                                                            .px(px(5.0))
                                                            .border_r_1()
                                                            .border_color(theme.border)
                                                            .flex()
                                                            .items_center()
                                                            .overflow_hidden()
                                                            .whitespace_nowrap()
                                                            .truncate()
                                                            .text_size(px(10.5))
                                                            .text_color(theme.text_secondary)
                                                            .child(label),
                                                    )
                                                })
                                                .child(
                                                    div()
                                                        .flex_none()
                                                        .w(px(38.0))
                                                        .px(px(4.0))
                                                        .whitespace_nowrap()
                                                        .text_size(px(11.0))
                                                        .text_color(theme.text_secondary)
                                                        .child(l_num),
                                                )
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .when(!diff_wrap, |d| d.whitespace_nowrap().truncate())
                                                        .when(diff_wrap, |d| d.overflow_x_hidden())
                                                        .text_color(l_fg)
                                                        .child(l_el),
                                                ),
                                        )
                                        .child(div().flex_none().w(px(1.0)).self_stretch().bg(theme.border))
                                        .child(
                                            div()
                                                .id(SharedString::from(r_key.clone()))
                                                .flex_1()
                                                .min_w_0()
                                                .when(diff_wrap, |d| d.min_h_full().items_start().py(px(1.5)))
                                                .when(!diff_wrap, |d| d.h_full().items_center())
                                                .bg(r_bg)
                                                .when(r_cmd, |d| d.cursor_pointer())
                                                .when(!r_cmd, |d| d.cursor_text())
                                                .on_mouse_move(cx.listener(move |this, ev: &gpui_kit::MouseMoveEvent, _, cx| {
                                                    let cmd = ev.modifiers.platform || ev.modifiers.control;
                                                    this.schedule_diff_hover(
                                                        r_key.clone(),
                                                        r_file.clone(),
                                                        r_line,
                                                        true,
                                                        &r_text,
                                                        ev.position,
                                                        r_origin_x,
                                                        diff_char_w,
                                                        cmd,
                                                        r_diag.clone(),
                                                        cx,
                                                    );
                                                }))
                                                .on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &gpui_kit::MouseDownEvent, _, cx| {
                                                    this.open_diff_context_menu(
                                                        r_file_ctx.clone(),
                                                        r_line,
                                                        true,
                                                        r_text_ctx.clone(),
                                                        ev.position,
                                                        r_origin_x,
                                                        diff_char_w,
                                                        cx,
                                                    );
                                                    cx.stop_propagation();
                                                }))
                                                .on_mouse_down(MouseButton::Left, cx.listener(move |this, ev: &gpui_kit::MouseDownEvent, _, cx| {
                                                    if ev.modifiers.platform || ev.modifiers.control {
                                                        this.goto_diff_definition(
                                                            r_file_click.clone(),
                                                            r_line,
                                                            true,
                                                            &r_text_click,
                                                            ev.position,
                                                            r_origin_x,
                                                            diff_char_w,
                                                            cx,
                                                        );
                                                    }
                                                }))
                                                .flex()
                                                .flex_row()
                                                .overflow_hidden()
                                                .child(div().flex_none().w(px(3.0)).self_stretch().bg(r_bar))
                                                .when(show_blame, |d| {
                                                    let (label, is_uncommitted) = r_blame
                                                        .map(|b| (b.short_label(8), b.is_uncommitted))
                                                        .unwrap_or_default();
                                                    d.child(
                                                        div()
                                                            .flex_none()
                                                            .w(px(SPLIT_BLAME_W))
                                                            .self_stretch()
                                                            .px(px(5.0))
                                                            .border_r_1()
                                                            .border_color(theme.border)
                                                            .flex()
                                                            .items_center()
                                                            .overflow_hidden()
                                                            .whitespace_nowrap()
                                                            .truncate()
                                                            .text_size(px(10.5))
                                                            .text_color(if is_uncommitted {
                                                                rgb(0x4ade80).into()
                                                            } else {
                                                                theme.text_secondary
                                                            })
                                                            .child(label),
                                                    )
                                                })
                                                .child(
                                                    div()
                                                        .flex_none()
                                                        .w(px(38.0))
                                                        .px(px(4.0))
                                                        .whitespace_nowrap()
                                                        .text_size(px(11.0))
                                                        .text_color(theme.text_secondary)
                                                        .flex()
                                                        .flex_row()
                                                        .items_center()
                                                        .gap(px(3.0))
                                                        .when_some(r_diag_color, |d, c| {
                                                            d.child(div().w(px(5.0)).h(px(5.0)).rounded_full().bg(c))
                                                        })
                                                        .child(r_num),
                                                )
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .when(!diff_wrap, |d| d.whitespace_nowrap().truncate())
                                                        .when(diff_wrap, |d| d.overflow_x_hidden())
                                                        .text_color(r_fg)
                                                        .child(r_el),
                                                ),
                                        ),
                                );
                            }
                        } else {
                            let mut rendered_rows: usize = 0;
                            for (idx, row) in pd.unified.iter().enumerate() {
                                if rendered_rows >= 4000 {
                                    scroll_col = scroll_col.child(
                                        div()
                                            .flex_none()
                                            .w_full()
                                            .h(px(22.0))
                                            .px(px(12.0))
                                            .bg(rgba(0x94a3b80d))
                                            .border_t_1()
                                            .border_color(theme.border)
                                            .flex()
                                            .items_center()
                                            .text_size(px(11.0))
                                            .text_color(theme.text_secondary)
                                            .child("… remaining lines truncated (use Open File to view full file)"),
                                    );
                                    break;
                                }
                                if row.is_hunk_header {
                                    rendered_rows += 1;
                                    scroll_col = scroll_col.child(
                                        div()
                                            .flex_none()
                                            .w_full()
                                            .h(px(20.0))
                                            .bg(rgba(0x94a3b80d))
                                            .border_t_1()
                                            .border_color(theme.border)
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .child(div().w(px(75.0)).h_full())
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .px(px(6.0))
                                                    .whitespace_nowrap()
                                                    .truncate()
                                                    .text_size(px(11.0))
                                                    .text_color(theme.text_secondary)
                                                    .child(row.text.clone()),
                                            ),
                                    );
                                    continue;
                                }
                                if let Some(reg_id) = row.unchanged_region
                                    && !self.diff_expanded_unchanged.contains(&reg_id)
                                {
                                    if let Some(region) = pd.unchanged_regions.get(reg_id)
                                        && idx == region.unified_range.start
                                    {
                                        rendered_rows += 1;
                                        let unit = if region.line_count == 1 { "line" } else { "lines" };
                                        let label = format!(
                                            "{} unchanged {} (lines {}–{})",
                                            region.line_count, unit, region.start_line, region.end_line
                                        );
                                        scroll_col = scroll_col.child(
                                            div()
                                                .id(SharedString::from(format!("diff-uni-unchanged-{reg_id}")))
                                                .flex_none()
                                                .w_full()
                                                .h(px(22.0))
                                                .bg(rgba(0x94a3b812))
                                                .hover(|s| s.bg(rgba(0x94a3b824)))
                                                .border_y_1()
                                                .border_color(theme.border)
                                                .cursor_pointer()
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.diff_expanded_unchanged.insert(reg_id);
                                                    cx.notify();
                                                }))
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .child(
                                                    div()
                                                        .flex_none()
                                                        .w(px(75.0))
                                                        .px(px(6.0))
                                                        .text_size(px(11.0))
                                                        .text_color(theme.text_secondary)
                                                        .child("↕"),
                                                )
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .px(px(6.0))
                                                        .whitespace_nowrap()
                                                        .truncate()
                                                        .text_size(px(11.0))
                                                        .text_color(theme.text_secondary)
                                                        .child(label),
                                                ),
                                        );
                                    }
                                    continue;
                                }
                                rendered_rows += 1;
                                let (bg, bar) = match row.kind {
                                    DiffRowKind::Added => (rgba(0x22c55e22), rgba(0x4ade80ff)),
                                    DiffRowKind::Removed => (rgba(0xef444422), rgba(0xf87171ff)),
                                    DiffRowKind::Context => (rgba(0x00000000), rgba(0x00000000)),
                                };
                                let o_num = row
                                    .old_line
                                    .map(|n| format!("{n:>4}"))
                                    .unwrap_or_else(|| "    ".to_string());
                                let n_num = row
                                    .new_line
                                    .map(|n| format!("{n:>4}"))
                                    .unwrap_or_else(|| "    ".to_string());
                                let u_key = format!("uni-{idx}");
                                let u_cmd = self.diff_cmd_hovered_row.as_deref() == Some(u_key.as_str());
                                let u_diag = row.new_line.and_then(|ln| diag_by_line.get(&ln).cloned());
                                let u_diag_color = u_diag.as_ref().map(|(sev, _)| match *sev {
                                    lsp_types::DiagnosticSeverity::ERROR => rgb(0xf87171),
                                    lsp_types::DiagnosticSeverity::WARNING => rgb(0xfbbf24),
                                    _ => rgb(0x60a5fa),
                                });
                                const UNI_BLAME_W: f32 = 132.0;
                                let show_blame = self.diff_blame_enabled;
                                let u_origin_x = f32::from(diff_bounds_now.origin.x)
                                    + 81.0
                                    + if show_blame { UNI_BLAME_W } else { 0.0 };
                                let u_blame = if show_blame {
                                    match row.kind {
                                        DiffRowKind::Removed => {
                                            row.old_line.and_then(|ln| self.diff_blame_old.get(&ln))
                                        }
                                        DiffRowKind::Added | DiffRowKind::Context => {
                                            row.new_line.and_then(|ln| self.diff_blame_new.get(&ln))
                                        }
                                    }
                                } else {
                                    None
                                };
                                let u_file = row.file_path.clone();
                                let u_file_click = row.file_path.clone();
                                let u_is_new = row.new_line.is_some();
                                let u_line = row.new_line.or(row.old_line);
                                let u_text = row.text.clone();
                                let u_text_click = row.text.clone();
                                let u_file_ctx = row.file_path.clone();
                                let u_text_ctx = row.text.clone();
                                let u_hl = self.diff_unified_highlights.get(idx);
                                let u_el: gpui_kit::AnyElement =
                                    if let Some(spans) = u_hl.filter(|s| !s.is_empty())
                                        && !row.text.is_empty()
                                    {
                                        gpui_kit::StyledText::new(row.text.clone())
                                            .with_highlights(spans.clone())
                                            .into_any_element()
                                    } else {
                                        row.text.clone().into_any_element()
                                    };
                                scroll_col = scroll_col.child(
                                    div()
                                        .id(SharedString::from(u_key.clone()))
                                        .flex_none()
                                        .w_full()
                                        .when(diff_wrap, |d| d.min_h(px(20.0)).items_start().py(px(1.5)))
                                        .when(!diff_wrap, |d| d.h(px(20.0)).items_center())
                                        .bg(bg)
                                        .when(u_cmd, |d| d.cursor_pointer())
                                        .when(!u_cmd, |d| d.cursor_text())
                                        .on_mouse_move(cx.listener(move |this, ev: &gpui_kit::MouseMoveEvent, _, cx| {
                                            let cmd = ev.modifiers.platform || ev.modifiers.control;
                                            this.schedule_diff_hover(
                                                u_key.clone(),
                                                u_file.clone(),
                                                u_line,
                                                u_is_new,
                                                &u_text,
                                                ev.position,
                                                u_origin_x,
                                                diff_char_w,
                                                cmd,
                                                u_diag.clone(),
                                                cx,
                                            );
                                        }))
                                        .on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &gpui_kit::MouseDownEvent, _, cx| {
                                            this.open_diff_context_menu(
                                                u_file_ctx.clone(),
                                                u_line,
                                                u_is_new,
                                                u_text_ctx.clone(),
                                                ev.position,
                                                u_origin_x,
                                                diff_char_w,
                                                cx,
                                            );
                                            cx.stop_propagation();
                                        }))
                                        .on_mouse_down(MouseButton::Left, cx.listener(move |this, ev: &gpui_kit::MouseDownEvent, _, cx| {
                                            if ev.modifiers.platform || ev.modifiers.control {
                                                this.goto_diff_definition(
                                                    u_file_click.clone(),
                                                    u_line,
                                                    u_is_new,
                                                    &u_text_click,
                                                    ev.position,
                                                    u_origin_x,
                                                    diff_char_w,
                                                    cx,
                                                );
                                            }
                                        }))
                                        .flex()
                                        .flex_row()
                                        .overflow_hidden()
                                        .child(div().flex_none().w(px(3.0)).self_stretch().bg(bar))
                                        .when(show_blame, |d| {
                                            let (label, is_uncommitted) = u_blame
                                                .map(|b| (b.short_label(11), b.is_uncommitted))
                                                .unwrap_or_default();
                                            d.child(
                                                div()
                                                    .flex_none()
                                                    .w(px(UNI_BLAME_W))
                                                    .self_stretch()
                                                    .px(px(6.0))
                                                    .border_r_1()
                                                    .border_color(theme.border)
                                                    .flex()
                                                    .items_center()
                                                    .overflow_hidden()
                                                    .whitespace_nowrap()
                                                    .truncate()
                                                    .text_size(px(10.5))
                                                    .text_color(if is_uncommitted {
                                                        rgb(0x4ade80).into()
                                                    } else {
                                                        theme.text_secondary
                                                    })
                                                    .child(label),
                                            )
                                        })
                                        .child(
                                            div()
                                                .flex_none()
                                                .w(px(36.0))
                                                .px(px(3.0))
                                                .whitespace_nowrap()
                                                .text_size(px(11.0))
                                                .text_color(theme.text_secondary)
                                                .child(o_num),
                                        )
                                        .child(
                                            div()
                                                .flex_none()
                                                .w(px(36.0))
                                                .px(px(3.0))
                                                .whitespace_nowrap()
                                                .text_size(px(11.0))
                                                .text_color(theme.text_secondary)
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .gap(px(3.0))
                                                .when_some(u_diag_color, |d, c| {
                                                    d.child(div().w(px(5.0)).h(px(5.0)).rounded_full().bg(c))
                                                })
                                                .child(n_num),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .px(px(6.0))
                                                .when(!diff_wrap, |d| d.whitespace_nowrap().truncate())
                                                .when(diff_wrap, |d| d.overflow_x_hidden())
                                                .text_color(theme.text_primary)
                                                .child(u_el),
                                        ),
                                );
                            }
                        }
                        let mut diff_container = div()
                            .id("file-editor-diff-container")
                            .relative()
                            .flex_1()
                            .w_full()
                            .min_h_0()
                            .overflow_hidden()
                            .flex()
                            .flex_col()
                            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                                if !*hovered
                                    && (this.diff_hover_key.is_some()
                                        || this.diff_hover_popover.is_some()
                                        || this.diff_cmd_hovered_row.is_some())
                                {
                                    this.diff_hover_key = None;
                                    this.diff_hover_popover = None;
                                    this.diff_cmd_hovered_row = None;
                                    this.diff_hover_epoch += 1;
                                    cx.notify();
                                }
                            }))
                            .child(
                                gpui_kit::canvas(
                                    move |bounds, _, _| {
                                        diff_bounds_cell.set(bounds);
                                    },
                                    |_, _, _, _| {},
                                )
                                .absolute()
                                .inset_0(),
                            )
                            .child(scroll_col);

                        if let Some(ref pop) = self.diff_hover_popover {
                            let rel_x = f32::from(pop.anchor.x - diff_bounds_now.origin.x);
                            let rel_y = f32::from(pop.anchor.y - diff_bounds_now.origin.y);
                            let left = rel_x.clamp(8.0, (f32::from(diff_bounds_now.size.width) - 420.0).max(8.0));
                            let top = if rel_y > f32::from(diff_bounds_now.size.height) - 140.0 {
                                (rel_y - 120.0).max(8.0)
                            } else {
                                rel_y + 18.0
                            };
                            let mut card = div()
                                .id("diff-hover-popover")
                                .absolute()
                                .left(px(left))
                                .top(px(top))
                                .max_w(px(420.0))
                                .occlude()
                                .on_scroll(|_, _, cx| cx.stop_propagation())
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .bg(theme.bg_panel)
                                .border_1()
                                .border_color(theme.border_active_stack)
                                .rounded(px(6.0))
                                .shadow_md()
                                .px(px(10.0))
                                .py(px(8.0))
                                .flex()
                                .flex_col()
                                .gap(px(4.0));

                            if let Some((sev, ref msg)) = pop.diagnostic {
                                let color = match sev {
                                    lsp_types::DiagnosticSeverity::ERROR => theme.danger,
                                    lsp_types::DiagnosticSeverity::WARNING => theme.warning,
                                    _ => theme.info,
                                };
                                card = card.child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(color)
                                        .child(msg.clone()),
                                );
                            }
                            if let Some(ref hover_text) = pop.hover_text {
                                card = card.child(
                                    div()
                                        .font_family(theme.mono_font_family.clone())
                                        .text_size(px(11.5))
                                        .text_color(theme.text_primary)
                                        .child(hover_text.clone()),
                                );
                            } else if let Some(ref summary) = pop.fallback_summary {
                                card = card.child(
                                    div()
                                        .font_family(theme.mono_font_family.clone())
                                        .text_size(px(11.5))
                                        .text_color(theme.text_primary)
                                        .child(summary.clone()),
                                );
                            }
                            card = card.child(
                                div()
                                    .text_size(px(10.0))
                                    .text_color(theme.text_secondary)
                                    .child(format!("⌘+Click `{}` to go to definition", pop.symbol)),
                            );
                            diff_container = diff_container.child(card);
                        }

                        diff_container.into_any_element()
                    } else {
                        Editor::new(&self.editor_state)
                            .h_full()
                            .bordered(false)
                            .text_size(px(editor_font_size))
                            .into_any_element()
                    }

    }
}
