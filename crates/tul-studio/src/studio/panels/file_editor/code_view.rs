use super::*;

pub(super) fn read_file_string(path: &std::path::Path) -> Option<String> {
    std::fs::read_to_string(path).ok()
}

pub(super) fn write_atomic_file(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    let tmp_name = format!(
        "{}.tul-tmp.{}",
        path.file_name().and_then(|n| n.to_str()).unwrap_or("file"),
        std::process::id()
    );
    let tmp_path = path.with_file_name(tmp_name);
    let res = std::fs::write(&tmp_path, text).and_then(|_| std::fs::rename(&tmp_path, path));
    if res.is_err() {
        let _ = std::fs::remove_file(&tmp_path);
    }
    res
}

pub(super) fn apply_edit_and_reload(
    edit: &lsp_types::WorkspaceEdit,
    current_path: &std::path::Path,
) -> Option<String> {
    let mod_paths = apply_workspace_edit(edit).ok()?;
    if mod_paths.iter().any(|p| p == current_path) {
        std::fs::read_to_string(current_path).ok()
    } else {
        None
    }
}


pub(super) struct DebugLineDecorations {
    pub(super) studio: Entity<StudioState>,
    pub(super) path: PathBuf,
    pub(super) diff_kinds: Option<std::rc::Rc<Vec<DiffLineKind>>>,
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

pub(super) fn lsp_pos_to_byte_offset(text: &str, pos: lsp_types::Position) -> usize {
    let mut cur_line = 0u32;
    let mut line_start = 0usize;
    for (idx, ch) in text.char_indices() {
        if cur_line == pos.line {
            break;
        }
        if ch == '\n' {
            cur_line += 1;
            line_start = idx + 1;
        }
    }
    if cur_line < pos.line {
        return text.len();
    }
    let mut utf16 = 0u32;
    for (rel_idx, ch) in text[line_start..].char_indices() {
        if ch == '\n' || utf16 >= pos.character {
            return line_start + rel_idx;
        }
        utf16 += ch.len_utf16() as u32;
    }
    text.len()
}

pub(super) fn apply_text_edits_to_string(
    mut content: String,
    mut edits: Vec<lsp_types::TextEdit>,
) -> String {
    edits.sort_by(|a, b| {
        b.range
            .start
            .line
            .cmp(&a.range.start.line)
            .then_with(|| b.range.start.character.cmp(&a.range.start.character))
    });
    for te in edits {
        let start = lsp_pos_to_byte_offset(&content, te.range.start);
        let end = lsp_pos_to_byte_offset(&content, te.range.end).max(start);
        if end <= content.len() {
            content.replace_range(start..end, &te.new_text);
        }
    }
    content
}

pub(super) fn apply_workspace_edit(edit: &lsp_types::WorkspaceEdit) -> anyhow::Result<Vec<PathBuf>> {
    let mut by_path: std::collections::HashMap<PathBuf, Vec<lsp_types::TextEdit>> =
        std::collections::HashMap::new();
    if let Some(ref changes) = edit.changes {
        for (uri, edits) in changes {
            if let Some(p) = crate::studio::lsp::uri_to_path(uri) {
                by_path.entry(p).or_default().extend(edits.iter().cloned());
            }
        }
    }
    if let Some(lsp_types::DocumentChanges::Edits(doc_edits)) = edit.document_changes.as_ref() {
        for de in doc_edits {
            if let Some(p) = crate::studio::lsp::uri_to_path(&de.text_document.uri) {
                for one in &de.edits {
                    if let lsp_types::OneOf::Left(te) = one {
                        by_path.entry(p.clone()).or_default().push(te.clone());
                    }
                }
            }
        }
    }
    let mut modified = Vec::new();
    for (path, edits) in by_path {
        let Ok(content) = std::fs::read_to_string(&path) else {
            continue;
        };
        let next = apply_text_edits_to_string(content, edits);
        std::fs::write(&path, next)?;
        modified.push(path);
    }
    Ok(modified)
}

impl FileEditorPanel {
    pub(super) fn is_target_editor(&self, window: &Window, cx: &App, active_file: &Option<PathBuf>) -> bool {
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

    pub(super) fn save_file(&mut self, cx: &mut Context<Self>) {
        let text = self.editor_state.read(cx).value().to_string();
        let path = self.path.clone();
        cx.spawn(async move |weak, cx| {
            let write_res = cx
                .background_executor()
                .spawn(async move { write_atomic_file(&path, &text).map(|()| text) })
                .await;
            let _ = weak.update(cx, |this, cx| {
                match write_res {
                    Ok(saved_text) => {
                        this.saved_content = saved_text.clone();
                        this.dirty = false;
                        this.load_error = None;
                        this.ctx.set_title(this.file_name.clone(), cx);
                        if this.lsp_kind.is_some() {
                            this.lsp_manager.did_save(&this.path, saved_text);
                        }
                        let saved_path = this.path.clone();
                        this.studio.update(cx, |s, _| {
                            s.dirty_files.remove(&saved_path);
                        });
                        let idx = this.studio.read(cx).search_index.clone();
                        cx.background_executor()
                            .spawn(async move { idx.reindex_file(&saved_path) })
                            .detach();
                    }
                    Err(e) => {
                        this.load_error = Some(format!("Save failed: {e}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn trigger_code_actions(
        &mut self,
        diags: &[lsp_types::Diagnostic],
        cx: &mut Context<Self>,
    ) {
        let cursor_pos = self.editor_state.read(cx).cursor_position();
        self.lsp_overlay = Some(EditorLspOverlay::Loading("Loading code actions…".into()));
        cx.notify();
        let lsp = self.lsp_manager.clone();
        let path = self.path.clone();
        let diags = diags.to_vec();
        let range = lsp_types::Range::new(
            lsp_types::Position::new(cursor_pos.line, cursor_pos.character),
            lsp_types::Position::new(cursor_pos.line, cursor_pos.character),
        );
        cx.spawn(async move |weak, cx| {
            let actions = cx
                .background_executor()
                .spawn(async move {
                    lsp.code_actions(&path, range, diags)
                        .unwrap_or_default()
                        .into_iter()
                        .filter_map(|ca| match ca {
                            lsp_types::CodeActionOrCommand::CodeAction(a) => {
                                a.edit.map(|e| (a.title, e))
                            }
                            lsp_types::CodeActionOrCommand::Command(_) => None,
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            let _ = weak.update(cx, |this, cx| {
                this.lsp_overlay = Some(EditorLspOverlay::CodeActions(actions));
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn trigger_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let cursor_pos = self.editor_state.read(cx).cursor_position();
        let ln0 = cursor_pos.line;
        let col0 = cursor_pos.character;
        let input = cx.new(|cx| {
            gpui_kit::component::input::InputState::new(window, cx)
                .placeholder("New symbol name (Enter)…")
        });
        input.update(cx, |i, cx| i.focus(window, cx));
        let path = self.path.clone();
        let lsp = self.lsp_manager.clone();
        cx.subscribe_in(
            &input,
            window,
            move |this: &mut Self, state, ev, window, cx| {
                if let InputEvent::PressEnter { .. } = ev {
                    let new_name = state.read(cx).value().trim().to_string();
                    if new_name.is_empty() {
                        return;
                    }
                    this.lsp_overlay = None;
                    cx.notify();
                    let p = path.clone();
                    let p_check = path.clone();
                    let l = lsp.clone();
                    let win_handle = window.window_handle();
                    cx.spawn(async move |weak, cx| {
                        let (modified, updated_txt) = cx
                            .background_executor()
                            .spawn(async move {
                                let pos = lsp_types::Position::new(ln0, col0);
                                let modified = if let Ok(Some(edit)) = l.rename(&p, pos, &new_name) {
                                    apply_workspace_edit(&edit).unwrap_or_default()
                                } else {
                                    Vec::new()
                                };
                                let updated_txt = if modified.contains(&p_check) {
                                    read_file_string(&p_check)
                                } else {
                                    None
                                };
                                (modified, updated_txt)
                            })
                            .await;
                        if !modified.is_empty() {
                            let _ = cx.update_window(win_handle, |_, window, cx| {
                                let _ = weak.update(cx, |this, cx| {
                                    if let Some(txt) = updated_txt {
                                        this.saved_content = txt.clone();
                                        this.dirty = false;
                                        this.editor_state
                                            .update(cx, |ed, cx| ed.set_value(txt, window, cx));
                                    }
                                    cx.notify();
                                });
                            });
                        }
                    })
                    .detach();
                }
            },
        )
        .detach();
        self.lsp_overlay = Some(EditorLspOverlay::Rename { input });
        cx.notify();
    }

    pub(super) fn trigger_references(
        &mut self,
        _diags: &[lsp_types::Diagnostic],
        cx: &mut Context<Self>,
    ) {
        let cursor_pos = self.editor_state.read(cx).cursor_position();
        let ln0 = cursor_pos.line;
        let col0 = cursor_pos.character;
        self.lsp_overlay = Some(EditorLspOverlay::Loading("Finding references…".into()));
        cx.notify();
        let lsp = self.lsp_manager.clone();
        let path = self.path.clone();
        let root = self.studio.read(cx).project_root.clone();
        cx.spawn(async move |weak, cx| {
            let refs = cx
                .background_executor()
                .spawn(async move {
                    let pos = lsp_types::Position::new(ln0, col0);
                    lsp.references(&path, pos)
                        .unwrap_or_default()
                        .into_iter()
                        .filter_map(|loc| {
                            let p = crate::studio::lsp::uri_to_path(&loc.uri)?;
                            let rel = p
                                .strip_prefix(&root)
                                .map(|r| r.to_string_lossy().into_owned())
                                .unwrap_or_else(|_| p.display().to_string());
                            Some((p, rel, loc.range.start.line, loc.range.start.character))
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            let _ = weak.update(cx, |this, cx| {
                this.lsp_overlay = Some(EditorLspOverlay::References(refs));
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn trigger_go_to_definition(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let cursor_pos = self.editor_state.read(cx).cursor_position();
        let lsp = self.lsp_manager.clone();
        let path = self.path.clone();
        let ln0 = cursor_pos.line;
        let col0 = cursor_pos.character;
        cx.spawn(async move |weak, cx| {
            let target = cx
                .background_executor()
                .spawn(async move {
                    lsp.definition(&path, lsp_types::Position::new(ln0, col0))
                        .ok()
                        .and_then(|locs| locs.into_iter().next())
                        .and_then(|loc| {
                            crate::studio::lsp::uri_to_path(&loc.target_uri).map(|p| {
                                (
                                    p,
                                    loc.target_selection_range.start.line,
                                    loc.target_selection_range.start.character,
                                )
                            })
                        })
                })
                .await;
            if let Some((target_path, line, col)) = target {
                let _ = weak.update(cx, |this, cx| {
                    this.studio.update(cx, |s, cx| {
                        s.open_file_in_workspace(target_path, Some((line, col)), cx);
                    });
                });
            } else {
                let _ = weak.update(cx, |this, cx| {
                    this.studio.update(cx, |s, cx| {
                        s.status_text = "No definition found at cursor".to_string();
                        s.notify_chrome(cx);
                    });
                });
            }
        })
        .detach();
        self.editor_state.update(cx, |ed, cx| ed.focus(window, cx));
    }

    pub(super) fn trigger_go_to_line(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| {
            gpui_kit::component::input::InputState::new(window, cx)
                .placeholder("Line number (1-based, Enter)…")
        });
        input.update(cx, |i, cx| i.focus(window, cx));
        cx.subscribe_in(
            &input,
            window,
            move |this: &mut Self, state, ev, window, cx| {
                if let InputEvent::PressEnter { .. } = ev {
                    let raw = state.read(cx).value().trim().to_string();
                    if let Ok(line1) = raw.parse::<u32>() {
                        let row0 = line1.saturating_sub(1);
                        this.lsp_overlay = None;
                        this.editor_state.update(cx, |ed, cx| {
                            let max_line = ed.text().lines_len().saturating_sub(1) as u32;
                            let pos = Position::new(row0.min(max_line), 0);
                            ed.unfold_at(pos, cx);
                            ed.set_cursor_position(pos, window, cx);
                            ed.focus(window, cx);
                        });
                        cx.notify();
                    }
                }
            },
        )
        .detach();
        self.lsp_overlay = Some(EditorLspOverlay::GoToLine { input });
        cx.notify();
    }

    pub(super) fn toggle_line_comment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let prefix = match self
            .path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .as_deref()
        {
            Some("py" | "sh" | "zsh" | "bash" | "toml" | "yaml" | "yml" | "rb") => "# ",
            Some("sql") => "-- ",
            _ => "// ",
        };
        let (cursor_pos, full_text) = {
            let ed = self.editor_state.read(cx);
            (ed.cursor_position(), ed.value().to_string())
        };
        let mut lines: Vec<String> = full_text.split('\n').map(ToString::to_string).collect();
        let line_idx = cursor_pos.line as usize;
        if let Some(line) = lines.get_mut(line_idx) {
            let indent_len = line.len() - line.trim_start().len();
            let (indent, rest) = line.split_at(indent_len);
            if let Some(stripped) = rest
                .strip_prefix(prefix)
                .or_else(|| rest.strip_prefix(prefix.trim_end()))
            {
                *line = format!("{indent}{stripped}");
            } else {
                *line = format!("{indent}{prefix}{rest}");
            }
            let updated = lines.join("\n");
            self.editor_state.update(cx, |ed, cx| {
                ed.set_value(updated, window, cx);
                ed.set_cursor_position(cursor_pos, window, cx);
                ed.focus(window, cx);
            });
            cx.notify();
        }
    }

    pub(super) fn format_active_document(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (settings, tab_size) = {
            let s = self.studio.read(cx);
            (s.settings.clone(), s.settings.effective_tab_size(&self.lang))
        };
        let current_text = self.editor_state.read(cx).value().to_string();
        let cursor_pos = self.editor_state.read(cx).cursor_position();
        let lsp = self.lsp_manager.clone();
        let path = self.path.clone();
        let insert_spaces = !settings.hard_tabs;
        let win_handle = window.window_handle();
        cx.spawn(async move |weak, cx| {
            let formatted = cx
                .background_executor()
                .spawn(async move {
                    let edits = lsp
                        .formatting(&path, tab_size as u32, insert_spaces)
                        .unwrap_or_default();
                    if edits.is_empty() {
                        None
                    } else {
                        Some(apply_text_edits_to_string(current_text, edits))
                    }
                })
                .await;
            if let Some(updated) = formatted {
                let _ = cx.update_window(win_handle, |_, window, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.editor_state.update(cx, |ed, cx| {
                            ed.set_value(updated, window, cx);
                            let max_line = ed.text().lines_len().saturating_sub(1) as u32;
                            ed.set_cursor_position(
                                Position::new(cursor_pos.line.min(max_line), cursor_pos.character),
                                window,
                                cx,
                            );
                        });
                        cx.notify();
                    });
                });
            }
        })
        .detach();
    }

    pub(super) fn revert_from_disk(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let path = self.path.clone();
        let win_handle = window.window_handle();
        cx.spawn(async move |weak, cx| {
            let content = cx
                .background_executor()
                .spawn(async move { read_file_string(&path) })
                .await;
            if let Some(txt) = content {
                let _ = cx.update_window(win_handle, |_, window, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.saved_content = txt.clone();
                        this.dirty = false;
                        let p = this.path.clone();
                        this.studio.update(cx, |s, _| {
                            s.dirty_files.remove(&p);
                        });
                        this.ctx.set_title(this.file_name.clone(), cx);
                        this.editor_state.update(cx, |ed, cx| {
                            ed.set_value(txt, window, cx);
                        });
                        cx.notify();
                    });
                });
            }
        })
        .detach();
    }

    pub(super) fn open_code_context_menu(
        &mut self,
        pos: gpui_kit::Point<gpui_kit::Pixels>,
        diags: &[lsp_types::Diagnostic],
        cx: &mut Context<Self>,
    ) {
        use crate::studio::tooltip::command_shortcut_display;
        use gpui_kit::component::input::{Copy, Cut, Paste, SelectAll};
        use tul_ui::ContextMenuItem;

        let (settings, caret_line1) = {
            let s = self.studio.read(cx);
            let ed = self.editor_state.read(cx);
            (s.settings.clone(), ed.cursor_position().line + 1)
        };
        let panel_entity = cx.entity().clone();
        let has_lsp = self.lsp_kind.is_some();
        let path = self.path.clone();
        let path_abs = path.to_string_lossy().into_owned();
        let diags_ca = diags.to_vec();
        let diags_ref = diags.to_vec();

        let mut items = Vec::new();
        {
            let pe = panel_entity.clone();
            items.push(
                ContextMenuItem::action("ed-goto-def", "Go to Definition", move |w, cx| {
                    pe.update(cx, |this, cx| this.trigger_go_to_definition(w, cx));
                })
                .with_icon(IconName::ArrowRight)
                .with_disabled(!has_lsp)
                .with_optional_shortcut(command_shortcut_display("editor.go_to_definition", &settings)),
            );
        }
        {
            let pe = panel_entity.clone();
            items.push(
                ContextMenuItem::action("ed-find-refs", "Find References", move |_, cx| {
                    pe.update(cx, |this, cx| this.trigger_references(&diags_ref, cx));
                })
                .with_icon(IconName::Search)
                .with_disabled(!has_lsp)
                .with_optional_shortcut(command_shortcut_display("edit.find_references", &settings)),
            );
        }
        {
            let pe = panel_entity.clone();
            items.push(
                ContextMenuItem::action("ed-rename", "Rename Symbol", move |w, cx| {
                    pe.update(cx, |this, cx| this.trigger_rename(w, cx));
                })
                .with_icon(IconName::Braces)
                .with_disabled(!has_lsp)
                .with_optional_shortcut(command_shortcut_display("edit.rename_symbol", &settings)),
            );
        }
        {
            let pe = panel_entity.clone();
            items.push(
                ContextMenuItem::action("ed-code-actions", "Code Actions…", move |_, cx| {
                    pe.update(cx, |this, cx| this.trigger_code_actions(&diags_ca, cx));
                })
                .with_icon(IconName::Sparkles)
                .with_disabled(!has_lsp)
                .with_optional_shortcut(command_shortcut_display("edit.code_actions", &settings)),
            );
        }
        items.push(ContextMenuItem::Separator);
        for (id, label, shortcut, kind) in [
            ("ed-cut", "Cut", "⌘X", 0u8),
            ("ed-copy", "Copy", "⌘C", 1u8),
            ("ed-paste", "Paste", "⌘V", 2u8),
            ("ed-select-all", "Select All", "⌘A", 3u8),
        ] {
            let pe = panel_entity.clone();
            items.push(
                ContextMenuItem::action(id, label, move |w, cx| {
                    pe.update(cx, |this, cx| {
                        this.editor_state.update(cx, |ed, cx| ed.focus(w, cx));
                    });
                    match kind {
                        0 => w.dispatch_action(Box::new(Cut), cx),
                        1 => w.dispatch_action(Box::new(Copy), cx),
                        2 => w.dispatch_action(Box::new(Paste), cx),
                        _ => w.dispatch_action(Box::new(SelectAll), cx),
                    }
                })
                .with_shortcut(shortcut),
            );
        }
        items.push(ContextMenuItem::Separator);
        {
            let st = self.studio.clone();
            let p = path.clone();
            items.push(
                ContextMenuItem::action("ed-toggle-bp", "Toggle Breakpoint", move |_, cx| {
                    st.update(cx, |s, cx| s.toggle_breakpoint(p.clone(), caret_line1, cx));
                })
                .with_icon(IconName::CircleDot),
            );
        }
        {
            let st = self.studio.clone();
            let p = path.clone();
            items.push(
                ContextMenuItem::action("ed-run-to-cursor", "Run to Cursor", move |_, cx| {
                    st.update(cx, |s, cx| s.debug_run_to_cursor(p.clone(), caret_line1, cx));
                })
                .with_icon(IconName::Play),
            );
        }
        items.push(ContextMenuItem::Separator);
        {
            let pe = panel_entity.clone();
            items.push(
                ContextMenuItem::action(
                    "ed-toggle-wrap",
                    if self.soft_wrap {
                        "Disable Soft Wrap"
                    } else {
                        "Enable Soft Wrap"
                    },
                    move |w, cx| {
                        pe.update(cx, |this, cx| {
                            this.soft_wrap = !this.soft_wrap;
                            let wrap = this.soft_wrap;
                            this.editor_state
                                .update(cx, |ed, cx| ed.set_soft_wrap(wrap, w, cx));
                            cx.notify();
                        });
                    },
                )
                .with_optional_shortcut(command_shortcut_display("editor.toggle_soft_wrap", &settings)),
            );
        }
        {
            let pe = panel_entity;
            items.push(
                ContextMenuItem::action("ed-format", "Format Document", move |w, cx| {
                    pe.update(cx, |this, cx| this.format_active_document(w, cx));
                })
                .with_disabled(!has_lsp)
                .with_optional_shortcut(command_shortcut_display("edit.format_document", &settings)),
            );
        }
        {
            let st = self.studio.clone();
            let p = path;
            items.push(
                ContextMenuItem::action("ed-reveal-tree", "Reveal in Project Tree", move |_, cx| {
                    st.update(cx, |s, cx| {
                        s.reveal_in_project_tree(p.clone(), cx);
                    });
                })
                .with_icon(IconName::FolderOpen),
            );
        }
        items.push(
            ContextMenuItem::action("ed-copy-path", "Copy File Path", move |_, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(path_abs.clone()));
            })
            .with_icon(IconName::Copy),
        );

        self.studio.update(cx, |s, cx| s.open_context_menu(pos, items, cx));
    }

    pub(super) fn sync_diagnostics(&mut self, diags: Vec<lsp_types::Diagnostic>, cx: &mut Context<Self>) {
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
