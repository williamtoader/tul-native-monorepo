mod code_view;
mod diff_view;
mod lsp_overlays;
mod markdown_view;

use code_view::DebugLineDecorations;
use diff_view::{
    analyze_diff_lines, compute_diff_syntax_highlights, measure_mono_char_width, DiffHighlightRuns,
    DiffHoverPopover, DiffLineKind,
};
use lsp_overlays::EditorLspOverlay;
use markdown_view::MarkdownPreviewState;

use std::collections::{HashMap, HashSet, VecDeque};
use std::ops::Range;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::FontWeight;
use gpui_kit::StatefulInteractiveElement as _;
use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::highlighter::Diagnostic;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::input::{
    Editor, EditorState, GutterColumn, InputEvent, InputHitArea, LineDecoration,
    LineDecorationProvider, Position, RopeExt as _, TabSize,
};
use gpui_kit::component::tag::Tag;
use gpui_kit::component::text::{markdown_ast, MarkdownNode, TextView};
use gpui_kit::component::Sizable as _;
use gpui_kit::{
    canvas, div, img, px, rgb, rgba, App, AppContext, Bounds, ClipboardItem, Context, CursorStyle,
    Entity, FocusHandle, Focusable as _, InteractiveElement, IntoElement, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, ObjectFit, ParentElement, PinchEvent, Pixels,
    Point, Render, ScrollDelta, ScrollEvent, SharedString, Styled, StyledImage as _,
    TestSupportExt as _, TouchPhase, Window,
};
use tul_gpui::ComponentContext;

use crate::studio::lsp::{
    attach_editor_intelligence, language_for_path, LspKind,
};
use crate::studio::markdown::{
    extract_markdown_headings, is_markdown_path, prepare_markdown_preview, resolve_markdown_link,
    slugify_heading, MarkdownLinkTarget, MarkdownPreviewMode, PreparedMarkdown,
    DEFAULT_MAX_PREVIEW_BYTES, DEFAULT_MAX_PREVIEW_LINES,
};
use crate::studio::mermaid::{
    classify_mermaid_header, extract_mermaid_blocks, hash_mermaid_source,
    rasterize_svg_to_png_bytes, render_mermaid_block, render_svg_viewport_to_render_image,
    MermaidDiagramKind, MermaidPalette, MermaidRenderKey, MermaidRenderResult,
};
use crate::studio::panels::panel_toolbar;
use crate::studio::state::{EditorCommand, StudioState};


pub struct FileEditorPanel {
    ctx: ComponentContext,
    studio: Entity<StudioState>,
    focus_handle: FocusHandle,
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
    diff_wrap: bool,
    parsed_diff: Option<crate::studio::diff_engine::ParsedUnifiedDiff>,
    diff_scroll_handle: gpui_kit::ScrollHandle,
    diff_current_hunk: usize,
    diff_expanded_unchanged: std::collections::BTreeSet<usize>,
    diff_blame_enabled: bool,
    diff_blame_loading: bool,
    diff_blame_loaded: bool,
    diff_blame_old: std::collections::HashMap<u32, crate::studio::diff_engine::DiffBlameEntry>,
    diff_blame_new: std::collections::HashMap<u32, crate::studio::diff_engine::DiffBlameEntry>,
    diff_target_path: Option<PathBuf>,
    diff_lsp_opened_paths: Vec<PathBuf>,
    diff_bounds: Rc<std::cell::Cell<gpui_kit::Bounds<gpui_kit::Pixels>>>,
    diff_hover_key: Option<(String, String, u32)>,
    diff_hover_epoch: u64,
    diff_hover_popover: Option<DiffHoverPopover>,
    diff_cmd_hovered_row: Option<String>,
    diff_unified_highlights: Vec<DiffHighlightRuns>,
    diff_split_highlights: Vec<(DiffHighlightRuns, DiffHighlightRuns)>,
    diff_highlight_theme_name: SharedString,
    lsp_overlay: Option<EditorLspOverlay>,
    outline_open: bool,
    is_markdown: bool,
    md_mode: MarkdownPreviewMode,
    md_preview_state: MarkdownPreviewState,
    md_preview_scroll_handle: gpui_kit::ScrollHandle,
    buffer_rev: u64,
    last_save_seq: u64,
    last_save_all_seq: u64,
    last_revert_seq: u64,
    last_reload_file_seq: u64,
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

        let (
            project_root,
            lang,
            lsp_manager,
            settings,
            settings_rev,
            editor_cmd_seq,
            save_seq,
            save_all_seq,
            revert_seq,
            reload_file_seq,
        ) = {
            let s = studio.read(cx);
            (
                s.project_root.clone(),
                s.language_for_path(&path),
                s.lsp_manager.clone(),
                s.settings.clone(),
                s.settings_revision,
                s.editor_command_seq,
                s.save_request_seq,
                s.save_all_request_seq,
                s.revert_request_seq,
                s.reload_file_seq,
            )
        };
        let mut lsp_kind = lsp_manager.resolve_language_for_path(&path).map(|(_, k)| k);
        if lsp_kind.is_some() && load_error.is_none() {
            lsp_manager.did_open(&path, initial_content.clone());
        }

        let is_diff = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("diff") || e.eq_ignore_ascii_case("patch"));
        let is_markdown = !is_diff && is_markdown_path(&path);
        let (md_prepared, md_rendered_rev, needs_bg_md) = if is_markdown {
            if initial_content.len() <= DEFAULT_MAX_PREVIEW_BYTES
                && initial_content.lines().count() <= DEFAULT_MAX_PREVIEW_LINES
            {
                (
                    prepare_markdown_preview(
                        &initial_content,
                        DEFAULT_MAX_PREVIEW_BYTES,
                        DEFAULT_MAX_PREVIEW_LINES,
                    ),
                    1,
                    false,
                )
            } else {
                (PreparedMarkdown::default(), 0, true)
            }
        } else {
            (PreparedMarkdown::default(), 0, false)
        };
        let (diff_kinds_rc, diff_hunk_lines, diff_added, diff_removed, parsed_diff) = if is_diff {
            let (k, h, _, _) = analyze_diff_lines(&initial_content);
            let parsed = crate::studio::diff_engine::parse_unified_diff(&initial_content);
            let a = parsed.added;
            let r = parsed.removed;
            (Some(std::rc::Rc::new(k)), h, a, r, Some(parsed))
        } else {
            (None, Vec::new(), 0, 0, None)
        };
        let mut diff_lsp_opened_paths = Vec::new();
        let diff_target_path = if is_diff {
            parsed_diff
                .as_ref()
                .and_then(|pd| pd.files.first())
                .map(|rel| {
                    let cand = project_root.join(rel);
                    std::fs::canonicalize(&cand).unwrap_or(cand)
                })
                .filter(|p| p.is_file())
        } else {
            None
        };
        if is_diff && let Some(ref target) = diff_target_path {
            lsp_kind = lsp_manager.resolve_language_for_path(target).map(|(_, k)| k);
            if lsp_kind.is_some() && let Ok(src) = std::fs::read_to_string(target) {
                lsp_manager.did_open(target, src);
                diff_lsp_opened_paths.push(target.clone());
            }
        }
        let (diff_unified_highlights, diff_split_highlights, diff_highlight_theme_name) =
            if is_diff && let Some(ref pd) = parsed_diff {
                let (u, s) =
                    compute_diff_syntax_highlights(pd, cx.theme().highlight_theme.as_ref(), 5000);
                (u, s, cx.theme().theme_name().clone())
            } else {
                (Vec::new(), Vec::new(), SharedString::default())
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
        cx.observe(&editor_state, |_, _, cx| cx.notify()).detach();

        let st_change = studio.clone();
        let path_change = path.clone();
        let lsp_change_kind = lsp_kind.clone();
        cx.subscribe(&editor_state, move |this, state, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Focus) && !this.is_diff {
                let path_focus = path_change.clone();
                st_change.update(cx, |s, cx| {
                    if s.active_file_path.as_ref() != Some(&path_focus) {
                        s.active_file_path = Some(path_focus);
                        s.notify_chrome(cx);
                    }
                });
                return;
            }
            if matches!(ev, InputEvent::Change) {
                this.buffer_rev += 1;
                st_change.update(cx, |s, _| {
                    s.bump_buffer_rev(&path_change);
                });
                let text = state.read(cx).value().to_string();
                let is_dirty = text != this.saved_content;
                if is_dirty != this.dirty {
                    this.dirty = is_dirty;
                    st_change.update(cx, |s, _| {
                        if is_dirty {
                            s.dirty_files.insert(path_change.clone());
                        } else {
                            s.dirty_files.remove(&path_change);
                        }
                    });
                    let title = if is_dirty {
                        format!("• {}", this.file_name)
                    } else {
                        this.file_name.clone()
                    };
                    this.ctx.set_title(title, cx);
                }
                if lsp_change_kind.is_some() {
                    st_change
                        .read(cx)
                        .lsp_manager
                        .did_change(&path_change, text.clone());
                }
                if this.is_markdown
                    && (this.md_mode != MarkdownPreviewMode::Source || this.outline_open)
                {
                    this.schedule_markdown_refresh(text, this.buffer_rev, 120, cx);
                }
                cx.notify();
            }
        })
        .detach();

        let lsp_manager = studio.read(cx).lsp_manager.clone();
        let initial_mermaid_blocks = if is_markdown && !needs_bg_md {
            extract_mermaid_blocks(&md_prepared.body)
        } else {
            Vec::new()
        };
        cx.on_release(|this: &mut Self, cx| {
            this.clear_mermaid_cache(cx);
        })
        .detach();
        let mut panel = Self {
            ctx,
            studio,
            focus_handle: cx.focus_handle(),
            lsp_manager,
            path,
            file_name,
            lang,
            lsp_kind,
            editor_state,
            saved_content: initial_content.clone(),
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
            diff_wrap: true,
            parsed_diff,
            diff_scroll_handle: gpui_kit::ScrollHandle::new(),
            diff_current_hunk: 0,
            diff_expanded_unchanged: std::collections::BTreeSet::new(),
            diff_blame_enabled: false,
            diff_blame_loading: false,
            diff_blame_loaded: false,
            diff_blame_old: std::collections::HashMap::new(),
            diff_blame_new: std::collections::HashMap::new(),
            diff_target_path,
            diff_lsp_opened_paths,
            diff_bounds: Rc::new(std::cell::Cell::new(gpui_kit::Bounds::default())),
            diff_hover_key: None,
            diff_hover_epoch: 0,
            diff_hover_popover: None,
            diff_cmd_hovered_row: None,
            diff_unified_highlights,
            diff_split_highlights,
            diff_highlight_theme_name,
            lsp_overlay: None,
            outline_open: false,
            is_markdown,
            md_mode: MarkdownPreviewMode::Source,
            md_preview_state: MarkdownPreviewState {
                prepared: md_prepared,
                rendered_rev: md_rendered_rev,
                pending_epoch: 0,
                frontmatter_collapsed: false,
                last_source_scroll_y: 0.0,
                link_notice: None,
                mermaid_blocks: initial_mermaid_blocks,
                mermaid_cache: HashMap::new(),
                mermaid_lru: VecDeque::new(),
                mermaid_in_flight: HashSet::new(),
                mermaid_viewports: HashMap::new(),
                mermaid_source_visible: HashSet::new(),
                mermaid_copied_hash: None,
                mermaid_lightbox: None,
            },
            md_preview_scroll_handle: gpui_kit::ScrollHandle::new(),
            buffer_rev: 1,
            last_save_seq: save_seq,
            last_save_all_seq: save_all_seq,
            last_revert_seq: revert_seq,
            last_reload_file_seq: reload_file_seq,
            last_bp_rev: 0,
            synced_settings_rev: settings_rev,
            last_editor_cmd_seq: editor_cmd_seq,
        };
        if needs_bg_md {
            panel.schedule_markdown_refresh(initial_content, 1, 0, cx);
        }
        panel
    }
}

impl Drop for FileEditorPanel {
    fn drop(&mut self) {
        if !self.is_diff && self.lsp_kind.is_some() {
            self.lsp_manager.did_close(&self.path);
        }
        for p in &self.diff_lsp_opened_paths {
            self.lsp_manager.did_close(p);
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
            save_all_seq,
            revert_seq,
            reload_file_seq,
            reload_file_path,
            bp_rev,
            active_file,
            file_diags,
            settings,
            settings_rev,
            editor_cmd_seq,
            pending_editor_cmd,
        ) = {
            let s = self.studio.read(cx);
            let diags = if self.is_diff {
                self.diff_target_path
                    .as_ref()
                    .map(|p| self.lsp_manager.diagnostics_for(p))
                    .unwrap_or_default()
            } else {
                s.lsp_diagnostics.get(&self.path).cloned().unwrap_or_default()
            };
            (
                s.project_root.clone(),
                s.lsp_diagnostics_rev,
                s.pending_navigation.clone(),
                s.save_request_seq,
                s.save_all_request_seq,
                s.revert_request_seq,
                s.reload_file_seq,
                s.reload_file_path.clone(),
                s.debug_breakpoints_rev,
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
                match cmd {
                    EditorCommand::ToggleMarkdownPreview => {
                        if self.is_markdown {
                            let next = if self.md_mode == MarkdownPreviewMode::Preview {
                                MarkdownPreviewMode::Source
                            } else {
                                MarkdownPreviewMode::Preview
                            };
                            self.set_markdown_mode(next, cx);
                        }
                    }
                    EditorCommand::ToggleMarkdownSplitPreview => {
                        if self.is_markdown {
                            let next = if self.md_mode == MarkdownPreviewMode::Split {
                                MarkdownPreviewMode::Source
                            } else {
                                MarkdownPreviewMode::Split
                            };
                            self.set_markdown_mode(next, cx);
                        }
                    }
                    EditorCommand::GoToLine => self.trigger_go_to_line(window, cx),
                    EditorCommand::ToggleLineComment => self.toggle_line_comment(window, cx),
                    EditorCommand::Duplicate => self.duplicate_line_or_selection(window, cx),
                    EditorCommand::FormatDocument => self.format_active_document(window, cx),
                    EditorCommand::GoToDefinition => self.trigger_go_to_definition(window, cx),
                    EditorCommand::FindReferences => self.trigger_references(&file_diags, cx),
                    EditorCommand::RenameSymbol => self.trigger_rename(window, cx),
                    EditorCommand::ShowCodeActions => self.trigger_code_actions(&file_diags, cx),
                    EditorCommand::ToggleOutline => {
                        self.outline_open = !self.outline_open;
                        cx.notify();
                    }
                    _ => {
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
                            EditorCommand::ToggleSoftWrap
                            | EditorCommand::ToggleMarkdownPreview
                            | EditorCommand::ToggleMarkdownSplitPreview
                            | EditorCommand::GoToLine
                            | EditorCommand::ToggleLineComment
                            | EditorCommand::Duplicate
                            | EditorCommand::FormatDocument
                            | EditorCommand::GoToDefinition
                            | EditorCommand::FindReferences
                            | EditorCommand::RenameSymbol
                            | EditorCommand::ShowCodeActions
                            | EditorCommand::ToggleOutline => {}
                        });
                    }
                }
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
            if self.is_target_editor(window, cx, &active_file) && !self.is_diff {
                self.save_file(cx);
            }
        }

        if save_all_seq != self.last_save_all_seq {
            self.last_save_all_seq = save_all_seq;
            if self.dirty && !self.is_diff {
                self.save_file(cx);
            }
        }

        if revert_seq != self.last_revert_seq {
            self.last_revert_seq = revert_seq;
            if self.is_target_editor(window, cx, &active_file) && !self.is_diff {
                self.revert_from_disk(window, cx);
            }
        }

        if reload_file_seq != self.last_reload_file_seq {
            self.last_reload_file_seq = reload_file_seq;
            if reload_file_path.as_ref() == Some(&self.path) && !self.is_diff {
                self.reload_from_disk_quiet(window, cx);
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

        let (cursor_pos, _line_count) = {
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

        let scale_factor = window.scale_factor();
        let scale_factor_x100 = (scale_factor.clamp(1.0, 3.0) * 100.0).round() as u16;
        if self.is_markdown && self.md_mode != MarkdownPreviewMode::Source {
            let cli_fallback = if settings.mermaid_use_cli_fallback {
                settings
                    .mermaid_cli_path
                    .clone()
                    .or_else(|| Some("mmdc".to_string()))
            } else {
                None
            };
            self.ensure_mermaid_renders(&theme, scale_factor, cli_fallback, cx);
            self.ensure_mermaid_viewport_tiles(&theme, scale_factor, cx);
        }

        let mut root = div()
            .id(SharedString::from(format!("tul-studio-file-editor-{}", self.file_name)))
            .test_support()
            .track_focus(&self.focus_handle)
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.bg_editor)
            .text_color(theme.text_primary)
            .on_action(cx.listener(|this, _: &crate::studio::commands::SaveActiveFile, _, cx| {
                if !this.is_diff {
                    this.save_file(cx);
                }
            }))
            .capture_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                if ev.keystroke.key == "escape" {
                    let dismissed = if this.md_preview_state.mermaid_lightbox.is_some() {
                        this.close_mermaid_lightbox(cx);
                        true
                    } else if this.lsp_overlay.is_some() {
                        this.lsp_overlay = None;
                        true
                    } else if this.diff_hover_popover.is_some() || this.diff_hover_key.is_some() {
                        this.diff_hover_popover = None;
                        this.diff_hover_key = None;
                        true
                    } else {
                        false
                    };
                    if dismissed {
                        cx.stop_propagation();
                        cx.notify();
                    }
                }
            }))
            .child(
                panel_toolbar(&theme)
                    .min_w_0()
                    .w_full()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .min_w_0()
                                    .max_w_full()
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
                        let target_for_open = self.diff_target_path.clone();
                        div()
                            .min_w_0()
                            .max_w_full()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap(px(4.0))
                            .when_some(target_for_open, |d, target_path| {
                                d.child(
                                    Button::new("diff-open-file-btn")
                                        .ghost()
                                        .xsmall()
                                        .label("Open File")
                                        .tooltip("Open source file in editor")
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.studio.update(cx, |s, cx| {
                                                s.open_file_in_workspace(
                                                    target_path.clone(),
                                                    None,
                                                    cx,
                                                );
                                            });
                                        })),
                                )
                            })
                            .child(
                                Button::new("diff-mode-unified-btn")
                                    .xsmall()
                                    .when(!split_mode, |b| b.primary())
                                    .when(split_mode, |b| b.ghost())
                                    .label("Unified")
                                    .tooltip("View unified diff")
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
                                                let vis_row = this.diff_visual_row_for_index(pd, row_idx);
                                                this.diff_scroll_handle.set_offset(gpui_kit::point(
                                                    px(0.0),
                                                    px(-(vis_row as f32 * 20.0)),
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
                                                let vis_row = this.diff_visual_row_for_index(pd, row_idx);
                                                this.diff_scroll_handle.set_offset(gpui_kit::point(
                                                    px(0.0),
                                                    px(-(vis_row as f32 * 20.0)),
                                                ));
                                                cx.notify();
                                            }
                                        }
                                    })),
                            )
                            .when(
                                self.parsed_diff
                                    .as_ref()
                                    .is_some_and(|pd| !pd.unchanged_regions.is_empty()),
                                |d| {
                                    let total_regions = self
                                        .parsed_diff
                                        .as_ref()
                                        .map(|pd| pd.unchanged_regions.len())
                                        .unwrap_or(0);
                                    let all_expanded =
                                        self.diff_expanded_unchanged.len() >= total_regions;
                                    d.child(
                                        Button::new("diff-toggle-unchanged-btn")
                                            .when(all_expanded, |b| b.primary())
                                            .when(!all_expanded, |b| b.ghost())
                                            .xsmall()
                                            .label(if all_expanded {
                                                "Hide Unchanged"
                                            } else {
                                                "Show Unchanged"
                                            })
                                            .tooltip(if all_expanded {
                                                "Collapse all unchanged lines"
                                            } else {
                                                "Expand all unchanged lines"
                                            })
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if all_expanded {
                                                    this.diff_expanded_unchanged.clear();
                                                } else {
                                                    this.diff_expanded_unchanged
                                                        .extend(0..total_regions);
                                                }
                                                cx.notify();
                                            })),
                                    )
                                },
                            )
                            .when(self.diff_target_path.is_some(), |d| {
                                let blame_on = self.diff_blame_enabled;
                                d.child(
                                    Button::new("diff-toggle-blame-btn")
                                        .when(blame_on, |b| b.primary())
                                        .when(!blame_on, |b| b.ghost())
                                        .xsmall()
                                        .label(if self.diff_blame_loading {
                                            "Blame…"
                                        } else {
                                            "Blame"
                                        })
                                        .tooltip(if blame_on {
                                            "Hide Git Blame annotations"
                                        } else {
                                            "Show Git Blame annotations"
                                        })
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.toggle_diff_blame(cx);
                                        })),
                                )
                            })
                            .child(
                                Button::new("diff-toggle-wrap-btn")
                                    .when(self.diff_wrap, |b| b.primary())
                                    .when(!self.diff_wrap, |b| b.ghost())
                                    .xsmall()
                                    .label("Wrap")
                                    .tooltip(if self.diff_wrap {
                                        "Disable line wrapping in diff viewer"
                                    } else {
                                        "Enable line wrapping in diff viewer"
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.diff_wrap = !this.diff_wrap;
                                        cx.notify();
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
                                    .tooltip("Find in Active File (⌘F)")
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
                            .when(self.is_markdown, |d| {
                                let mode = self.md_mode;
                                d.child(
                                    div()
                                        .flex_none()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(2.0))
                                        .px(px(2.0))
                                        .py(px(1.0))
                                        .rounded(px(5.0))
                                        .bg(theme.bg_panel)
                                        .border_1()
                                        .border_color(theme.border)
                                        .child(
                                            Button::new("md-mode-source-btn")
                                                .xsmall()
                                                .min_w(px(22.0))
                                                .when(mode == MarkdownPreviewMode::Source, |b| b.primary())
                                                .when(mode != MarkdownPreviewMode::Source, |b| b.ghost())
                                                .label("Source")
                                                .tooltip("Markdown Source")
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.set_markdown_mode(
                                                        MarkdownPreviewMode::Source,
                                                        cx,
                                                    );
                                                })),
                                        )
                                        .child(
                                            Button::new("md-mode-split-btn")
                                                .xsmall()
                                                .min_w(px(22.0))
                                                .when(mode == MarkdownPreviewMode::Split, |b| b.primary())
                                                .when(mode != MarkdownPreviewMode::Split, |b| b.ghost())
                                                .label("Split")
                                                .tooltip("Markdown Split Preview")
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.set_markdown_mode(
                                                        MarkdownPreviewMode::Split,
                                                        cx,
                                                    );
                                                })),
                                        )
                                        .child(
                                            Button::new("md-mode-preview-btn")
                                                .xsmall()
                                                .min_w(px(22.0))
                                                .when(mode == MarkdownPreviewMode::Preview, |b| b.primary())
                                                .when(mode != MarkdownPreviewMode::Preview, |b| b.ghost())
                                                .label("Preview")
                                                .tooltip("Markdown Preview (Cmd+Shift+V)")
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.set_markdown_mode(
                                                        MarkdownPreviewMode::Preview,
                                                        cx,
                                                    );
                                                })),
                                        ),
                                )
                            })
                            .child(
                                Button::new("file-editor-outline-btn")
                                    .xsmall()
                                    .when(self.outline_open, |b| b.primary())
                                    .when(!self.outline_open, |b| b.ghost())
                                    .label("Outline")
                                    .tooltip("Toggle Document Symbol Outline")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.outline_open = !this.outline_open;
                                        if this.outline_open
                                            && this.is_markdown
                                            && this.md_preview_state.rendered_rev != this.buffer_rev
                                        {
                                            let text = this.editor_state.read(cx).value().to_string();
                                            this.schedule_markdown_refresh(
                                                text,
                                                this.buffer_rev,
                                                0,
                                                cx,
                                            );
                                        }
                                        cx.notify();
                                    })),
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
                    .text_color(theme.danger)
                    .text_size(px(11.5))
                    .child(err.clone()),
            );
        }

        let tab_spaces = format!(
            "{}: {}",
            if settings.hard_tabs { "Tabs" } else { "Spaces" },
            settings.effective_tab_size(&self.lang)
        );
        let editor_font_size = settings.clamped_font_size();
        let ed_status_summary = format!(
            "Ln {}, Col {} · {} · {} · {} err · {} warn",
            cursor_pos.line + 1,
            cursor_pos.character + 1,
            tab_spaces,
            if self.soft_wrap { "Wrap" } else { "No Wrap" },
            err_count,
            warn_count,
        );
        if let Ok(mut g) = self.studio.read(cx).active_editor_status.lock() {
            *g = Some(ed_status_summary);
        }
        if self.studio.read(cx).active_file_path.as_ref() == Some(&self.path) {
            let selection_snippet = if tul_plugin_abi::is_secret_path(&self.path.to_string_lossy()) {
                None
            } else {
                let ed = self.editor_state.read(cx);
                let sel = ed.selected_range();
                if sel.start == sel.end {
                    None
                } else {
                    let full = ed.value().to_string();
                    let lo = sel.start.min(sel.end).min(full.len());
                    let hi = sel.start.max(sel.end).min(full.len());
                    let mut start = lo;
                    while start > 0 && !full.is_char_boundary(start) {
                        start -= 1;
                    }
                    let mut end = hi;
                    while end < full.len() && !full.is_char_boundary(end) {
                        end += 1;
                    }
                    let raw = &full[start..end];
                    if raw.is_empty() {
                        None
                    } else {
                        let max_bytes = 1200usize;
                        let max_lines = 25usize;
                        let mut truncated = false;
                        let mut byte_end = raw.len();
                        if byte_end > max_bytes {
                            byte_end = max_bytes;
                            while byte_end > 0 && !raw.is_char_boundary(byte_end) {
                                byte_end -= 1;
                            }
                            truncated = true;
                        }
                        let sliced = &raw[..byte_end];
                        let mut lines = sliced.lines();
                        let mut kept = Vec::new();
                        for _ in 0..max_lines {
                            if let Some(l) = lines.next() {
                                kept.push(l);
                            } else {
                                break;
                            }
                        }
                        if lines.next().is_some() {
                            truncated = true;
                        }
                        let mut out = kept.join("\n");
                        if truncated {
                            out.push_str("\n... [truncated]");
                        }
                        Some(out)
                    }
                }
            };
            if let Ok(mut g) = self.studio.read(cx).active_editor_context.try_lock() {
                g.file_path = Some(self.path.clone());
                g.cursor_line = Some(cursor_pos.line + 1);
                g.cursor_col = Some(cursor_pos.character + 1);
                g.selection_snippet = selection_snippet;
            }
        }

        let mut diag_by_line: std::collections::HashMap<u32, (lsp_types::DiagnosticSeverity, String)> =
            std::collections::HashMap::new();
        if self.is_diff {
            for d in &file_diags {
                let ln = d.range.start.line + 1;
                let sev = d
                    .severity
                    .unwrap_or(lsp_types::DiagnosticSeverity::INFORMATION);
                diag_by_line
                    .entry(ln)
                    .and_modify(|(cur_sev, cur_msg)| {
                        if sev < *cur_sev {
                            *cur_sev = sev;
                            *cur_msg = d.message.clone();
                        }
                    })
                    .or_insert_with(|| (sev, d.message.clone()));
            }
        }
        let diff_char_w = if self.is_diff {
            measure_mono_char_width(window, &theme.mono_font_family, editor_font_size)
        } else {
            8.0
        };
        let diff_bounds_now = self.diff_bounds.get();
        let diff_bounds_cell = self.diff_bounds.clone();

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
                    self.render_diff_body(
                        &theme,
                        editor_font_size,
                        diff_char_w,
                        diff_bounds_now,
                        diff_bounds_cell,
                        &diag_by_line,
                        cx,
                    )
                } else {
                    let decs = self.studio.read(cx).editor_decorations_for(&self.path);
                    let mut inline_notes = Vec::new();
                    let mut virtual_blocks = Vec::new();
                    let mut blame_by_line: std::collections::HashMap<u32, String> =
                        std::collections::HashMap::new();
                    for d in decs {
                        match d {
                            tul_plugin_abi::EditorDecoration::InlineText { line, text, tone } => {
                                if tone == "muted" {
                                    let author = text
                                        .split(" · ")
                                        .next()
                                        .unwrap_or(&text)
                                        .trim();
                                    let short: String = author.chars().take(14).collect();
                                    if !short.is_empty() {
                                        blame_by_line.entry(line).or_insert(short);
                                    }
                                }
                                if line == caret_line1 {
                                    inline_notes.push(text);
                                }
                            }
                            tul_plugin_abi::EditorDecoration::VirtualBlock {
                                after_line,
                                title,
                                ..
                            } if virtual_blocks.len() < 3 => {
                                virtual_blocks.push(if title.is_empty() {
                                    format!("Line {after_line}")
                                } else {
                                    title
                                });
                            }
                            _ => {}
                        }
                    }
                    let diags_ctx = file_diags.clone();
                    let diags_ctx_blame = file_diags.clone();
                    let editor_row = if blame_by_line.is_empty() {
                        div()
                            .flex_1()
                            .w_full()
                            .min_h_0()
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |this, ev: &gpui_kit::MouseDownEvent, _, cx| {
                                    this.open_code_context_menu(ev.position, &diags_ctx, cx);
                                    cx.stop_propagation();
                                }),
                            )
                            .child(
                                Editor::new(&self.editor_state)
                                    .h_full()
                                    .bordered(false)
                                    .text_size(px(editor_font_size)),
                            )
                            .into_any_element()
                    } else {
                        let (scroll_y, line_h, total_lines) = {
                            let ed = self.editor_state.read(cx);
                            (
                                f32::from(ed.scroll_offset().y),
                                ed.line_height()
                                    .map(f32::from)
                                    .unwrap_or(editor_font_size * 1.5),
                                ed.text().lines_len(),
                            )
                        };
                        let first_row = ((-scroll_y) / line_h).floor().max(0.0) as usize;
                        let sub_y = scroll_y + (first_row as f32 * line_h) + 4.0;
                        let end_row = (first_row + 80).min(total_lines);
                        let mut blame_col = div()
                            .flex()
                            .flex_col()
                            .mt(px(sub_y))
                            .font_family(theme.mono_font_family.clone())
                            .text_size(px((editor_font_size - 1.5).max(10.0)));
                        for row in first_row..end_row {
                            let is_cur = row == cursor_pos.line as usize;
                            let label = blame_by_line
                                .get(&(row as u32 + 1))
                                .cloned()
                                .unwrap_or_default();
                            blame_col = blame_col.child(
                                div()
                                    .flex_none()
                                    .h(px(line_h))
                                    .px(px(6.0))
                                    .flex()
                                    .items_center()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .truncate()
                                    .text_color(if is_cur {
                                        theme.text_primary
                                    } else {
                                        theme.text_secondary
                                    })
                                    .child(label),
                            );
                        }
                        div()
                            .flex_1()
                            .w_full()
                            .min_h_0()
                            .overflow_hidden()
                            .flex()
                            .flex_row()
                            .child(
                                div()
                                    .flex_none()
                                    .w(px(116.0))
                                    .h_full()
                                    .overflow_hidden()
                                    .bg(theme.bg_panel)
                                    .border_r_1()
                                    .border_color(theme.border)
                                    .child(blame_col),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .h_full()
                                    .on_mouse_down(
                                        MouseButton::Right,
                                        cx.listener(move |this, ev: &gpui_kit::MouseDownEvent, _, cx| {
                                            this.open_code_context_menu(
                                                ev.position,
                                                &diags_ctx_blame,
                                                cx,
                                            );
                                            cx.stop_propagation();
                                        }),
                                    )
                                    .child(
                                        Editor::new(&self.editor_state)
                                            .h_full()
                                            .bordered(false)
                                            .text_size(px(editor_font_size)),
                                    ),
                            )
                            .into_any_element()
                    };
                    let main_content = if self.is_markdown {
                        match self.md_mode {
                            MarkdownPreviewMode::Source => editor_row,
                            MarkdownPreviewMode::Preview => self.render_markdown_preview(
                                &theme,
                                &project_root,
                                scale_factor_x100,
                                cx,
                            ),
                            MarkdownPreviewMode::Split => {
                                let (src_scroll_y, line_h, total_lines) = {
                                    let ed = self.editor_state.read(cx);
                                    (
                                        f32::from(ed.scroll_offset().y),
                                        ed.line_height()
                                            .map(f32::from)
                                            .unwrap_or(editor_font_size * 1.5),
                                        ed.text().lines_len(),
                                    )
                                };
                                if (src_scroll_y - self.md_preview_state.last_source_scroll_y).abs()
                                    > 1.0
                                {
                                    self.md_preview_state.last_source_scroll_y = src_scroll_y;
                                    let max_src =
                                        ((total_lines as f32) * line_h - 300.0).max(1.0);
                                    let ratio = ((-src_scroll_y) / max_src).clamp(0.0, 1.0);
                                    let max_preview_y =
                                        f32::from(self.md_preview_scroll_handle.max_offset().y);
                                    if max_preview_y > 0.0 {
                                        self.md_preview_scroll_handle.set_offset(gpui_kit::point(
                                            px(0.0),
                                            px(-(ratio * max_preview_y)),
                                        ));
                                    }
                                }
                                let preview_pane = self.render_markdown_preview(
                                    &theme,
                                    &project_root,
                                    scale_factor_x100,
                                    cx,
                                );
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .min_h_0()
                                    .overflow_hidden()
                                    .flex()
                                    .flex_row()
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .min_h_0()
                                            .h_full()
                                            .overflow_hidden()
                                            .flex()
                                            .flex_col()
                                            .child(editor_row),
                                    )
                                    .child(div().flex_none().w(px(1.0)).h_full().bg(theme.border))
                                    .child(preview_pane)
                                    .into_any_element()
                            }
                        }
                    } else {
                        editor_row
                    };
                    let mut ed_col = div()
                        .flex_1()
                        .w_full()
                        .min_h_0()
                        .flex()
                        .flex_col()
                        .child(if self.outline_open {
                            let mut outline_list = div()
                                .id("file-editor-outline-scroll")
                                .flex_1()
                                .w_full()
                                .min_h_0()
                                .overflow_y_scroll()
                                .overflow_x_hidden()
                                .p(px(6.0))
                                .flex()
                                .flex_col()
                                .gap(px(2.0));
                            let outline_count = if self.is_markdown {
                                let headings = if self.md_preview_state.rendered_rev == self.buffer_rev
                                {
                                    self.md_preview_state.prepared.headings.clone()
                                } else {
                                    let text = self.editor_state.read(cx).text().to_string();
                                    if text.len() <= DEFAULT_MAX_PREVIEW_BYTES {
                                        extract_markdown_headings(&text)
                                    } else {
                                        self.md_preview_state.prepared.headings.clone()
                                    }
                                };
                                let active_idx = headings
                                    .iter()
                                    .rposition(|h| h.line <= caret_line1);
                                for (i, h) in headings.iter().enumerate() {
                                    let is_cur = active_idx == Some(i);
                                    let target_line1 = h.line;
                                    let indent = 6.0 + (h.level.saturating_sub(1) as f32) * 10.0;
                                    outline_list = outline_list.child(
                                        div()
                                            .id(SharedString::from(format!(
                                                "outline-md-heading-{i}"
                                            )))
                                            .test_support()
                                            .flex_none()
                                            .w_full()
                                            .pl(px(indent))
                                            .pr(px(6.0))
                                            .py(px(3.0))
                                            .rounded(px(4.0))
                                            .cursor_pointer()
                                            .when(is_cur, |d| d.bg(theme.bg_tab_active))
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.scroll_to_markdown_line(
                                                    target_line1,
                                                    window,
                                                    cx,
                                                );
                                            }))
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .justify_between()
                                            .gap(px(4.0))
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .flex()
                                                    .flex_row()
                                                    .items_center()
                                                    .gap(px(4.0))
                                                    .child(
                                                        div()
                                                            .flex_none()
                                                            .text_size(px(10.0))
                                                            .text_color(theme.accent)
                                                            .child(format!("H{}", h.level)),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex_1()
                                                            .min_w_0()
                                                            .text_size(px(11.5))
                                                            .text_color(theme.text_primary)
                                                            .truncate()
                                                            .child(h.title.clone()),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .flex_none()
                                                    .text_size(px(10.0))
                                                    .text_color(theme.text_secondary)
                                                    .child(format!(":{}", h.line)),
                                            ),
                                    );
                                }
                                headings.len()
                            } else {
                                let ext = self
                                    .path
                                    .extension()
                                    .and_then(|e| e.to_str())
                                    .unwrap_or("");
                                let text = self.editor_state.read(cx).text().to_string();
                                let syms =
                                    crate::studio::search::extract_symbols_from_str(0, ext, &text);
                                let active_idx = syms
                                    .iter()
                                    .rposition(|s| s.line <= caret_line1);
                                for (i, sym) in syms.iter().enumerate() {
                                    let is_cur = active_idx == Some(i);
                                    let target_line0 = sym.line.saturating_sub(1);
                                    outline_list = outline_list.child(
                                        div()
                                            .id(SharedString::from(format!("outline-sym-{i}")))
                                            .flex_none()
                                            .w_full()
                                            .px(px(6.0))
                                            .py(px(3.0))
                                            .rounded(px(4.0))
                                            .cursor_pointer()
                                            .when(is_cur, |d| d.bg(theme.bg_tab_active))
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.editor_state.update(cx, |ed, cx| {
                                                    let pos = Position::new(target_line0, 0);
                                                    ed.unfold_at(pos, cx);
                                                    ed.set_cursor_position(pos, window, cx);
                                                    ed.focus(window, cx);
                                                });
                                            }))
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .justify_between()
                                            .gap(px(4.0))
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .flex()
                                                    .flex_row()
                                                    .items_center()
                                                    .gap(px(4.0))
                                                    .child(
                                                        div()
                                                            .flex_none()
                                                            .text_size(px(10.0))
                                                            .text_color(theme.accent)
                                                            .child(sym.kind.badge()),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex_1()
                                                            .min_w_0()
                                                            .text_size(px(11.5))
                                                            .text_color(theme.text_primary)
                                                            .truncate()
                                                            .child(sym.name.clone()),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .flex_none()
                                                    .text_size(px(10.0))
                                                    .text_color(theme.text_secondary)
                                                    .child(format!(":{}", sym.line)),
                                            ),
                                    );
                                }
                                syms.len()
                            };
                            div()
                                .flex_1()
                                .w_full()
                                .min_h_0()
                                .overflow_hidden()
                                .flex()
                                .flex_row()
                                .child(main_content)
                                .child(
                                    div()
                                        .flex_none()
                                        .w(px(220.0))
                                        .h_full()
                                        .bg(theme.bg_panel)
                                        .border_l_1()
                                        .border_color(theme.border)
                                        .flex()
                                        .flex_col()
                                        .overflow_hidden()
                                        .child(
                                            div()
                                                .flex_none()
                                                .px(px(8.0))
                                                .py(px(4.0))
                                                .border_b_1()
                                                .border_color(theme.border)
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .justify_between()
                                                .child(
                                                    div()
                                                        .text_size(px(11.0))
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(theme.text_secondary)
                                                        .child(format!("Outline ({outline_count})")),
                                                )
                                                .child(
                                                    Button::new("file-editor-outline-close")
                                                        .ghost()
                                                        .xsmall()
                                                        .label("×")
                                                        .tooltip("Close Document Outline")
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.outline_open = false;
                                                            cx.notify();
                                                        })),
                                                ),
                                        )
                                        .child(outline_list),
                                )
                                .into_any_element()
                        } else {
                            main_content
                        });

                    if !inline_notes.is_empty() || !virtual_blocks.is_empty() {
                        let mut strip = div()
                            .flex_none()
                            .w_full()
                            .bg(theme.bg_panel)
                            .border_t_1()
                            .border_color(theme.border)
                            .px(px(10.0))
                            .py(px(4.0))
                            .flex()
                            .flex_col()
                            .gap(px(4.0));
                        if !inline_notes.is_empty() {
                            strip = strip.child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(theme.text_secondary)
                                    .child(inline_notes.join(" · ")),
                            );
                        }
                        for title in virtual_blocks {
                            strip = strip.child(
                                div()
                                    .px(px(8.0))
                                    .py(px(3.0))
                                    .rounded(px(4.0))
                                    .bg(theme.bg_tab)
                                    .border_1()
                                    .border_color(theme.border)
                                    .text_size(px(11.0))
                                    .text_color(theme.text_primary)
                                    .child(title),
                            );
                        }
                        ed_col = ed_col.child(strip);
                    }


                    if let Some(ref overlay) = self.lsp_overlay {
                        ed_col = ed_col.child(self.render_lsp_overlay(overlay, &theme, cx));
                    }

                    ed_col.into_any_element()
                }),
        )
        .when_some(self.md_preview_state.mermaid_lightbox.clone(), |d, lb| {
            d.child(self.render_mermaid_lightbox(lb, &theme, cx))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::studio::diff_engine::parse_unified_diff;
    use gpui_kit::component::highlighter::HighlightTheme;

    #[test]
    fn compute_diff_syntax_highlights_produces_colored_tokens() {
        let raw = "diff --git a/demo.rs b/demo.rs\n--- a/demo.rs\n+++ b/demo.rs\n@@ -1,2 +1,2 @@\n fn main() {\n-    let old_val = 1;\n+    let new_val = \"hello\";\n }\n";
        let pd = parse_unified_diff(raw);
        let theme = HighlightTheme::default_dark();
        let (unified, split) = compute_diff_syntax_highlights(&pd, theme.as_ref(), 100);
        assert!(unified.iter().any(|runs| runs.iter().any(|(_, s)| s.color.is_some())));
        assert!(split.iter().any(|(l, r)| {
            l.iter().any(|(_, s)| s.color.is_some()) || r.iter().any(|(_, s)| s.color.is_some())
        }));
    }
}
