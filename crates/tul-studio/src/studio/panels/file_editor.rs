use std::ops::Range;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::FontWeight;
use gpui_kit::StatefulInteractiveElement as _;
use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::highlighter::Diagnostic;
use gpui_kit::component::input::{
    Editor, EditorState, GutterColumn, InputEvent, InputHitArea, LineDecoration,
    LineDecorationProvider, Position, RopeExt as _, TabSize,
};
use gpui_kit::component::tag::Tag;
use gpui_kit::component::Sizable as _;
use gpui_kit::{
    div, px, rgb, rgba, App, AppContext, Context, Focusable as _, Entity, InteractiveElement,
    IntoElement, MouseButton, ParentElement, Render, SharedString, Styled, TestSupportExt as _,
    Window,
};
use tul_gpui::ComponentContext;

use crate::studio::lsp::{
    attach_editor_intelligence, language_for_path, LspKind, LspServerStatus,
};
use crate::studio::panels::panel_toolbar;
use crate::studio::state::{EditorCommand, StudioState};

#[derive(Clone, Copy, PartialEq, Eq)]
enum DiffLineKind {
    Context,
    Added,
    Removed,
    Hunk,
    Header,
}

fn analyze_diff_lines(content: &str) -> (Vec<DiffLineKind>, Vec<u32>, usize, usize) {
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

struct DebugLineDecorations {
    studio: Entity<StudioState>,
    path: PathBuf,
    diff_kinds: Option<std::rc::Rc<Vec<DiffLineKind>>>,
}

impl LineDecorationProvider for DebugLineDecorations {
    fn line_decorations(&self, rows: Range<usize>, cx: &App) -> Vec<LineDecoration> {
        let s = self.studio.read(cx);
        let muted = s.debug_breakpoints_muted;
        let bps = s.debug_breakpoints.get(&self.path);
        let active_loc = s.active_debug_location();
        let active_row = active_loc.and_then(|(p, line)| {
            if p == self.path && line > 0 {
                Some((line - 1) as usize)
            } else {
                None
            }
        });

        let dec_list = s.editor_decorations_for(&self.path);
        let plugin_decs = if dec_list.is_empty() {
            None
        } else {
            Some(&dec_list)
        };

        let mut decs = Vec::new();
        for row in rows {
            let line1 = (row + 1) as u32;
            let bp_opt = bps.and_then(|list| list.iter().find(|b| b.line == line1));
            let is_active = active_row == Some(row);
            let plugin_hl = plugin_decs.and_then(|list| {
                list.iter().find_map(|d| match d {
                    tul_plugin_abi::EditorDecoration::LineHighlight { line, tone }
                        if *line == line1 =>
                    {
                        Some(tone.as_str())
                    }
                    _ => None,
                })
            });
            let plugin_gutter = plugin_decs.and_then(|list| {
                list.iter().find_map(|d| match d {
                    tul_plugin_abi::EditorDecoration::GutterBar { line, tone, .. }
                        if *line == line1 =>
                    {
                        Some(tone.as_str())
                    }
                    _ => None,
                })
            });

            let diff_kind = self
                .diff_kinds
                .as_ref()
                .and_then(|k| k.get(row).copied())
                .filter(|k| *k != DiffLineKind::Context);

            if bp_opt.is_none()
                && !is_active
                && plugin_hl.is_none()
                && plugin_gutter.is_none()
                && diff_kind.is_none()
            {
                continue;
            }
            let mut dec = LineDecoration::new(row);
            if is_active {
                dec = dec.with_background(rgba(0x3b82f63d).into());
            } else if let Some(dk) = diff_kind {
                let bg = match dk {
                    DiffLineKind::Added => rgba(0x22c55e2b),
                    DiffLineKind::Removed => rgba(0xef44442b),
                    DiffLineKind::Hunk => rgba(0x3b82f629),
                    DiffLineKind::Header => rgba(0x94a3b81a),
                    DiffLineKind::Context => rgba(0x00000000),
                };
                dec = dec.with_background(bg.into());
            } else if let Some(tone) = plugin_hl {
                let bg = match tone {
                    "added" => rgba(0x22c55e1f),
                    "deleted" => rgba(0xef44441f),
                    _ => rgba(0x3b82f61f),
                };
                dec = dec.with_background(bg.into());
            }
            if let Some(bp) = bp_opt {
                let col = if muted || !bp.enabled {
                    rgb(0x6b7280).into()
                } else if bp.condition.is_some() {
                    rgb(0xf59e0b).into()
                } else {
                    rgb(0xef4444).into()
                };
                dec = dec.with_gutter_icon(IconName::CircleDot.path(), col);
            } else if is_active {
                dec = dec.with_gutter_icon(IconName::ArrowRight.path(), rgb(0x60a5fa).into());
            } else if let Some(dk) = diff_kind {
                match dk {
                    DiffLineKind::Added => {
                        dec = dec.with_gutter_icon(IconName::Plus.path(), rgb(0x4ade80).into());
                    }
                    DiffLineKind::Removed => {
                        dec = dec.with_gutter_icon(IconName::Minus.path(), rgb(0xf87171).into());
                    }
                    DiffLineKind::Hunk => {
                        dec = dec.with_gutter_icon(
                            IconName::ArrowRight.path(),
                            rgb(0x60a5fa).into(),
                        );
                    }
                    DiffLineKind::Header | DiffLineKind::Context => {}
                }
            } else if let Some(tone) = plugin_gutter {
                let col = match tone {
                    "added" => rgb(0x22c55e).into(),
                    "deleted" => rgb(0xef4444).into(),
                    _ => rgb(0x3b82f6).into(),
                };
                dec = dec.with_gutter_icon(IconName::Minus.path(), col);
            }
            decs.push(dec);
        }
        decs
    }

    fn has_gutter_icons(&self) -> bool {
        true
    }
}

pub struct FileEditorPanel {
    ctx: ComponentContext,
    studio: Entity<StudioState>,
    lsp_manager: std::sync::Arc<crate::studio::lsp::LspManager>,
    path: PathBuf,
    file_name: String,
    lang: String,
    lsp_kind: Option<LspKind>,
    editor_state: Entity<EditorState>,
    saved_content: String,
    dirty: bool,
    soft_wrap: bool,
    load_error: Option<String>,
    last_diag_rev: u64,
    last_nav_seq: u64,
    is_diff: bool,
    diff_hunk_lines: Vec<u32>,
    diff_added: usize,
    diff_removed: usize,
    diff_split_mode: bool,
    parsed_diff: Option<crate::studio::diff_engine::ParsedUnifiedDiff>,
    diff_scroll_handle: gpui_kit::ScrollHandle,
    diff_current_hunk: usize,
    buffer_rev: u64,
    last_save_seq: u64,
    last_bp_rev: u64,
    synced_settings_rev: u64,
    last_editor_cmd_seq: u64,
}

impl FileEditorPanel {
    pub fn new(
        ctx: ComponentContext,
        studio: Entity<StudioState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let editor_domain = studio.read(cx).editor_domain.clone();
        cx.observe(&editor_domain, |_, _, cx| cx.notify()).detach();

        let path_str = ctx
            .initial_state
            .get("path")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let raw_path = PathBuf::from(&path_str);
        let path = std::fs::canonicalize(&raw_path).unwrap_or(raw_path);
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Untitled")
            .to_string();

        let lsp_lang = language_for_path(&path);

        let (initial_content, load_error) = if path.as_os_str().is_empty() {
            (String::new(), Some("No file path specified".to_string()))
        } else {
            match std::fs::read_to_string(&path) {
                Ok(txt) => (txt, None),
                Err(e) => (String::new(), Some(format!("Failed to read file: {e}"))),
            }
        };

        let (lang, lsp_manager, settings, settings_rev, editor_cmd_seq, save_seq) = {
            let s = studio.read(cx);
            (
                s.language_for_path(&path),
                s.lsp_manager.clone(),
                s.settings.clone(),
                s.settings_revision,
                s.editor_command_seq,
                s.save_request_seq,
            )
        };
        let lsp_kind = lsp_manager.resolve_language_for_path(&path).map(|(_, k)| k);
        if lsp_kind.is_some() && load_error.is_none() {
            lsp_manager.did_open(&path, initial_content.clone());
        }

        let is_diff = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("diff") || e.eq_ignore_ascii_case("patch"));
        let (diff_kinds_rc, diff_hunk_lines, diff_added, diff_removed, parsed_diff) = if is_diff {
            let (k, h, _, _) = analyze_diff_lines(&initial_content);
            let parsed = crate::studio::diff_engine::parse_unified_diff(&initial_content);
            let a = parsed.added;
            let r = parsed.removed;
            (Some(std::rc::Rc::new(k)), h, a, r, Some(parsed))
        } else {
            (None, Vec::new(), 0, 0, None)
        };
        let lang = if is_diff { "diff".to_string() } else { lang };
        let tab_size = settings.effective_tab_size(&lang);
        let studio_for_lsp = studio.clone();
        let studio_for_dec = studio.clone();
        let path_for_lsp = path.clone();
        let path_for_dec = path.clone();

        let editor_state = cx.new(|cx| {
            let mut st = EditorState::new(window, cx)
                .default_value(initial_content.clone())
                .language(lang.clone())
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
                lsp_manager,
                studio_for_lsp,
                path_for_lsp,
                lsp_lang,
                lsp_kind.clone(),
            );
            st.create_line_decorations_collection(
                Rc::new(DebugLineDecorations {
                    studio: studio_for_dec,
                    path: path_for_dec,
                    diff_kinds: diff_kinds_rc.clone(),
                }),
                cx,
            );
            st
        });

        let st_change = studio.clone();
        let path_change = path.clone();
        let lsp_change_kind = lsp_kind.clone();
        cx.subscribe(&editor_state, move |this, state, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                this.buffer_rev += 1;
                st_change.update(cx, |s, _| {
                    s.bump_buffer_rev(&path_change);
                });
                let text = state.read(cx).value().to_string();
                let is_dirty = text != this.saved_content;
                if is_dirty != this.dirty {
                    this.dirty = is_dirty;
                    let title = if is_dirty {
                        format!("• {}", this.file_name)
                    } else {
                        this.file_name.clone()
                    };
                    this.ctx.set_title(title, cx);
                }
                if lsp_change_kind.is_some() {
                    st_change.read(cx).lsp_manager.did_change(&path_change, text);
                }
                cx.notify();
            }
        })
        .detach();

        let lsp_manager = studio.read(cx).lsp_manager.clone();
        Self {
            ctx,
            studio,
            lsp_manager,
            path,
            file_name,
            lang,
            lsp_kind,
            editor_state,
            saved_content: initial_content,
            dirty: false,
            soft_wrap: settings.soft_wrap,
            load_error,
            last_diag_rev: 0,
            last_nav_seq: 0,
            is_diff,
            diff_hunk_lines,
            diff_added,
            diff_removed,
            diff_split_mode: false,
            parsed_diff,
            diff_scroll_handle: gpui_kit::ScrollHandle::new(),
            diff_current_hunk: 0,
            buffer_rev: 1,
            last_save_seq: save_seq,
            last_bp_rev: 0,
            synced_settings_rev: settings_rev,
            last_editor_cmd_seq: editor_cmd_seq,
        }
    }

    fn is_target_editor(&self, window: &Window, cx: &App, active_file: &Option<PathBuf>) -> bool {
        if self.editor_state.read(cx).focus_handle(cx).is_focused(window) {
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
            Some("file_editor") => active_comp_id.as_ref() == Some(&self.ctx.component_id),
            Some("script_editor") => false,
            _ => active_file.as_ref() == Some(&self.path),
        }
    }

    fn save_file(&mut self, cx: &mut Context<Self>) {
        let text = self.editor_state.read(cx).value().to_string();
        let tmp_name = format!(
            "{}.tul-tmp.{}",
            self.path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("file"),
            std::process::id()
        );
        let tmp_path = self.path.with_file_name(tmp_name);
        let write_res = std::fs::write(&tmp_path, &text).and_then(|_| std::fs::rename(&tmp_path, &self.path));
        if write_res.is_err() {
            let _ = std::fs::remove_file(&tmp_path);
        }
        match write_res {
            Ok(()) => {
                self.saved_content = text.clone();
                self.dirty = false;
                self.load_error = None;
                self.ctx.set_title(self.file_name.clone(), cx);
                if self.lsp_kind.is_some() {
                    self.lsp_manager.did_save(&self.path, text);
                }
                let idx = self.studio.read(cx).search_index.clone();
                let saved_path = self.path.clone();
                cx.background_executor()
                    .spawn(async move { idx.reindex_file(&saved_path) })
                    .detach();
            }
            Err(e) => {
                self.load_error = Some(format!("Save failed: {e}"));
            }
        }
        cx.notify();
    }

    fn sync_diagnostics(&mut self, diags: Vec<lsp_types::Diagnostic>, cx: &mut Context<Self>) {
        self.editor_state.update(cx, |ed, cx| {
            let line_count = ed.text().lines_len();
            if let Some(set) = ed.diagnostics_mut() {
                set.clear();
                if line_count > 0 {
                    let max_line = line_count.saturating_sub(1) as u32;
                    for mut d in diags {
                        d.range.start.line = d.range.start.line.min(max_line);
                        d.range.end.line = d.range.end.line.min(max_line);
                        set.push(Diagnostic::from(d));
                    }
                }
            }
            cx.notify();
        });
    }
}

impl Drop for FileEditorPanel {
    fn drop(&mut self) {
        if self.lsp_kind.is_some() {
            self.lsp_manager.did_close(&self.path);
        }
    }
}

impl Render for FileEditorPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.ctx.theme(cx);
        let (
            project_root,
            diag_rev,
            pending_nav,
            save_seq,
            bp_rev,
            lsp_status,
            active_file,
            file_diags,
            settings,
            settings_rev,
            editor_cmd_seq,
            pending_editor_cmd,
        ) = {
            let s = self.studio.read(cx);
            let status = match &self.lsp_kind {
                Some(LspKind::Rust) => Some(s.lsp_rust_status.clone()),
                Some(LspKind::TypeScript) => Some(s.lsp_ts_status.clone()),
                Some(LspKind::Go) => Some(s.lsp_go_status.clone()),
                Some(LspKind::Plugin(lang)) => Some(
                    s.lsp_plugin_statuses
                        .get(lang)
                        .cloned()
                        .unwrap_or(LspServerStatus::Stopped),
                ),
                None => None,
            };
            let diags = s.lsp_diagnostics.get(&self.path).cloned().unwrap_or_default();
            (
                s.project_root.clone(),
                s.lsp_diagnostics_rev,
                s.pending_navigation.clone(),
                s.save_request_seq,
                s.debug_breakpoints_rev,
                status,
                s.active_file_path.clone(),
                diags,
                s.settings.clone(),
                s.settings_revision,
                s.editor_command_seq,
                s.pending_editor_command,
            )
        };

        if settings_rev != self.synced_settings_rev {
            self.synced_settings_rev = settings_rev;
            self.soft_wrap = settings.soft_wrap;
            let tab_size = settings.effective_tab_size(&self.lang);
            let hard_tabs = settings.hard_tabs;
            let line_number = settings.line_numbers;
            let folding = settings.folding;
            let indent_guides = settings.indent_guides;
            let auto_close = settings.auto_close_brackets;
            let smart_indent = settings.smart_indent;
            let wrap = settings.soft_wrap;
            self.editor_state.update(cx, |ed, cx| {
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

        if editor_cmd_seq != self.last_editor_cmd_seq {
            self.last_editor_cmd_seq = editor_cmd_seq;
            if let Some(cmd) = pending_editor_cmd
                && self.is_target_editor(window, cx, &active_file)
            {
                self.editor_state.update(cx, |ed, cx| match cmd {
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

        if diag_rev != self.last_diag_rev {
            self.last_diag_rev = diag_rev;
            self.sync_diagnostics(file_diags.clone(), cx);
        }

        if bp_rev != self.last_bp_rev {
            self.last_bp_rev = bp_rev;
            self.editor_state.update(cx, |_, cx| cx.notify());
        }

        if save_seq != self.last_save_seq {
            self.last_save_seq = save_seq;
            if active_file.as_ref() == Some(&self.path) {
                self.save_file(cx);
            }
        }

        if let Some((nav_path, line, col, seq)) = pending_nav {
            if seq != self.last_nav_seq && nav_path == self.path {
                self.last_nav_seq = seq;
                self.editor_state.update(cx, |ed, cx| {
                    let max_line = ed.text().lines_len().saturating_sub(1) as u32;
                    let pos = Position::new(line.min(max_line), col);
                    ed.unfold_at(pos, cx);
                    ed.set_cursor_position(pos, window, cx);
                    ed.focus(window, cx);
                });
            }
        }

        let rel_path = self
            .path
            .strip_prefix(&project_root)
            .unwrap_or(&self.path)
            .display()
            .to_string();

        let (cursor_pos, line_count) = {
            let ed = self.editor_state.read(cx);
            (ed.cursor_position(), ed.text().lines_len())
        };
        let caret_line1 = cursor_pos.line + 1;

        let err_count = file_diags
            .iter()
            .filter(|d| {
                d.severity
                    .is_none_or(|sev| sev == lsp_types::DiagnosticSeverity::ERROR)
            })
            .count();
        let warn_count = file_diags
            .iter()
            .filter(|d| d.severity == Some(lsp_types::DiagnosticSeverity::WARNING))
            .count();

        let ed_for_gutter = self.editor_state.clone();
        let st_for_gutter = self.studio.clone();
        let path_for_gutter = self.path.clone();

        let st_bp_btn = self.studio.clone();
        let path_bp_btn = self.path.clone();

        let wrap_btn = if self.soft_wrap {
            Button::new("file-editor-wrap-btn").secondary()
        } else {
            Button::new("file-editor-wrap-btn").ghost()
        }
        .xsmall()
        .label("Wrap")
        .tooltip("Toggle Soft Wrap")
        .on_click(cx.listener(|this, _, window, cx| {
            this.soft_wrap = !this.soft_wrap;
            let w = this.soft_wrap;
            this.editor_state
                .update(cx, |ed, cx| ed.set_soft_wrap(w, window, cx));
            cx.notify();
        }));

        let save_btn = if self.dirty {
            Button::new("file-editor-save-btn").primary()
        } else {
            Button::new("file-editor-save-btn").outline()
        }
        .xsmall()
        .icon(IconName::Save)
        .label(if self.dirty { "Save*" } else { "Save" })
        .tooltip("Save File (⌘S)")
        .on_click(cx.listener(|this, _, _, cx| {
            this.save_file(cx);
        }));

        let mut root = div()
            .id(SharedString::from(format!("tul-studio-file-editor-{}", self.file_name)))
            .test_support()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.bg_editor)
            .text_color(theme.text_primary)
            .child(
                panel_toolbar(&theme)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(11.5))
                                    .font_family(theme.mono_font_family.clone())
                                    .text_color(theme.text_secondary)
                                    .child(if self.is_diff {
                                        self.file_name.clone()
                                    } else {
                                        rel_path
                                    }),
                            )
                            .child(Tag::secondary().outline().child(self.lang.clone()))
                            .when(self.is_diff, |d| {
                                let hunk_count = self
                                    .parsed_diff
                                    .as_ref()
                                    .map(|p| p.hunk_indices_unified.len())
                                    .unwrap_or(self.diff_hunk_lines.len());
                                d.child(
                                    div()
                                        .flex_none()
                                        .px(px(6.0))
                                        .py(px(1.0))
                                        .rounded(px(4.0))
                                        .bg(rgba(0x22c55e24))
                                        .text_size(px(11.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(0x4ade80))
                                        .child(format!("+{}", self.diff_added)),
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .px(px(6.0))
                                        .py(px(1.0))
                                        .rounded(px(4.0))
                                        .bg(rgba(0xef444424))
                                        .text_size(px(11.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(0xf87171))
                                        .child(format!("-{}", self.diff_removed)),
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .text_size(px(11.0))
                                        .text_color(theme.text_secondary)
                                        .child(format!("{hunk_count} hunks")),
                                )
                            }),
                    )
                    .child(if self.is_diff {
                        let split_mode = self.diff_split_mode;
                        div()
                            .flex_none()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(4.0))
                            .child(
                                Button::new("diff-mode-unified-btn")
                                    .xsmall()
                                    .when(!split_mode, |b| b.primary())
                                    .when(split_mode, |b| b.ghost())
                                    .label("Unified")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.diff_split_mode = false;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("diff-mode-split-btn")
                                    .xsmall()
                                    .when(split_mode, |b| b.primary())
                                    .when(!split_mode, |b| b.ghost())
                                    .label("Split")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.diff_split_mode = true;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("diff-prev-hunk-btn")
                                    .ghost()
                                    .xsmall()
                                    .label("↑ Prev")
                                    .tooltip("Previous Diff Hunk")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some(ref pd) = this.parsed_diff {
                                            let indices = if this.diff_split_mode {
                                                &pd.hunk_indices_split
                                            } else {
                                                &pd.hunk_indices_unified
                                            };
                                            if !indices.is_empty() {
                                                this.diff_current_hunk = if this.diff_current_hunk == 0 {
                                                    indices.len() - 1
                                                } else {
                                                    this.diff_current_hunk - 1
                                                };
                                                let row_idx = indices[this.diff_current_hunk];
                                                this.diff_scroll_handle.set_offset(gpui_kit::point(
                                                    px(0.0),
                                                    px(-(row_idx as f32 * 20.0)),
                                                ));
                                                cx.notify();
                                            }
                                        }
                                    })),
                            )
                            .child(
                                Button::new("diff-next-hunk-btn")
                                    .ghost()
                                    .xsmall()
                                    .label("↓ Next")
                                    .tooltip("Next Diff Hunk")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some(ref pd) = this.parsed_diff {
                                            let indices = if this.diff_split_mode {
                                                &pd.hunk_indices_split
                                            } else {
                                                &pd.hunk_indices_unified
                                            };
                                            if !indices.is_empty() {
                                                this.diff_current_hunk =
                                                    (this.diff_current_hunk + 1) % indices.len();
                                                let row_idx = indices[this.diff_current_hunk];
                                                this.diff_scroll_handle.set_offset(gpui_kit::point(
                                                    px(0.0),
                                                    px(-(row_idx as f32 * 20.0)),
                                                ));
                                                cx.notify();
                                            }
                                        }
                                    })),
                            )
                    } else {
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap(px(4.0))
                            .child(save_btn)
                            .child(
                                Button::new("file-editor-find-btn")
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::Search)
                                    .label("Find")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.editor_state.update(cx, |ed, cx| {
                                            ed.focus(window, cx);
                                            ed.open_search(false, cx);
                                        });
                                    })),
                            )
                            .child(
                                Button::new("file-editor-bp-btn")
                                    .outline()
                                    .xsmall()
                                    .icon(IconName::CircleDot)
                                    .label("Breakpoint")
                                    .tooltip("Toggle Breakpoint at Caret Line")
                                    .on_click(move |_, _, cx| {
                                        st_bp_btn.update(cx, |s, cx| {
                                            s.toggle_breakpoint(
                                                path_bp_btn.clone(),
                                                caret_line1,
                                                cx,
                                            );
                                        });
                                    }),
                            )
                            .child(wrap_btn)
                    }),
            );

        if let Some(ref err) = self.load_error {
            root = root.child(
                div()
                    .flex_none()
                    .px(px(10.0))
                    .py(px(4.0))
                    .bg(rgba(0xef444422))
                    .text_color(rgb(0xfca5a5))
                    .text_size(px(11.5))
                    .child(err.clone()),
            );
        }

        let st_lsp_retry = self.studio.clone();
        let st_lsp_install = self.studio.clone();
        let lsp_kind_opt = self.lsp_kind.clone();
        let lsp_widget: gpui_kit::AnyElement = match (lsp_kind_opt, lsp_status) {
            (Some(kind), Some(st)) => match st {
                LspServerStatus::Ready(name) => {
                    Tag::success().outline().child(format!("LSP: {name}")).into_any_element()
                }
                LspServerStatus::Starting => {
                    Tag::info().outline().child("LSP: Starting…").into_any_element()
                }
                LspServerStatus::Unavailable(ref msg) => {
                    let short = st.short_label();
                    let kind_retry = kind.clone();
                    let mut row = div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(4.0))
                        .child(
                            Button::new("file-editor-lsp-retry-btn")
                                .ghost()
                                .xsmall()
                                .label(format!("LSP: {short} (Retry)"))
                                .tooltip(msg.clone())
                                .on_click(move |_, _, cx| {
                                    st_lsp_retry
                                        .read(cx)
                                        .lsp_manager
                                        .clone()
                                        .retry(kind_retry.clone());
                                }),
                        );
                    if kind == LspKind::Rust {
                        row = row.child(
                            Button::new("file-editor-lsp-install-ra-btn")
                                .outline()
                                .xsmall()
                                .label("Install rust-analyzer")
                                .tooltip("Run `rustup component add rust-analyzer`")
                                .on_click(move |_, _, cx| {
                                    st_lsp_install
                                        .read(cx)
                                        .lsp_manager
                                        .clone()
                                        .install_rust_analyzer();
                                }),
                        );
                    }
                    row.into_any_element()
                }
                LspServerStatus::Error(msg) => Button::new("file-editor-lsp-retry-btn")
                    .ghost()
                    .xsmall()
                    .text_color(rgb(0xfca5a5))
                    .label("LSP: Error (Retry)")
                    .tooltip(msg)
                    .on_click(move |_, _, cx| {
                        st_lsp_retry
                            .read(cx)
                            .lsp_manager
                            .clone()
                            .retry(kind.clone());
                    })
                    .into_any_element(),
                LspServerStatus::Stopped => Tag::secondary().outline().child("LSP: Idle").into_any_element(),
            },
            _ => Tag::secondary().outline().child("LSP: —").into_any_element(),
        };

        let tab_spaces = format!(
            "{}: {}",
            if settings.hard_tabs { "Tabs" } else { "Spaces" },
            settings.effective_tab_size(&self.lang)
        );
        let editor_font_size = settings.clamped_font_size();
        let comp_label = if settings.auto_completions {
            "Comp: Auto"
        } else {
            "Comp: Manual"
        };

        root.child(
            div()
                .flex_1()
                .w_full()
                .min_h_0()
                .overflow_hidden()
                .flex()
                .flex_col()
                .on_mouse_down(MouseButton::Left, move |ev, _, cx| {
                    let hit = ed_for_gutter.read(cx).hit_test(ev.position);
                    if let Some(h) = hit {
                        if let InputHitArea::Gutter { column, .. } = h.area {
                            if column != Some(GutterColumn::FoldIcons) {
                                if let Some(row) = h.row {
                                    st_for_gutter.update(cx, |s, cx| {
                                        s.toggle_breakpoint(
                                            path_for_gutter.clone(),
                                            row as u32 + 1,
                                            cx,
                                        );
                                    });
                                }
                            }
                        }
                    }
                })
                .child(if self.is_diff {
                    if let Some(ref pd) = self.parsed_diff {
                        use crate::studio::diff_engine::DiffRowKind;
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
                            for row in pd.split.iter().take(1200) {
                                if row.is_hunk_header {
                                    scroll_col = scroll_col.child(
                                        div()
                                            .flex_none()
                                            .w_full()
                                            .h(px(20.0))
                                            .px(px(10.0))
                                            .bg(theme.bg_tab)
                                            .text_size(px(11.0))
                                            .text_color(rgb(0x60a5fa))
                                            .flex()
                                            .items_center()
                                            .child(row.hunk_label.clone()),
                                    );
                                    continue;
                                }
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
                                scroll_col = scroll_col.child(
                                    div()
                                        .flex_none()
                                        .w_full()
                                        .h(px(20.0))
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .h_full()
                                                .bg(l_bg)
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .overflow_hidden()
                                                .child(div().w(px(3.0)).h_full().bg(l_bar))
                                                .child(
                                                    div()
                                                        .flex_none()
                                                        .w(px(38.0))
                                                        .px(px(4.0))
                                                        .text_size(px(11.0))
                                                        .text_color(theme.text_secondary)
                                                        .child(l_num),
                                                )
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .whitespace_nowrap()
                                                        .truncate()
                                                        .text_color(l_fg)
                                                        .child(row.left_text.clone()),
                                                ),
                                        )
                                        .child(div().w(px(1.0)).h_full().bg(theme.border))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .h_full()
                                                .bg(r_bg)
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .overflow_hidden()
                                                .child(div().w(px(3.0)).h_full().bg(r_bar))
                                                .child(
                                                    div()
                                                        .flex_none()
                                                        .w(px(38.0))
                                                        .px(px(4.0))
                                                        .text_size(px(11.0))
                                                        .text_color(theme.text_secondary)
                                                        .child(r_num),
                                                )
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .whitespace_nowrap()
                                                        .truncate()
                                                        .text_color(r_fg)
                                                        .child(row.right_text.clone()),
                                                ),
                                        ),
                                );
                            }
                        } else {
                            for row in pd.unified.iter().take(1200) {
                                if row.is_hunk_header {
                                    scroll_col = scroll_col.child(
                                        div()
                                            .flex_none()
                                            .w_full()
                                            .h(px(20.0))
                                            .px(px(10.0))
                                            .bg(theme.bg_tab)
                                            .text_size(px(11.0))
                                            .text_color(rgb(0x60a5fa))
                                            .flex()
                                            .items_center()
                                            .child(row.text.clone()),
                                    );
                                    continue;
                                }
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
                                scroll_col = scroll_col.child(
                                    div()
                                        .flex_none()
                                        .w_full()
                                        .h(px(20.0))
                                        .bg(bg)
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .overflow_hidden()
                                        .child(div().w(px(3.0)).h_full().bg(bar))
                                        .child(
                                            div()
                                                .flex_none()
                                                .w(px(36.0))
                                                .px(px(3.0))
                                                .text_size(px(11.0))
                                                .text_color(theme.text_secondary)
                                                .child(o_num),
                                        )
                                        .child(
                                            div()
                                                .flex_none()
                                                .w(px(36.0))
                                                .px(px(3.0))
                                                .text_size(px(11.0))
                                                .text_color(theme.text_secondary)
                                                .child(n_num),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .px(px(6.0))
                                                .whitespace_nowrap()
                                                .truncate()
                                                .text_color(theme.text_primary)
                                                .child(row.text.clone()),
                                        ),
                                );
                            }
                        }
                        scroll_col.into_any_element()
                    } else {
                        Editor::new(&self.editor_state)
                            .h_full()
                            .bordered(false)
                            .text_size(px(editor_font_size))
                            .into_any_element()
                    }
                } else {
                    Editor::new(&self.editor_state)
                        .h_full()
                        .bordered(false)
                        .text_size(px(editor_font_size))
                        .into_any_element()
                }),
        )
        .child(
            div()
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
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(lsp_widget)
                        .child(format!("{line_count} lines"))
                        .child(
                            div()
                                .text_color(if err_count > 0 {
                                    rgb(0xfca5a5).into()
                                } else {
                                    theme.text_secondary
                                })
                                .child(format!("{err_count} err · {warn_count} warn")),
                        ),
                )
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
                        .child(comp_label)
                        .child(if self.soft_wrap {
                            "Wrap: On"
                        } else {
                            "Wrap: Off"
                        }),
                ),
        )
    }
}
