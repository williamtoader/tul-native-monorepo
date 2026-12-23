use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Icon, Sizable as _};
use gpui_kit::{
    actions, div, px, rgb, rgba, App, AppContext, ClipboardItem, Context, CursorStyle, Entity,
    Focusable as _, FontWeight, InteractiveElement, IntoElement, KeyBinding, KeyDownEvent,
    ParentElement, PathPromptOptions, Render, ScrollHandle, SharedString,
    StatefulInteractiveElement, Styled, TestSupportExt as _, Window,
};
use tul_gpui::Theme as TulTheme;

use crate::studio::commands::{
    effective_shortcut, filter_commands, format_shortcut_display, CommandSpec,
};
use crate::studio::lsp::completions::fuzzy_score;
use crate::studio::run_configs::{RunConfig, RunConfigKind};
use crate::studio::search::{
    filter_indexed_dirs, format_bytes, load_file_preview, normalize_dir_filter, search_files,
    search_symbols, search_text, FilePreview, IndexSnapshot, SearchScope, SymbolKind, TextMatch,
};
use crate::studio::state::{EditorCommand, StudioState};

actions!(
    tul_studio_palette,
    [PaletteNextScope, PalettePrevScope]
);

pub fn register_palette_keybindings(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("tab", PaletteNextScope, Some("CommandPalette")),
        KeyBinding::new("shift-tab", PalettePrevScope, Some("CommandPalette")),
    ]);
}

#[derive(Clone)]
pub enum PaletteEntry {
    Command(&'static CommandSpec),
    PluginCommand {
        plugin_id: String,
        label: String,
        command: String,
    },
    RunConfiguration(RunConfig),
    File {
        relative: String,
        abs_path: PathBuf,
        ext: String,
        target_line: Option<u32>,
    },
    Symbol {
        name: String,
        kind: SymbolKind,
        relative: String,
        abs_path: PathBuf,
        line: u32,
        col: u16,
    },
    Text(TextMatch),
}

impl PaletteEntry {
    fn section_label(&self) -> &'static str {
        match self {
            Self::File { .. } => "Files",
            Self::Symbol { .. } => "Symbols",
            Self::Text(_) => "Text",
            Self::Command(_) | Self::PluginCommand { .. } => "Actions",
            Self::RunConfiguration(_) => "Run Configurations",
        }
    }

    fn preview_key(&self) -> Option<(PathBuf, String, Option<u32>)> {
        match self {
            Self::File {
                abs_path,
                relative,
                target_line,
                ..
            } => Some((abs_path.clone(), relative.clone(), *target_line)),
            Self::Symbol {
                abs_path,
                relative,
                line,
                ..
            } => Some((abs_path.clone(), relative.clone(), Some(*line))),
            Self::Text(m) => Some((m.abs_path.clone(), m.relative.clone(), Some(m.line))),
            Self::Command(_) | Self::PluginCommand { .. } | Self::RunConfiguration(_) => None,
        }
    }

    fn copyable_path(&self) -> Option<&str> {
        match self {
            Self::File { relative, .. } | Self::Symbol { relative, .. } => Some(relative.as_str()),
            Self::Text(m) => Some(m.relative.as_str()),
            Self::Command(spec) => Some(spec.id),
            Self::PluginCommand { command, .. } => Some(command.as_str()),
            Self::RunConfiguration(cfg) => Some(cfg.name.as_str()),
        }
    }

    fn primary_action_label(&self) -> &'static str {
        match self {
            Self::Command(_) | Self::PluginCommand { .. } | Self::RunConfiguration(_) => "Run",
            Self::File { .. } | Self::Symbol { .. } | Self::Text(_) => "Open",
        }
    }
}

fn should_skip_dir(name: &str) -> bool {
    matches!(
        name,
        ".git" | "target" | "node_modules" | ".cargo" | ".idea" | ".vscode" | "dist" | "build"
    )
}

/// Legacy helper kept for compatibility and tests.
pub fn collect_project_files(root: &Path, limit: usize) -> Vec<(String, PathBuf)> {
    let mut results = Vec::new();
    if !root.is_dir() {
        return results;
    }

    let mut queue = VecDeque::new();
    queue.push_back(root.to_path_buf());

    while let Some(dir) = queue.pop_front() {
        if results.len() >= limit {
            break;
        }
        let Ok(read_dir) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut entries: Vec<_> = read_dir.flatten().collect();
        entries.sort_by_key(|e| e.file_name());

        for entry in entries {
            let path = entry.path();
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            if path.is_dir() {
                if !should_skip_dir(&name_str) {
                    queue.push_back(path);
                }
            } else if path.is_file() && name_str != ".DS_Store" {
                let rel = path
                    .strip_prefix(root)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .into_owned();
                results.push((rel, path));
                if results.len() >= limit {
                    break;
                }
            }
        }
    }

    results.sort_by(|a, b| a.0.cmp(&b.0));
    results
}

/// Legacy compatibility helper used by unit tests.
pub fn filter_palette_entries(
    raw_query: &str,
    files: &[(String, PathBuf)],
) -> Vec<PaletteEntry> {
    let trimmed = raw_query.trim();
    if let Some(cmd_q) = trimmed.strip_prefix('>') {
        return filter_commands(cmd_q)
            .into_iter()
            .take(40)
            .map(PaletteEntry::Command)
            .collect();
    }

    if let Some(file_q) = trimmed.strip_prefix('@') {
        return match_legacy_files(file_q.trim(), files, 40);
    }

    let mut out: Vec<PaletteEntry> = filter_commands(trimmed)
        .into_iter()
        .take(if trimmed.is_empty() { 40 } else { 30 })
        .map(PaletteEntry::Command)
        .collect();

    if !trimmed.is_empty() {
        out.extend(match_legacy_files(trimmed, files, 15));
    }
    out
}

fn match_legacy_files(
    query: &str,
    files: &[(String, PathBuf)],
    limit: usize,
) -> Vec<PaletteEntry> {
    if query.is_empty() {
        return files
            .iter()
            .take(limit)
            .map(|(relative, abs_path)| PaletteEntry::File {
                relative: relative.clone(),
                abs_path: abs_path.clone(),
                ext: abs_path
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or_default()
                    .to_ascii_lowercase(),
                target_line: None,
            })
            .collect();
    }

    let mut scored: Vec<(i32, &str, &PathBuf)> = Vec::new();
    for (rel, abs) in files {
        let file_name = abs.file_name().and_then(|n| n.to_str()).unwrap_or(rel);
        let best = match (fuzzy_score(query, file_name), fuzzy_score(query, rel)) {
            (Some(n), Some(p)) => Some((n + 500).max(p)),
            (Some(n), None) => Some(n + 500),
            (None, Some(p)) => Some(p),
            (None, None) => None,
        };
        if let Some(s) = best {
            scored.push((s, rel.as_str(), abs));
        }
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    scored
        .into_iter()
        .take(limit)
        .map(|(_, rel, abs)| PaletteEntry::File {
            relative: rel.to_string(),
            abs_path: abs.clone(),
            ext: abs
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase(),
            target_line: None,
        })
        .collect()
}

fn match_tier_score(query: &str, candidate: &str) -> Option<i32> {
    let q = query.trim();
    if q.is_empty() {
        return Some(0);
    }
    let c = candidate.trim();
    if c == q {
        return Some(20_000);
    }
    if c.eq_ignore_ascii_case(q) {
        return Some(18_000);
    }
    let len_penalty = (c.len().saturating_sub(q.len())).min(200) as i32;
    if c.starts_with(q) {
        return Some(14_000 - len_penalty);
    }
    let q_lower = q.to_ascii_lowercase();
    let c_lower = c.to_ascii_lowercase();
    if c_lower.starts_with(&q_lower) {
        return Some(12_000 - len_penalty);
    }
    if let Some(pos) = c.find(q) {
        let before_ok = pos == 0 || !c.as_bytes()[pos - 1].is_ascii_alphanumeric();
        let after_idx = pos + q.len();
        let after_ok = after_idx >= c.len() || !c.as_bytes()[after_idx].is_ascii_alphanumeric();
        if before_ok && after_ok {
            return Some(10_500 - pos.min(200) as i32);
        }
        return Some(8_000 - pos.min(200) as i32);
    }
    if let Some(pos) = c_lower.find(&q_lower) {
        let before_ok = pos == 0 || !c_lower.as_bytes()[pos - 1].is_ascii_alphanumeric();
        let after_idx = pos + q_lower.len();
        let after_ok =
            after_idx >= c_lower.len() || !c_lower.as_bytes()[after_idx].is_ascii_alphanumeric();
        if before_ok && after_ok {
            return Some(9_500 - pos.min(200) as i32);
        }
        return Some(7_000 - pos.min(200) as i32);
    }
    fuzzy_score(q, c)
}

fn unified_search_score(query: &str, primary: &str, secondary: Option<&str>) -> i32 {
    let p_score = match_tier_score(query, primary).unwrap_or(0);
    let s_score = secondary
        .and_then(|s| match_tier_score(query, s))
        .map(|s| s.saturating_sub(500))
        .unwrap_or(0);
    p_score.max(s_score)
}

fn build_search_entries(
    scope: SearchScope,
    query: &str,
    snap: &IndexSnapshot,
    text_hits: &[TextMatch],
    run_configs: &[RunConfig],
) -> Vec<PaletteEntry> {
    let mut out = Vec::new();
    match scope {
        SearchScope::Files => {
            for (f, target_line) in search_files(snap, query, 60) {
                out.push(PaletteEntry::File {
                    relative: f.relative.clone(),
                    abs_path: f.abs_path.clone(),
                    ext: f.ext.clone(),
                    target_line,
                });
            }
        }
        SearchScope::Symbols => {
            for (sym, file) in search_symbols(snap, query, 60) {
                out.push(PaletteEntry::Symbol {
                    name: sym.name.clone(),
                    kind: sym.kind,
                    relative: file.relative.clone(),
                    abs_path: file.abs_path.clone(),
                    line: sym.line,
                    col: sym.col,
                });
            }
        }
        SearchScope::Text => {
            for m in text_hits.iter().take(120) {
                out.push(PaletteEntry::Text(m.clone()));
            }
        }
        SearchScope::Actions => {
            for cfg in filter_run_configs(query, run_configs) {
                out.push(PaletteEntry::RunConfiguration(cfg));
            }
            for spec in filter_commands(query).into_iter().take(60) {
                out.push(PaletteEntry::Command(spec));
            }
        }
        SearchScope::All => {
            if query.is_empty() {
                for (f, target_line) in search_files(snap, "", 10) {
                    out.push(PaletteEntry::File {
                        relative: f.relative.clone(),
                        abs_path: f.abs_path.clone(),
                        ext: f.ext.clone(),
                        target_line,
                    });
                }
                for cfg in run_configs.iter().take(4) {
                    out.push(PaletteEntry::RunConfiguration(cfg.clone()));
                }
                for spec in filter_commands("").into_iter().take(16) {
                    out.push(PaletteEntry::Command(spec));
                }
            } else {
                let mut ranked: Vec<(i32, u8, String, PaletteEntry)> = Vec::new();
                for (f, target_line) in search_files(snap, query, 20) {
                    let score = unified_search_score(query, f.file_name(), Some(&f.relative));
                    ranked.push((
                        score,
                        1,
                        f.relative.clone(),
                        PaletteEntry::File {
                            relative: f.relative.clone(),
                            abs_path: f.abs_path.clone(),
                            ext: f.ext.clone(),
                            target_line,
                        },
                    ));
                }
                for (sym, file) in search_symbols(snap, query, 20) {
                    let score = unified_search_score(query, &sym.name, None);
                    ranked.push((
                        score,
                        0,
                        sym.name.clone(),
                        PaletteEntry::Symbol {
                            name: sym.name.clone(),
                            kind: sym.kind,
                            relative: file.relative.clone(),
                            abs_path: file.abs_path.clone(),
                            line: sym.line,
                            col: sym.col,
                        },
                    ));
                }
                for m in text_hits.iter().take(25) {
                    let score = unified_search_score(query, &m.line_text, Some(&m.relative));
                    ranked.push((
                        score,
                        2,
                        format!("{}:{}", m.relative, m.line),
                        PaletteEntry::Text(m.clone()),
                    ));
                }
                for cfg in filter_run_configs(query, run_configs).into_iter().take(10) {
                    let score = unified_search_score(query, &cfg.name, Some(&cfg.id));
                    ranked.push((
                        score,
                        3,
                        cfg.name.clone(),
                        PaletteEntry::RunConfiguration(cfg),
                    ));
                }
                for spec in filter_commands(query).into_iter().take(20) {
                    let score = unified_search_score(query, spec.title, Some(spec.id));
                    ranked.push((
                        score,
                        4,
                        spec.title.to_string(),
                        PaletteEntry::Command(spec),
                    ));
                }
                ranked.sort_by(|a, b| {
                    b.0.cmp(&a.0)
                        .then_with(|| a.1.cmp(&b.1))
                        .then_with(|| a.2.cmp(&b.2))
                });
                for (_, _, _, entry) in ranked.into_iter().take(40) {
                    out.push(entry);
                }
            }
        }
    }
    out
}

fn filter_run_configs(query: &str, configs: &[RunConfig]) -> Vec<RunConfig> {
    if query.is_empty() {
        return configs.to_vec();
    }
    let mut scored: Vec<(i32, RunConfig)> = configs
        .iter()
        .filter_map(|c| {
            let s = fuzzy_score(query, &c.name).or_else(|| fuzzy_score(query, &c.id))?;
            Some((s, c.clone()))
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0));
    scored.into_iter().map(|(_, c)| c).collect()
}

pub struct CommandPaletteView {
    studio: Entity<StudioState>,
    query_input: Entity<InputState>,
    dir_filter_input: Entity<InputState>,
    selected_scope: SearchScope,
    scope_menu_open: bool,
    dir_menu_open: bool,
    text_dir_filter: Option<String>,
    selected_index: usize,
    synced_open_seq: u64,
    scroll_handle: ScrollHandle,
    // Debounced async full-text search state
    text_search_epoch: Arc<AtomicU64>,
    text_results: Vec<TextMatch>,
    text_truncated: bool,
    text_searching: bool,
    last_text_query: String,
    last_text_dir: Option<String>,
    // Lazily loaded right-pane preview + metadata
    preview_epoch: u64,
    preview_key: Option<(PathBuf, Option<u32>)>,
    preview: Option<FilePreview>,
}

impl CommandPaletteView {
    pub fn new(
        studio: Entity<StudioState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let chrome_domain = studio.read(cx).chrome_domain.clone();
        cx.observe(&chrome_domain, |_, _, cx| cx.notify()).detach();

        let query_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(SearchScope::All.placeholder())
        });
        let dir_filter_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Filter project folders…")
        });

        cx.subscribe_in(
            &dir_filter_input,
            window,
            |_this: &mut Self, _state, ev: &InputEvent, _window, cx| {
                if matches!(ev, InputEvent::Change) {
                    cx.notify();
                }
            },
        )
        .detach();

        cx.subscribe_in(
            &query_input,
            window,
            |this: &mut Self, state, ev: &InputEvent, window, cx| match ev {
                InputEvent::Change => {
                    this.selected_index = 0;
                    this.scroll_handle.scroll_to_item(0);
                    let raw = state.read(cx).value().to_string();
                    this.schedule_text_search_if_needed(&raw, cx);
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => {
                    this.execute_selected(window, cx);
                }
                _ => {}
            },
        )
        .detach();

        Self {
            studio,
            query_input,
            dir_filter_input,
            selected_scope: SearchScope::All,
            scope_menu_open: false,
            dir_menu_open: false,
            text_dir_filter: None,
            selected_index: 0,
            synced_open_seq: 0,
            scroll_handle: ScrollHandle::new(),
            text_search_epoch: Arc::new(AtomicU64::new(0)),
            text_results: Vec::new(),
            text_truncated: false,
            text_searching: false,
            last_text_query: String::new(),
            last_text_dir: None,
            preview_epoch: 0,
            preview_key: None,
            preview: None,
        }
    }

    fn set_scope(&mut self, scope: SearchScope, window: &mut Window, cx: &mut Context<Self>) {
        self.selected_scope = scope;
        self.scope_menu_open = false;
        self.dir_menu_open = false;
        self.selected_index = 0;
        self.scroll_handle.scroll_to_item(0);
        let raw = self.query_input.read(cx).value().to_string();
        self.query_input.update(cx, |inp, cx| {
            inp.set_placeholder(scope.placeholder(), window, cx);
            inp.focus(window, cx);
        });
        self.schedule_text_search_if_needed(&raw, cx);
        cx.notify();
    }

    fn set_text_dir_filter(
        &mut self,
        dir: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.text_dir_filter = dir.and_then(|d| normalize_dir_filter(&d));
        self.dir_menu_open = false;
        self.selected_index = 0;
        self.scroll_handle.scroll_to_item(0);
        let raw = self.query_input.read(cx).value().to_string();
        self.query_input.update(cx, |inp, cx| inp.focus(window, cx));
        self.schedule_text_search_if_needed(&raw, cx);
        cx.notify();
    }

    fn browse_text_dir_dialog(&mut self, cx: &mut Context<Self>) {
        self.dir_menu_open = false;
        let root = self.studio.read(cx).project_root.clone();
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Select folder to restrict text search".into()),
        });
        cx.spawn(async move |weak, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(chosen) = paths.into_iter().next() else {
                return;
            };
            let rel = chosen
                .strip_prefix(&root)
                .ok()
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .and_then(|s| normalize_dir_filter(&s));
            let _ = weak.update(cx, |this, cx| {
                this.text_dir_filter = rel;
                this.selected_index = 0;
                this.scroll_handle.scroll_to_item(0);
                let raw = this.query_input.read(cx).value().to_string();
                this.schedule_text_search_if_needed(&raw, cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn schedule_text_search_if_needed(&mut self, raw_query: &str, cx: &mut Context<Self>) {
        let (eff_scope, q) = SearchScope::resolve_query(self.selected_scope, raw_query);
        let min_len = if eff_scope == SearchScope::Text { 1 } else { 2 };
        let wants_text =
            matches!(eff_scope, SearchScope::Text | SearchScope::All) && q.len() >= min_len;

        if !wants_text {
            self.text_search_epoch.fetch_add(1, Ordering::SeqCst);
            self.text_results.clear();
            self.text_truncated = false;
            self.text_searching = false;
            self.last_text_query.clear();
            self.last_text_dir = None;
            return;
        }

        if self.last_text_query == q
            && self.last_text_dir == self.text_dir_filter
            && !self.text_searching
        {
            return;
        }
        self.last_text_query = q.to_string();
        self.last_text_dir = self.text_dir_filter.clone();
        self.text_searching = true;

        let epoch_arc = Arc::clone(&self.text_search_epoch);
        let my_epoch = epoch_arc.fetch_add(1, Ordering::SeqCst) + 1;
        let query_owned = q.to_string();
        let dir_owned = self.text_dir_filter.clone();
        let search_index = self.studio.read(cx).search_index.clone();
        let limit = if eff_scope == SearchScope::Text { 120 } else { 15 };

        cx.spawn(async move |weak, cx| {
            // 60ms debounce so rapid typing cancels previous scans before touching disk.
            cx.background_executor()
                .timer(Duration::from_millis(60))
                .await;
            if epoch_arc.load(Ordering::Acquire) != my_epoch {
                return;
            }
            let snap = search_index.snapshot();
            let epoch_bg = Arc::clone(&epoch_arc);
            let (hits, truncated) = cx
                .background_executor()
                .spawn(async move {
                    search_text(
                        &snap,
                        &query_owned,
                        dir_owned.as_deref(),
                        limit,
                        &epoch_bg,
                        my_epoch,
                    )
                })
                .await;
            if epoch_arc.load(Ordering::Acquire) != my_epoch {
                return;
            }
            let _ = weak.update(cx, |this, cx| {
                this.text_results = hits;
                this.text_truncated = truncated;
                this.text_searching = false;
                cx.notify();
            });
        })
        .detach();
    }

    fn ensure_preview_loaded(
        &mut self,
        entry: Option<&PaletteEntry>,
        cx: &mut Context<Self>,
    ) {
        let Some((abs_path, relative, center_line)) = entry.and_then(|e| e.preview_key()) else {
            self.preview_key = None;
            self.preview = None;
            return;
        };
        let key = (abs_path.clone(), center_line);
        if self.preview_key.as_ref() == Some(&key) {
            return;
        }
        self.preview_key = Some(key);
        self.preview_epoch += 1;
        let epoch = self.preview_epoch;

        cx.spawn(async move |weak, cx| {
            let loaded = cx
                .background_executor()
                .spawn(async move { load_file_preview(&abs_path, relative, center_line) })
                .await;
            let _ = weak.update(cx, |this, cx| {
                if this.preview_epoch == epoch {
                    this.preview = Some(loaded);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn current_entries(&self, cx: &App) -> (SearchScope, Vec<PaletteEntry>, Arc<IndexSnapshot>) {
        let raw = self.query_input.read(cx).value();
        let (eff_scope, q) = SearchScope::resolve_query(self.selected_scope, raw.as_ref());
        let (snap, run_configs) = {
            let s = self.studio.read(cx);
            (s.search_index.snapshot(), s.run_configs.configs.clone())
        };
        let mut entries =
            build_search_entries(eff_scope, q, &snap, &self.text_results, &run_configs);
        if matches!(eff_scope, SearchScope::Actions | SearchScope::All) {
            let plugin_menus = self
                .studio
                .read(cx)
                .plugin_manager
                .try_lock()
                .ok()
                .map(|pm| pm.all_menus())
                .unwrap_or_default();
            let q_trim = q.trim();
            for (pid, m) in plugin_menus {
                if q_trim.is_empty()
                    || fuzzy_score(q_trim, &m.label).is_some()
                    || fuzzy_score(q_trim, &m.command).is_some()
                    || fuzzy_score(q_trim, &pid).is_some()
                {
                    entries.push(PaletteEntry::PluginCommand {
                        plugin_id: pid,
                        label: m.label,
                        command: m.command,
                    });
                }
            }
        }
        (eff_scope, entries, snap)
    }

    fn move_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        let (_, entries, _) = self.current_entries(cx);
        let len = entries.len();
        if len == 0 {
            self.selected_index = 0;
            return;
        }
        let cur = self.selected_index.min(len - 1) as isize;
        let next = (cur + delta).rem_euclid(len as isize) as usize;
        self.selected_index = next;
        self.scroll_handle.scroll_to_item(next);
        cx.notify();
    }

    fn execute_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (_, entries, _) = self.current_entries(cx);
        if entries.is_empty() {
            return;
        }
        let idx = self.selected_index.min(entries.len() - 1);
        let entry = entries[idx].clone();
        self.execute_entry(entry, window, cx);
    }

    fn execute_entry(
        &mut self,
        entry: PaletteEntry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.scope_menu_open = false;
        self.studio.update(cx, |s, cx| s.close_command_palette(cx));
        match entry {
            PaletteEntry::File {
                abs_path,
                target_line,
                ..
            } => {
                let pos = target_line.map(|l| (l, 0));
                self.studio.update(cx, |s, cx| {
                    s.open_file_in_workspace(abs_path, pos, cx);
                });
            }
            PaletteEntry::Symbol {
                abs_path,
                line,
                col,
                ..
            } => {
                self.studio.update(cx, |s, cx| {
                    s.open_file_in_workspace(abs_path, Some((line, col as u32)), cx);
                });
            }
            PaletteEntry::Text(m) => {
                self.studio.update(cx, |s, cx| {
                    s.open_file_in_workspace(m.abs_path, Some((m.line, m.col as u32)), cx);
                });
            }
            PaletteEntry::RunConfiguration(cfg) => {
                let id = cfg.id.clone();
                self.studio.update(cx, |s, cx| {
                    let _ = s.run_configuration(&id, cx);
                });
            }
            PaletteEntry::Command(spec) => {
                if spec.id == "editor.trigger_completions" {
                    self.studio.update(cx, |s, cx| {
                        s.dispatch_editor_command(EditorCommand::TriggerCompletions, cx);
                    });
                } else {
                    window.dispatch_action((spec.make_action)(), cx);
                }
            }
            PaletteEntry::PluginCommand {
                plugin_id, command, ..
            } => {
                self.studio.update(cx, |s, cx| {
                    s.dispatch_plugin_command(plugin_id, command, cx);
                });
            }
        }
    }
}

impl Render for CommandPaletteView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (is_open, open_seq, pending_scope, project_root, settings, theme) = {
            let s = self.studio.read(cx);
            let theme = s
                .workspace_entity()
                .map(|ws| ws.read(cx).theme())
                .unwrap_or_else(|| TulTheme::from_id(s.settings.theme_id()));
            (
                s.command_palette_open,
                s.command_palette_seq,
                s.pending_palette_scope,
                s.project_root.clone(),
                s.settings.clone(),
                theme,
            )
        };

        if !is_open {
            return div().into_any_element();
        }

        if open_seq != self.synced_open_seq {
            self.synced_open_seq = open_seq;
            if let Some(scope) = pending_scope {
                self.selected_scope = scope;
                self.studio.update(cx, |s, _| {
                    s.pending_palette_scope = None;
                });
            }
            self.selected_index = 0;
            self.scope_menu_open = false;
            self.dir_menu_open = false;
            self.text_results.clear();
            self.text_truncated = false;
            self.text_searching = false;
            self.last_text_query.clear();
            self.last_text_dir = None;
            self.query_input.update(cx, |inp, cx| {
                inp.set_value("", window, cx);
                inp.set_placeholder(self.selected_scope.placeholder(), window, cx);
                inp.focus(window, cx);
            });
        }

        let (eff_scope, entries, snap) = self.current_entries(cx);
        let total_results = entries.len();
        let active_idx = if entries.is_empty() {
            0
        } else {
            self.selected_index.min(entries.len() - 1)
        };
        let active_entry = entries.get(active_idx).cloned();
        self.ensure_preview_loaded(active_entry.as_ref(), cx);

        // Build left-pane results list (homogeneous rows inside track_scroll).
        let mut list = div()
            .id("command-palette-list")
            .track_scroll(&self.scroll_handle)
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .px(px(8.0))
            .py(px(6.0))
            .flex()
            .flex_col()
            .gap(px(2.0));

        if entries.is_empty() {
            let empty_msg = if self.text_searching {
                "Searching project files…"
            } else if eff_scope == SearchScope::Text && self.last_text_query.is_empty() {
                "Type text to search across project files."
            } else if eff_scope == SearchScope::Symbols && !snap.symbols_ready {
                "Indexing project symbols in background…"
            } else {
                "No matching results."
            };
            list = list.child(
                div()
                    .flex_none()
                    .px(px(12.0))
                    .py(px(28.0))
                    .text_center()
                    .text_size(px(12.0))
                    .text_color(theme.text_secondary)
                    .child(empty_msg),
            );
        } else {
            let mut prev_section: Option<&'static str> = None;
            for (idx, entry) in entries.into_iter().enumerate() {
                let section = entry.section_label();
                let show_section = prev_section != Some(section);
                prev_section = Some(section);

                let selected = idx == active_idx;
                let entry_click = entry.clone();
                let hover_bg = theme.bg_tab;
                let row_inner = render_result_row(&entry, &settings, selected, &theme);

                let mut item_wrap = div().flex_none().flex().flex_col();
                if show_section {
                    item_wrap = item_wrap.child(
                        div()
                            .flex_none()
                            .px(px(8.0))
                            .pt(if idx == 0 { px(2.0) } else { px(8.0) })
                            .pb(px(3.0))
                            .text_size(px(10.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text_secondary)
                            .child(section),
                    );
                }
                item_wrap = item_wrap.child(
                    div()
                        .id(SharedString::from(format!("cmd-palette-item-{idx}")))
                        .test_support()
                        .flex_none()
                        .min_h(px(34.0))
                        .px(px(8.0))
                        .py(px(5.0))
                        .rounded(px(7.0))
                        .cursor(CursorStyle::PointingHand)
                        .bg(if selected {
                            theme.bg_tab_active
                        } else {
                            rgba(0x00000000).into()
                        })
                        .hover(move |s| s.bg(hover_bg))
                        .on_mouse_move(cx.listener(move |this, _, _, cx| {
                            if this.selected_index != idx {
                                this.selected_index = idx;
                                cx.notify();
                            }
                        }))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.execute_entry(entry_click.clone(), window, cx);
                        }))
                        .child(row_inner),
                );
                list = list.child(item_wrap);
            }
        }

        // Right-pane intuitive preview & metadata inspector
        let right_pane = render_detail_pane(
            active_entry.as_ref(),
            self.preview.as_ref(),
            &settings,
            &theme,
        );

        let st_close = self.studio.clone();
        let st_reindex = self.studio.clone();
        let root_for_reindex = project_root;
        let active_copy = active_entry
            .as_ref()
            .and_then(|e| e.copyable_path())
            .map(str::to_string);
        let primary_verb = active_entry
            .as_ref()
            .map(|e| e.primary_action_label())
            .unwrap_or("Open");

        let index_status = if !snap.files_ready {
            "Indexing files…".to_string()
        } else if !snap.symbols_ready {
            format!("{} files · indexing symbols…", snap.files.len())
        } else if self.text_searching {
            "Searching text…".to_string()
        } else if self.text_truncated {
            format!("{total_results}+ results (refine query)")
        } else {
            format!(
                "{total_results} results · {} files · {} symbols",
                snap.files.len(),
                snap.symbols.len()
            )
        };

        let mut modal = div()
            .id("command-palette")
            .test_support()
            .occlude()
            .relative()
            .key_context("CommandPalette")
            .on_action(cx.listener(|this, _: &PaletteNextScope, window, cx| {
                this.set_scope(this.selected_scope.next(), window, cx);
            }))
            .on_action(cx.listener(|this, _: &PalettePrevScope, window, cx| {
                this.set_scope(this.selected_scope.prev(), window, cx);
            }))
            .w(px(860.0))
            .max_w(px(900.0))
            .h(px(540.0))
            .max_h(px(560.0))
            // .rounded(px(12.0))
            .bg(theme.bg_panel)
            .border_1()
            .border_color(theme.border_active_stack)
            .text_color(theme.text_primary)
            .shadow_lg()
            .overflow_hidden()
            .flex()
            .flex_col()
            .on_scroll(|_, _, cx| {
                cx.stop_propagation();
            })
            .on_mouse_down(gpui_kit::MouseButton::Left, |_, _, cx| {
                cx.stop_propagation();
            })
            .capture_key_down(cx.listener(move |this, ev: &KeyDownEvent, window, cx| {
                let key = ev.keystroke.key.as_str();
                let ctrl = ev.keystroke.modifiers.control;
                let plat = ev.keystroke.modifiers.platform;
                if key == "escape" {
                    cx.stop_propagation();
                    if this.dir_menu_open {
                        this.dir_menu_open = false;
                        cx.notify();
                    } else if this.scope_menu_open {
                        this.scope_menu_open = false;
                        cx.notify();
                    } else {
                        this.studio.update(cx, |s, cx| s.close_command_palette(cx));
                    }
                } else if key == "down" || (ctrl && key == "n") {
                    cx.stop_propagation();
                    this.move_selection(1, cx);
                } else if key == "up" || (ctrl && key == "p") {
                    cx.stop_propagation();
                    this.move_selection(-1, cx);
                } else if plat && key.eq_ignore_ascii_case("r") {
                    cx.stop_propagation();
                    let root = this.studio.read(cx).project_root.clone();
                    this.studio.read(cx).search_index.start_indexing(root);
                    cx.notify();
                } else if plat && ev.keystroke.modifiers.shift && key.eq_ignore_ascii_case("c") {
                    if let Some(ref copy_text) = active_copy {
                        cx.stop_propagation();
                        cx.write_to_clipboard(ClipboardItem::new_string(copy_text.clone()));
                    }
                } else if key == "enter"
                    && !this.query_input.read(cx).focus_handle(cx).is_focused(window)
                {
                    cx.stop_propagation();
                    this.execute_selected(window, cx);
                }
            }))
            // 1. intuitive Top Search Header
            .child(
                div()
                    .flex_none()
                    .h(px(48.0))
                    .px(px(14.0))
                    .bg(theme.bg_header)
                    .border_b_1()
                    .border_color(theme.border)
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        Icon::new(IconName::Search)
                            .small()
                            .text_color(theme.accent),
                    )
                    .child(
                        div()
                            .id("command-palette-input")
                            .test_support()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(&self.query_input).cleanable(true)),
                    )
                    .child(
                        Button::new("cmd-palette-reindex-btn")
                            .ghost()
                            .xsmall()
                            .min_w(px(22.0))
                            .icon(IconName::RefreshCw)
                            .label("Reindex")
                            .tooltip("Rebuild project file & symbol index (Cmd+R)")
                            .on_click(move |_, _, cx| {
                                st_reindex
                                    .read(cx)
                                    .search_index
                                    .start_indexing(root_for_reindex.clone());
                            }),
                    )
                    .child(
                        Button::new("cmd-palette-scope-btn")
                            .outline()
                            .xsmall()
                            .label(format!("{} ▾", eff_scope.label()))
                            .tooltip("Switch search scope (Tab / Shift+Tab)")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.dir_menu_open = false;
                                this.scope_menu_open = !this.scope_menu_open;
                                cx.notify();
                            })),
                    ),
            );

        // Optional enterpise-style Directory Scope bar (shown in Text scope or whenever a folder filter is active)
        let show_dir_bar = eff_scope == SearchScope::Text || self.text_dir_filter.is_some();
        if show_dir_bar {
            let dir_label = self
                .text_dir_filter
                .as_deref()
                .map(|d| format!("{d} ▾"))
                .unwrap_or_else(|| "Whole Project ▾".to_string());
            let mut dir_bar = div()
                .flex_none()
                .h(px(32.0))
                .px(px(14.0))
                .bg(theme.bg_tab)
                .border_b_1()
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
                        .gap(px(8.0))
                        .child(
                            Icon::new(IconName::Folder)
                                .xsmall()
                                .text_color(if self.text_dir_filter.is_some() {
                                    theme.accent
                                } else {
                                    theme.text_secondary
                                }),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_size(px(11.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.text_secondary)
                                .child("Directory:"),
                        )
                        .child(
                            Button::new("cmd-palette-dir-btn")
                                .outline()
                                .xsmall()
                                .label(dir_label)
                                .tooltip("Restrict text search to a specific project folder")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.scope_menu_open = false;
                                    this.dir_menu_open = !this.dir_menu_open;
                                    if this.dir_menu_open {
                                        this.dir_filter_input.update(cx, |inp, cx| {
                                            inp.set_value("", window, cx);
                                            inp.focus(window, cx);
                                        });
                                    }
                                    cx.notify();
                                })),
                        ),
                );

            let mut dir_actions = div()
                .flex_none()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .child(
                    Button::new("cmd-palette-dir-browse-btn")
                        .ghost()
                        .xsmall()
                        .icon(IconName::FolderOpen)
                        .label("Browse…")
                        .tooltip("Choose a directory filter from disk")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.browse_text_dir_dialog(cx);
                        })),
                );
            if self.text_dir_filter.is_some() {
                dir_actions = dir_actions.child(
                    Button::new("cmd-palette-dir-clear-btn")
                        .ghost()
                        .xsmall()
                        .icon(IconName::Close)
                        .label("Clear")
                        .tooltip("Clear directory filter")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.set_text_dir_filter(None, window, cx);
                        })),
                );
            }
            dir_bar = dir_bar.child(dir_actions);
            modal = modal.child(dir_bar);
        }

        // 2. intuitive Split-Pane Body (42% Results List | 58% Preview & Metadata)
        modal = modal
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_hidden()
                    .flex()
                    .flex_row()
                    .child(
                        div()
                            .w(px(355.0))
                            .flex_none()
                            .h_full()
                            .min_h_0()
                            .overflow_hidden()
                            .border_r_1()
                            .border_color(theme.border)
                            .flex()
                            .flex_col()
                            .child(list),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .min_h_0()
                            .overflow_hidden()
                            .flex()
                            .flex_col()
                            .child(right_pane),
                    ),
            )
            // 3. intuitive Bottom Action Bar
            .child(
                div()
                    .flex_none()
                    .h(px(36.0))
                    .px(px(14.0))
                    .bg(theme.bg_header)
                    .border_t_1()
                    .border_color(theme.border)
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
                            .child(
                                div()
                                    .w(px(18.0))
                                    .h(px(18.0))
                                    .rounded(px(4.0))
                                    .bg(theme.accent)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        Icon::new(IconName::Search)
                                            .xsmall()
                                            .text_color(rgb(0xffffff)),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme.text_primary)
                                    .child(format!("Search {}", eff_scope.label())),
                            )
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(theme.text_secondary)
                                    .child(format!("·  {index_status}")),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(10.0))
                            .child(action_hint(primary_verb, "↵", &theme))
                            .child(div().w(px(1.0)).h(px(12.0)).bg(theme.border))
                            .child(action_hint("Scope", "⇥", &theme))
                            .child(action_hint("Close", "Esc", &theme)),
                    ),
            );

        // Floating Scope Selector Popover (intuitive top-right dropdown)
        if self.scope_menu_open {
            let mut scope_menu = div()
                .id("command-palette-scope-menu")
                .occlude()
                .on_scroll(|_, _, cx| cx.stop_propagation())
                .on_mouse_down(gpui_kit::MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
                .absolute()
                .top(px(46.0))
                .right(px(14.0))
                .w(px(210.0))
                .p(px(5.0))
                .rounded(px(8.0))
                .bg(theme.bg_panel)
                .border_1()
                .border_color(theme.border_active_stack)
                .shadow_lg()
                .flex()
                .flex_col()
                .gap(px(2.0));

            for scope in SearchScope::ALL {
                let is_cur = scope == self.selected_scope;
                let prefix = scope.prefix_hint();
                let label = if prefix.is_empty() {
                    format!("{}  (Everything)", scope.label())
                } else {
                    format!("{}  ({prefix})", scope.label())
                };
                let mut btn = Button::new(SharedString::from(format!(
                    "cmd-palette-scope-opt-{}",
                    scope.label().to_ascii_lowercase()
                )))
                .xsmall()
                .w_full()
                .label(label.clone())
                .tooltip(format!("Filter Command Palette scope to {}", scope.label()));
                btn = if is_cur { btn.outline() } else { btn.ghost() };
                scope_menu = scope_menu.child(btn.on_click(cx.listener(
                    move |this, _, window, cx| {
                        this.set_scope(scope, window, cx);
                    },
                )));
            }
            modal = modal.child(scope_menu);
        }

        // Floating Directory Picker Popover (enterpise-style folder filter)
        if self.dir_menu_open {
            let dir_q = self.dir_filter_input.read(cx).value().to_string();
            let filtered_dirs = filter_indexed_dirs(&snap, &dir_q, 40);
            let active_file_dir: Option<String> = {
                let s = self.studio.read(cx);
                s.active_file_path
                    .as_ref()
                    .and_then(|p| p.parent())
                    .and_then(|parent| parent.strip_prefix(&s.project_root).ok())
                    .map(|p| p.to_string_lossy().replace('\\', "/"))
                    .and_then(|s| normalize_dir_filter(&s))
            };

            let mut dir_list = div()
                .id("command-palette-dir-list")
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(2.0));

            let is_whole = self.text_dir_filter.is_none();
            let mut whole_btn = Button::new("cmd-palette-dir-opt-all")
                .xsmall()
                .w_full()
                .label("Whole Project")
                .tooltip("Search across the entire workspace root");
            whole_btn = if is_whole {
                whole_btn.outline()
            } else {
                whole_btn.ghost()
            };
            dir_list = dir_list.child(
                div()
                    .flex_none()
                    .child(whole_btn.on_click(cx.listener(|this, _, window, cx| {
                        this.set_text_dir_filter(None, window, cx);
                    }))),
            );

            if let Some(cur_dir) = active_file_dir {
                let cur_dir_click = cur_dir.clone();
                dir_list = dir_list.child(
                    div().flex_none().child(
                        Button::new("cmd-palette-dir-opt-current")
                            .ghost()
                            .xsmall()
                            .w_full()
                            .icon(IconName::FolderOpen)
                            .label(format!("Current File Folder: {cur_dir}"))
                            .tooltip(format!("Restrict search to `{cur_dir}`"))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.set_text_dir_filter(Some(cur_dir_click.clone()), window, cx);
                            })),
                    ),
                );
            }

            for (idx, d) in filtered_dirs.into_iter().enumerate() {
                let d_owned = d.to_string();
                let d_click = d_owned.clone();
                let is_sel = self.text_dir_filter.as_deref() == Some(d);
                let mut btn = Button::new(SharedString::from(format!("cmd-palette-dir-opt-{idx}")))
                    .xsmall()
                    .w_full()
                    .label(d_owned.clone())
                    .tooltip(format!("Restrict search to `{d_owned}`"));
                btn = if is_sel { btn.outline() } else { btn.ghost() };
                dir_list = dir_list.child(
                    div().flex_none().child(btn.on_click(cx.listener(
                        move |this, _, window, cx| {
                            this.set_text_dir_filter(Some(d_click.clone()), window, cx);
                        },
                    ))),
                );
            }

            let dir_menu = div()
                .id("command-palette-dir-menu")
                .occlude()
                .on_scroll(|_, _, cx| cx.stop_propagation())
                .on_mouse_down(gpui_kit::MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
                .absolute()
                .top(px(80.0))
                .left(px(72.0))
                .w(px(360.0))
                .max_h(px(300.0))
                .p(px(6.0))
                .rounded(px(8.0))
                .bg(theme.bg_panel)
                .border_1()
                .border_color(theme.border_active_stack)
                .shadow_lg()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .flex_none()
                        .child(Input::new(&self.dir_filter_input).small()),
                )
                .child(dir_list);

            modal = modal.child(dir_menu);
        }

        tul_ui::modal_backdrop("command-palette-backdrop")
            .flex_col()
            .justify_start()
            .pt(px(56.0))
            .on_mouse_down(gpui_kit::MouseButton::Left, move |_, _, cx| {
                st_close.update(cx, |s, cx| s.close_command_palette(cx));
            })
            .child(modal)
            .into_any_element()
    }
}

fn file_badge_style(ext: &str) -> (&'static str, u32) {
    match ext {
        "rs" => ("RS", 0xf97316),
        "go" => ("GO", 0x06b6d4),
        "ts" | "tsx" | "mts" | "cts" => ("TS", 0x3b82f6),
        "js" | "jsx" | "mjs" | "cjs" => ("JS", 0xeab308),
        "py" => ("PY", 0x22c55e),
        "json" | "jsonc" => ("{}", 0xa855f7),
        "toml" | "yaml" | "yml" => ("CF", 0x64748b),
        "md" | "markdown" => ("MD", 0x38bdf8),
        "html" | "css" => ("UI", 0xec4899),
        "sh" | "bash" | "zsh" => ("SH", 0x10b981),
        _ => ("··", 0x64748b),
    }
}

fn symbol_badge_color(kind: SymbolKind) -> u32 {
    match kind {
        SymbolKind::Function => 0x60a5fa,
        SymbolKind::Struct | SymbolKind::Class => 0x34d399,
        SymbolKind::Enum => 0xfbbf24,
        SymbolKind::Trait | SymbolKind::Interface => 0xa78bfa,
        SymbolKind::Type => 0x22d3ee,
        SymbolKind::Const => 0xfb7185,
        SymbolKind::Module => 0x94a3b8,
    }
}

fn badge_chip(text: &str, color_hex: u32) -> impl IntoElement {
    div()
        .flex_none()
        .w(px(22.0))
        .h(px(20.0))
        .rounded(px(5.0))
        .bg(rgb(color_hex))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(9.5))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(0x0b0e14))
        .child(text.to_string())
}

fn render_result_row(
    entry: &PaletteEntry,
    settings: &crate::studio::settings::StudioSettings,
    selected: bool,
    theme: &TulTheme,
) -> gpui_kit::AnyElement {
    match entry {
        PaletteEntry::File {
            relative,
            ext,
            target_line,
            ..
        } => {
            let (badge, color) = file_badge_style(ext);
            let file_name = Path::new(relative)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(relative.as_str());
            let dir = Path::new(relative)
                .parent()
                .and_then(|p| p.to_str())
                .unwrap_or("");
            let title = match target_line {
                Some(l) => format!("{file_name}:{}", l + 1),
                None => file_name.to_string(),
            };
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(badge_chip(badge, color))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_x_hidden()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .font_weight(if selected {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(theme.text_primary)
                                .whitespace_nowrap()
                                .child(title),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_x_hidden()
                                .text_size(px(11.0))
                                .text_color(theme.text_secondary)
                                .whitespace_nowrap()
                                .truncate()
                                .child(dir.to_string()),
                        ),
                )
                .into_any_element()
        }
        PaletteEntry::Symbol {
            name,
            kind,
            relative,
            line,
            ..
        } => {
            let file_name = Path::new(relative)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(relative.as_str());
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(badge_chip(kind.badge(), symbol_badge_color(*kind)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_x_hidden()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .font_weight(if selected {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(theme.text_primary)
                                .whitespace_nowrap()
                                .truncate()
                                .child(name.clone()),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_size(px(10.5))
                                .text_color(theme.text_secondary)
                                .whitespace_nowrap()
                                .child(format!("{file_name}:{}", line + 1)),
                        ),
                )
                .into_any_element()
        }
        PaletteEntry::Text(m) => {
            let file_name = Path::new(&m.relative)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(m.relative.as_str());
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(badge_chip("≡", 0x94a3b8))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(1.0))
                        .child(
                            div()
                                .w_full()
                                .overflow_x_hidden()
                                .text_size(px(12.0))
                                .text_color(theme.text_primary)
                                .whitespace_nowrap()
                                .truncate()
                                .child(m.line_text.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(10.0))
                                .text_color(theme.text_secondary)
                                .whitespace_nowrap()
                                .truncate()
                                .child(format!("{file_name}:{}", m.line + 1)),
                        ),
                )
                .into_any_element()
        }
        PaletteEntry::RunConfiguration(cfg) => {
            let (badge, color) = match cfg.kind {
                RunConfigKind::Shell { .. } => ("▶", 0x34d399),
                RunConfigKind::Debug { .. } => ("🐞", 0xfb7185),
                RunConfigKind::DebugPlugin { .. } => ("🔌", 0xa78bfa),
                RunConfigKind::Compound { .. } => ("⚡", 0xfbbf24),
            };
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(badge_chip(badge, color))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_x_hidden()
                        .text_size(px(12.5))
                        .font_weight(if selected {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(theme.text_primary)
                        .whitespace_nowrap()
                        .truncate()
                        .child(cfg.name.clone()),
                )
                .into_any_element()
        }
        PaletteEntry::PluginCommand { label, command, .. } => div()
            .w_full()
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
                    .gap(px(8.0))
                    .child(
                        div()
                            .px(px(5.0))
                            .py(px(1.0))
                            .rounded(px(4.0))
                            .bg(theme.bg_tab)
                            .text_size(px(10.0))
                            .text_color(theme.text_secondary)
                            .child("Plugin"),
                    )
                    .child(
                        div()
                            .text_size(px(12.5))
                            .text_color(theme.text_primary)
                            .truncate()
                            .child(label.clone()),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(px(10.5))
                    .text_color(theme.text_secondary)
                    .child(command.clone()),
            )
            .into_any_element(),
        PaletteEntry::Command(spec) => {
            let shortcut = effective_shortcut(spec, settings).map(|s| format_shortcut_display(&s));
            let mut row = div()
                .w_full()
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
                        .gap(px(8.0))
                        .child(
                            Icon::new(spec.category.icon())
                                .small()
                                .text_color(if selected {
                                    theme.accent
                                } else {
                                    theme.text_secondary
                                }),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_x_hidden()
                                .text_size(px(12.5))
                                .font_weight(if selected {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(theme.text_primary)
                                .whitespace_nowrap()
                                .truncate()
                                .child(spec.title),
                        ),
                );
            if let Some(sc) = shortcut {
                row = row.child(
                    div()
                        .flex_none()
                        .px(px(5.0))
                        .py(px(1.5))
                        .rounded(px(4.0))
                        .bg(theme.bg_tab)
                        .border_1()
                        .border_color(theme.border)
                        .text_size(px(10.0))
                        .text_color(theme.text_secondary)
                        .child(sc),
                );
            }
            row.into_any_element()
        }
    }
}

fn render_detail_pane(
    entry: Option<&PaletteEntry>,
    preview: Option<&FilePreview>,
    settings: &crate::studio::settings::StudioSettings,
    theme: &TulTheme,
) -> gpui_kit::AnyElement {
    let Some(entry) = entry else {
        return div()
            .flex_1()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(12.0))
            .text_color(theme.text_secondary)
            .child("Select a result to inspect preview & metadata")
            .into_any_element();
    };

    match entry {
        PaletteEntry::File {
            relative,
            ext,
            target_line,
            ..
        } => {
            let (badge, color) = file_badge_style(ext);
            let file_name = Path::new(relative)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(relative.as_str())
                .to_string();
            let dir = Path::new(relative)
                .parent()
                .and_then(|p| p.to_str())
                .filter(|s| !s.is_empty())
                .unwrap_or(".")
                .to_string();
            render_file_detail_card(
                badge,
                color,
                file_name,
                dir,
                target_line.map(|l| format!("Line {}", l + 1)),
                None,
                preview,
                theme,
            )
        }
        PaletteEntry::Symbol {
            name,
            kind,
            relative,
            line,
            col,
            ..
        } => render_file_detail_card(
            kind.badge(),
            symbol_badge_color(*kind),
            name.clone(),
            relative.clone(),
            Some(format!("Line {} · Col {}", line + 1, col + 1)),
            Some(kind.label().to_string()),
            preview,
            theme,
        ),
        PaletteEntry::Text(m) => render_file_detail_card(
            "≡",
            0x60a5fa,
            Path::new(&m.relative)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(&m.relative)
                .to_string(),
            m.relative.clone(),
            Some(format!("Line {} · Col {}", m.line + 1, m.col + 1)),
            Some("Text Match".to_string()),
            preview,
            theme,
        ),
        PaletteEntry::PluginCommand {
            plugin_id,
            label,
            command,
        } => div()
            .flex_1()
            .size_full()
            .p(px(18.0))
            .flex()
            .flex_col()
            .justify_center()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .text_size(px(14.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text_primary)
                    .child(label.clone()),
            )
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(theme.text_secondary)
                    .child(format!("{plugin_id} · {command}")),
            )
            .into_any_element(),
        PaletteEntry::Command(spec) => {
            let shortcut = effective_shortcut(spec, settings)
                .map(|s| format_shortcut_display(&s))
                .unwrap_or_else(|| "Unbound".to_string());
            div()
                .flex_1()
                .size_full()
                .p(px(18.0))
                .flex()
                .flex_col()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(10.0))
                        .pt(px(26.0))
                        .child(
                            div()
                                .w(px(56.0))
                                .h(px(56.0))
                                .rounded(px(14.0))
                                .bg(theme.bg_tab_active)
                                .border_1()
                                .border_color(theme.border_active_stack)
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    Icon::new(spec.category.icon())
                                        .large()
                                        .text_color(theme.accent),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(15.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text_primary)
                                .child(spec.title),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(theme.text_secondary)
                                .child(spec.keywords.join(" · ")),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(metadata_header("Metadata", theme))
                        .child(metadata_row("Command ID", spec.id.to_string(), theme))
                        .child(metadata_row(
                            "Category",
                            spec.category.label().to_string(),
                            theme,
                        ))
                        .child(metadata_row("Shortcut", shortcut, theme)),
                )
                .into_any_element()
        }
        PaletteEntry::RunConfiguration(cfg) => {
            let (kind_label, detail) = match &cfg.kind {
                RunConfigKind::Shell { program, args, .. } => (
                    "Shell Command",
                    format!("{program} {}", args.join(" ")).trim().to_string(),
                ),
                RunConfigKind::Debug { binary, args, .. } => (
                    "Debug Target",
                    format!("{binary} {}", args.join(" ")).trim().to_string(),
                ),
                RunConfigKind::DebugPlugin {
                    plugin_id,
                    mode,
                    sandbox_host,
                } => (
                    "Plugin Debug",
                    format!(
                        "{plugin_id} · {mode}{}",
                        if *sandbox_host { " (Sandbox Host)" } else { "" }
                    ),
                ),
                RunConfigKind::Compound { configs, parallel } => (
                    if *parallel {
                        "Compound (Parallel)"
                    } else {
                        "Compound (Sequential)"
                    },
                    configs.join(" → "),
                ),
            };
            div()
                .flex_1()
                .size_full()
                .p(px(18.0))
                .flex()
                .flex_col()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(10.0))
                        .pt(px(28.0))
                        .child(
                            div()
                                .w(px(56.0))
                                .h(px(56.0))
                                .rounded(px(14.0))
                                .bg(theme.bg_tab_active)
                                .border_1()
                                .border_color(theme.border_active_stack)
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(Icon::new(IconName::Play).large().text_color(theme.accent)),
                        )
                        .child(
                            div()
                                .text_size(px(15.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text_primary)
                                .child(cfg.name.clone()),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(metadata_header("Run Configuration", theme))
                        .child(metadata_row("ID", cfg.id.clone(), theme))
                        .child(metadata_row("Type", kind_label.to_string(), theme))
                        .child(metadata_row("Target", detail, theme)),
                )
                .into_any_element()
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_file_detail_card(
    badge: &str,
    badge_color: u32,
    title: String,
    where_path: String,
    location_opt: Option<String>,
    kind_opt: Option<String>,
    preview: Option<&FilePreview>,
    theme: &TulTheme,
) -> gpui_kit::AnyElement {
    // Top section: live code snippet preview (or binary emblem)
    let mut code_box = div()
        .flex_1()
        .min_h_0()
        .w_full()
        .rounded(px(8.0))
        .bg(theme.bg_base)
        .border_1()
        .border_color(theme.border)
        .p(px(8.0))
        .overflow_hidden()
        .flex()
        .flex_col()
        .gap(px(1.0));

    if let Some(prev) = preview {
        if prev.is_binary {
            code_box = code_box
                .items_center()
                .justify_center()
                .child(
                    div()
                        .w(px(54.0))
                        .h(px(54.0))
                        .rounded(px(12.0))
                        .bg(rgb(badge_color))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(20.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(0x0b0e14))
                        .child(badge.to_string()),
                )
                .child(
                    div()
                        .pt(px(8.0))
                        .text_size(px(11.5))
                        .text_color(theme.text_secondary)
                        .child("Binary file — no text preview"),
                );
        } else if prev.lines.is_empty() {
            code_box = code_box.items_center().justify_center().child(
                div()
                    .text_size(px(11.5))
                    .text_color(theme.text_secondary)
                    .child("Empty file"),
            );
        } else {
            for (line_no, text) in &prev.lines {
                let is_hi = prev.highlight_line == Some(*line_no);
                code_box = code_box.child(
                    div()
                        .w_full()
                        .px(px(4.0))
                        .py(px(1.0))
                        .rounded(px(3.0))
                        .bg(if is_hi {
                            theme.bg_tab_active
                        } else {
                            rgba(0x00000000).into()
                        })
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex_none()
                                .w(px(34.0))
                                .text_right()
                                .text_size(px(10.5))
                                .text_color(if is_hi {
                                    theme.accent
                                } else {
                                    theme.text_secondary
                                })
                                .child(format!("{line_no}")),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_x_hidden()
                                .whitespace_nowrap()
                                .truncate()
                                .text_size(px(11.0))
                                .text_color(theme.text_primary)
                                .child(text.clone()),
                        ),
                );
            }
        }
    } else {
        code_box = code_box.items_center().justify_center().child(
            div()
                .text_size(px(11.5))
                .text_color(theme.text_secondary)
                .child("Loading preview…"),
        );
    }

    // Bottom section: intuitive Metadata key/value table
    let mut meta = div()
        .flex_none()
        .pt(px(10.0))
        .flex()
        .flex_col()
        .gap(px(1.0))
        .child(metadata_header("Metadata", theme))
        .child(metadata_row("Name", title, theme))
        .child(metadata_row("Where", where_path, theme));

    if let Some(kind) = kind_opt {
        meta = meta.child(metadata_row("Kind", kind, theme));
    }
    if let Some(loc) = location_opt {
        meta = meta.child(metadata_row("Location", loc, theme));
    }
    if let Some(prev) = preview {
        meta = meta
            .child(metadata_row("Language", prev.language.clone(), theme))
            .child(metadata_row(
                "Size",
                format!(
                    "{} · {} lines",
                    format_bytes(prev.size_bytes),
                    prev.total_lines
                ),
                theme,
            ))
            .child(metadata_row("Modified", prev.modified_label.clone(), theme));
    }

    div()
        .flex_1()
        .size_full()
        .p(px(14.0))
        .flex()
        .flex_col()
        .child(code_box)
        .child(meta)
        .into_any_element()
}

fn metadata_header(label: &str, theme: &TulTheme) -> impl IntoElement {
    div()
        .pb(px(4.0))
        .text_size(px(11.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.text_secondary)
        .child(label.to_string())
}

fn metadata_row(key: &str, value: String, theme: &TulTheme) -> impl IntoElement {
    div()
        .w_full()
        .py(px(4.0))
        .border_t_1()
        .border_color(theme.border)
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .child(
            div()
                .flex_none()
                .text_size(px(11.5))
                .text_color(theme.text_secondary)
                .child(key.to_string()),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_right()
                .overflow_x_hidden()
                .whitespace_nowrap()
                .truncate()
                .text_size(px(11.5))
                .text_color(theme.text_primary)
                .child(value),
        )
}

fn action_hint(label: &str, kbd: &str, theme: &TulTheme) -> impl IntoElement {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(5.0))
        .child(
            div()
                .text_size(px(11.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.text_primary)
                .child(label.to_string()),
        )
        .child(
            div()
                .px(px(5.0))
                .py(px(1.5))
                .rounded(px(4.0))
                .bg(theme.bg_tab)
                .border_1()
                .border_color(theme.border)
                .text_size(px(10.0))
                .text_color(theme.text_secondary)
                .child(kbd.to_string()),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_filters_commands_and_files_with_prefixes() {
        let files = vec![
            (
                "crates/tul-studio/src/main.rs".to_string(),
                PathBuf::from("/repo/crates/tul-studio/src/main.rs"),
            ),
            (
                "crates/tul-studio/src/studio/settings.rs".to_string(),
                PathBuf::from("/repo/crates/tul-studio/src/studio/settings.rs"),
            ),
        ];

        let cmds_only = filter_palette_entries(">debug", &files);
        assert!(!cmds_only.is_empty());
        assert!(cmds_only
            .iter()
            .all(|e| matches!(e, PaletteEntry::Command(_))));

        let files_only = filter_palette_entries("@settings", &files);
        assert_eq!(files_only.len(), 1);
        assert!(matches!(
            &files_only[0],
            PaletteEntry::File { relative, .. } if relative.ends_with("settings.rs")
        ));

        let mixed = filter_palette_entries("settings", &files);
        assert!(mixed.iter().any(|e| matches!(e, PaletteEntry::Command(_))));
        assert!(mixed.iter().any(|e| matches!(e, PaletteEntry::File { .. })));
    }

    #[test]
    fn search_everywhere_prioritizes_exact_matches_over_type() {
        use crate::studio::search::{IndexedFile, IndexedSymbol};
        let mut snap = IndexSnapshot {
            root: PathBuf::from("/repo"),
            files: Vec::new(),
            dirs: Vec::new(),
            symbols: Vec::new(),
            files_ready: true,
            symbols_ready: true,
        };
        snap.files.push(IndexedFile {
            relative: "src/foo_bar_extra.rs".to_string(),
            abs_path: PathBuf::from("/repo/src/foo_bar_extra.rs"),
            file_name_start: 4,
            ext: "rs".to_string(),
        });
        snap.symbols.push(IndexedSymbol {
            name: "alpha_helper".to_string(),
            kind: SymbolKind::Function,
            file_idx: 0,
            line: 10,
            col: 1,
        });
        let text_hits = vec![TextMatch {
            relative: "src/foo_bar_extra.rs".to_string(),
            abs_path: PathBuf::from("/repo/src/foo_bar_extra.rs"),
            line: 42,
            col: 0,
            line_text: "foo".to_string(),
        }];
        let entries = build_search_entries(SearchScope::All, "foo", &snap, &text_hits, &[]);
        assert!(
            matches!(&entries[0], PaletteEntry::Text(m) if m.line_text == "foo"),
            "exact text match must rank before fuzzy/prefix file match"
        );
    }
}
