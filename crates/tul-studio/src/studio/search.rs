use std::collections::VecDeque;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::studio::lsp::completions::fuzzy_score;
use crate::studio::lsp::language_for_path;

const MAX_INDEXED_FILES: usize = 50_000;
const MAX_SYMBOL_FILE_BYTES: u64 = 512 * 1024;
const MAX_TEXT_SEARCH_FILE_BYTES: u64 = 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SearchScope {
    All,
    Files,
    Symbols,
    Text,
    Actions,
}

impl SearchScope {
    pub const ALL: [SearchScope; 5] = [
        SearchScope::All,
        SearchScope::Files,
        SearchScope::Symbols,
        SearchScope::Text,
        SearchScope::Actions,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Files => "Files",
            Self::Symbols => "Symbols",
            Self::Text => "Text",
            Self::Actions => "Actions",
        }
    }

    pub fn placeholder(self) -> &'static str {
        match self {
            Self::All => "Search Everywhere — files, symbols, text, actions…",
            Self::Files => "Search project files (supports file:line)…",
            Self::Symbols => "Search functions, structs, traits, types…",
            Self::Text => "Find text across project files…",
            Self::Actions => "Search commands, panels, run configurations…",
        }
    }

    pub fn prefix_hint(self) -> &'static str {
        match self {
            Self::All => "",
            Self::Files => "@",
            Self::Symbols => "#",
            Self::Text => "/",
            Self::Actions => ">",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::All => Self::Files,
            Self::Files => Self::Symbols,
            Self::Symbols => Self::Text,
            Self::Text => Self::Actions,
            Self::Actions => Self::All,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            Self::All => Self::Actions,
            Self::Files => Self::All,
            Self::Symbols => Self::Files,
            Self::Text => Self::Symbols,
            Self::Actions => Self::Text,
        }
    }

    /// Resolves effective `(scope, stripped_query)` if the user typed an explicit prefix
    /// (`@` Files, `#` Symbols, `/` Text, `>` Actions), otherwise keeps `selected_scope`.
    pub fn resolve_query<'a>(selected_scope: Self, raw_query: &'a str) -> (Self, &'a str) {
        let trimmed = raw_query.trim();
        if let Some(q) = trimmed.strip_prefix('>') {
            return (Self::Actions, q.trim());
        }
        if let Some(q) = trimmed.strip_prefix('@') {
            return (Self::Files, q.trim());
        }
        if let Some(q) = trimmed.strip_prefix('#') {
            return (Self::Symbols, q.trim());
        }
        if let Some(q) = trimmed.strip_prefix('/') {
            return (Self::Text, q.trim());
        }
        (selected_scope, trimmed)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SymbolKind {
    Function,
    Struct,
    Enum,
    Trait,
    Type,
    Interface,
    Class,
    Const,
    Module,
}

impl SymbolKind {
    pub fn badge(self) -> &'static str {
        match self {
            Self::Function => "fn",
            Self::Struct => "S",
            Self::Enum => "E",
            Self::Trait => "T",
            Self::Type => "ty",
            Self::Interface => "I",
            Self::Class => "C",
            Self::Const => "K",
            Self::Module => "mod",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Function => "Function",
            Self::Struct => "Struct",
            Self::Enum => "Enum",
            Self::Trait => "Trait",
            Self::Type => "Type Alias",
            Self::Interface => "Interface",
            Self::Class => "Class",
            Self::Const => "Constant",
            Self::Module => "Module",
        }
    }
}

#[derive(Clone, Debug)]
pub struct IndexedFile {
    pub relative: String,
    pub abs_path: PathBuf,
    pub file_name_start: usize,
    pub ext: String,
}

impl IndexedFile {
    pub fn file_name(&self) -> &str {
        &self.relative[self.file_name_start..]
    }

    pub fn dir_path(&self) -> &str {
        if self.file_name_start == 0 {
            "."
        } else {
            self.relative[..self.file_name_start].trim_end_matches('/')
        }
    }
}

#[derive(Clone, Debug)]
pub struct IndexedSymbol {
    pub name: String,
    pub kind: SymbolKind,
    pub file_idx: u32,
    /// 0-based line number.
    pub line: u32,
    /// 0-based column number.
    pub col: u16,
}

#[derive(Clone, Debug)]
pub struct TextMatch {
    pub relative: String,
    pub abs_path: PathBuf,
    /// 0-based line number.
    pub line: u32,
    /// 0-based column number.
    pub col: u16,
    pub line_text: String,
}

#[derive(Clone, Debug)]
pub struct FilePreview {
    pub abs_path: PathBuf,
    pub relative: String,
    pub language: String,
    pub size_bytes: u64,
    pub total_lines: usize,
    pub modified_label: String,
    /// `(1-based line_number, line_text)`
    pub lines: Vec<(usize, String)>,
    /// 1-based highlighted line number, if jumping to a symbol or text match.
    pub highlight_line: Option<usize>,
    pub is_binary: bool,
}

#[derive(Clone, Debug)]
pub struct IndexSnapshot {
    pub root: PathBuf,
    pub files: Vec<IndexedFile>,
    pub dirs: Vec<String>,
    pub symbols: Vec<IndexedSymbol>,
    pub files_ready: bool,
    pub symbols_ready: bool,
}

impl IndexSnapshot {
    fn empty(root: PathBuf) -> Self {
        Self {
            root,
            files: Vec::new(),
            dirs: Vec::new(),
            symbols: Vec::new(),
            files_ready: false,
            symbols_ready: false,
        }
    }
}

/// Lightweight root `.gitignore` matcher (zero external dependencies).
#[derive(Default)]
struct GitIgnoreRules {
    exact_names: Vec<String>,
    dir_names: Vec<String>,
    suffixes: Vec<String>,
    prefixes: Vec<String>,
}

impl GitIgnoreRules {
    fn load(root: &Path) -> Self {
        let mut rules = Self::default();
        let Ok(raw) = fs::read_to_string(root.join(".gitignore")) else {
            return rules;
        };
        for line in raw.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with('!') {
                continue;
            }
            let pat = trimmed.trim_start_matches("./");
            if let Some(dir) = pat.strip_suffix('/') {
                let d = dir.trim_start_matches('/');
                if !d.is_empty() && !d.contains('*') {
                    rules.dir_names.push(d.to_string());
                }
            } else if let Some(suf) = pat.strip_prefix('*') {
                if !suf.is_empty() && !suf.contains('*') {
                    rules.suffixes.push(suf.to_string());
                }
            } else if let Some(pre) = pat.strip_suffix('*') {
                let p = pre.trim_start_matches('/');
                if !p.is_empty() && !p.contains('*') {
                    rules.prefixes.push(p.to_string());
                }
            } else if !pat.contains('*') {
                rules.exact_names.push(pat.trim_start_matches('/').to_string());
            }
        }
        rules
    }

    fn is_ignored(&self, rel: &str, name: &str, is_dir: bool) -> bool {
        if is_dir
            && self
                .dir_names
                .iter()
                .any(|d| d == name || d == rel || rel.ends_with(&format!("/{d}")))
        {
            return true;
        }
        if self.exact_names.iter().any(|e| e == name || e == rel) {
            return true;
        }
        if self.suffixes.iter().any(|s| name.ends_with(s)) {
            return true;
        }
        if self.prefixes.iter().any(|p| rel.starts_with(p) || name.starts_with(p)) {
            return true;
        }
        false
    }
}

fn should_skip_dir(name: &str) -> bool {
    matches!(
        name,
        ".git"
            | "target"
            | "node_modules"
            | ".cargo"
            | ".idea"
            | ".vscode"
            | "dist"
            | "build"
            | ".venv"
            | "__pycache__"
            | "vendor"
            | ".next"
    )
}

fn is_symbol_source_ext(ext: &str) -> bool {
    matches!(
        ext,
        "rs" | "go" | "ts" | "tsx" | "mts" | "cts" | "js" | "jsx" | "mjs" | "cjs" | "py" | "c"
            | "h" | "cc" | "cpp" | "hpp" | "java" | "kt" | "swift" | "zig"
    )
}

/// Parses `path/to/file.rs:123` into `("path/to/file.rs", Some(122))` (0-based line).
pub fn parse_file_line_query(query: &str) -> (&str, Option<u32>) {
    let trimmed = query.trim();
    if let Some((left, right)) = trimmed.rsplit_once(':')
        && !left.is_empty()
        && !right.is_empty()
        && let Ok(line1) = right.parse::<u32>()
    {
        return (left.trim(), Some(line1.saturating_sub(1)));
    }
    (trimmed, None)
}

pub struct ProjectSearchIndex {
    snapshot: RwLock<Arc<IndexSnapshot>>,
    index_epoch: AtomicU64,
    wake_tx: async_channel::Sender<()>,
    wake_rx: async_channel::Receiver<()>,
}

impl ProjectSearchIndex {
    pub fn new(root: PathBuf) -> Arc<Self> {
        let (wake_tx, wake_rx) = async_channel::bounded(1);
        Arc::new(Self {
            snapshot: RwLock::new(Arc::new(IndexSnapshot::empty(root))),
            index_epoch: AtomicU64::new(0),
            wake_tx,
            wake_rx,
        })
    }

    pub fn snapshot(&self) -> Arc<IndexSnapshot> {
        self.snapshot
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn wake_receiver(&self) -> async_channel::Receiver<()> {
        self.wake_rx.clone()
    }

    /// Starts a two-phase background index for `root`:
    /// Phase 1 (fast BFS `readdir`, no `stat()`) publishes `files_ready = true`;
    /// Phase 2 (parallel byte-prefix symbol scan across worker threads) publishes `symbols_ready = true`.
    /// Any in-flight prior index is cancelled immediately via `index_epoch`.
    pub fn start_indexing(self: &Arc<Self>, root: PathBuf) {
        let epoch = self.index_epoch.fetch_add(1, Ordering::SeqCst) + 1;
        {
            let mut snap = self.snapshot.write().unwrap_or_else(|e| e.into_inner());
            *snap = Arc::new(IndexSnapshot::empty(root.clone()));
        }
        let _ = self.wake_tx.try_send(());

        let this = Arc::clone(self);
        std::thread::Builder::new()
            .name("tul-search-index".to_string())
            .spawn(move || {
                // Phase 1: fast file & directory walk (no per-file stat syscalls).
                let (files, dirs) =
                    collect_indexed_files(&root, MAX_INDEXED_FILES, &this.index_epoch, epoch);
                if this.index_epoch.load(Ordering::Acquire) != epoch {
                    return;
                }
                let phase1 = Arc::new(IndexSnapshot {
                    root: root.clone(),
                    files: files.clone(),
                    dirs: dirs.clone(),
                    symbols: Vec::new(),
                    files_ready: true,
                    symbols_ready: false,
                });
                {
                    let mut snap = this.snapshot.write().unwrap_or_else(|e| e.into_inner());
                    *snap = phase1;
                }
                let _ = this.wake_tx.try_send(());

                // Phase 2: parallel symbol extraction across bounded worker pool.
                let symbols = extract_project_symbols(&files, &this.index_epoch, epoch);
                if this.index_epoch.load(Ordering::Acquire) != epoch {
                    return;
                }
                let phase2 = Arc::new(IndexSnapshot {
                    root,
                    files,
                    dirs,
                    symbols,
                    files_ready: true,
                    symbols_ready: true,
                });
                {
                    let mut snap = this.snapshot.write().unwrap_or_else(|e| e.into_inner());
                    *snap = phase2;
                }
                let _ = this.wake_tx.try_send(());
            })
            .ok();
    }

    /// Incrementally re-parses symbols for a single saved file (`<0.2ms` typical)
    /// without re-walking the workspace.
    pub fn reindex_file(&self, abs_path: &Path) {
        let current = self.snapshot();
        let Some((file_idx, file)) = current
            .files
            .iter()
            .enumerate()
            .find(|(_, f)| f.abs_path == abs_path)
        else {
            return;
        };
        if !is_symbol_source_ext(&file.ext) {
            return;
        }
        let new_syms = extract_file_symbols(file_idx as u32, &file.abs_path, &file.ext);
        let mut updated_syms: Vec<IndexedSymbol> = current
            .symbols
            .iter()
            .filter(|s| s.file_idx != file_idx as u32)
            .cloned()
            .collect();
        updated_syms.extend(new_syms);

        let next = Arc::new(IndexSnapshot {
            root: current.root.clone(),
            files: current.files.clone(),
            dirs: current.dirs.clone(),
            symbols: updated_syms,
            files_ready: current.files_ready,
            symbols_ready: current.symbols_ready,
        });
        {
            let mut snap = self.snapshot.write().unwrap_or_else(|e| e.into_inner());
            *snap = next;
        }
        let _ = self.wake_tx.try_send(());
    }
}

fn collect_indexed_files(
    root: &Path,
    limit: usize,
    epoch_ref: &AtomicU64,
    my_epoch: u64,
) -> (Vec<IndexedFile>, Vec<String>) {
    let mut results = Vec::new();
    let mut dirs = Vec::new();
    if !root.is_dir() {
        return (results, dirs);
    }
    let gitignore = GitIgnoreRules::load(root);
    let mut queue = VecDeque::new();
    queue.push_back(root.to_path_buf());

    while let Some(dir) = queue.pop_front() {
        if results.len() >= limit || epoch_ref.load(Ordering::Acquire) != my_epoch {
            break;
        }
        let Ok(read_dir) = fs::read_dir(&dir) else {
            continue;
        };
        let mut entries: Vec<_> = read_dir.flatten().collect();
        entries.sort_by_key(|e| e.file_name());

        for entry in entries {
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            let path = entry.path();
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");

            if ft.is_dir() {
                if !should_skip_dir(&name_str) && !gitignore.is_ignored(&rel, &name_str, true) {
                    if !rel.is_empty() {
                        dirs.push(rel);
                    }
                    queue.push_back(path);
                }
            } else if ft.is_file()
                && name_str != ".DS_Store"
                && !gitignore.is_ignored(&rel, &name_str, false)
            {
                let file_name_start = rel.rfind('/').map(|i| i + 1).unwrap_or(0);
                let ext = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|s| s.to_ascii_lowercase())
                    .unwrap_or_default();
                results.push(IndexedFile {
                    relative: rel,
                    abs_path: path,
                    file_name_start,
                    ext,
                });
                if results.len() >= limit {
                    break;
                }
            }
        }
    }

    results.sort_by(|a, b| a.relative.cmp(&b.relative));
    dirs.sort();
    dirs.dedup();
    (results, dirs)
}

fn extract_project_symbols(
    files: &[IndexedFile],
    epoch_ref: &AtomicU64,
    my_epoch: u64,
) -> Vec<IndexedSymbol> {
    let source_indices: Vec<usize> = files
        .iter()
        .enumerate()
        .filter(|(_, f)| is_symbol_source_ext(&f.ext))
        .map(|(i, _)| i)
        .collect();
    if source_indices.is_empty() {
        return Vec::new();
    }

    let workers = std::thread::available_parallelism()
        .map(|n| (n.get() / 2).clamp(1, 4))
        .unwrap_or(2)
        .min(source_indices.len());

    let chunk_size = source_indices.len().div_ceil(workers);
    std::thread::scope(|scope| {
        let mut handles = Vec::with_capacity(workers);
        for chunk in source_indices.chunks(chunk_size) {
            handles.push(scope.spawn(move || {
                let mut local = Vec::new();
                for &idx in chunk {
                    if epoch_ref.load(Ordering::Acquire) != my_epoch {
                        break;
                    }
                    let f = &files[idx];
                    local.extend(extract_file_symbols(idx as u32, &f.abs_path, &f.ext));
                }
                local
            }));
        }
        let mut all = Vec::new();
        for h in handles {
            if let Ok(part) = h.join() {
                all.extend(part);
            }
        }
        all
    })
}

pub fn extract_file_symbols(file_idx: u32, path: &Path, ext: &str) -> Vec<IndexedSymbol> {
    let Ok(meta) = fs::metadata(path) else {
        return Vec::new();
    };
    if meta.len() > MAX_SYMBOL_FILE_BYTES {
        return Vec::new();
    }
    let Ok(content) = fs::read_to_string(path) else {
        return Vec::new();
    };
    extract_symbols_from_str(file_idx, ext, &content)
}

pub fn extract_symbols_from_str(file_idx: u32, ext: &str, content: &str) -> Vec<IndexedSymbol> {
    let mut out = Vec::new();
    for (line_idx, raw_line) in content.lines().enumerate() {
        let trimmed = raw_line.trim_start();
        if trimmed.is_empty()
            || trimmed.starts_with("//")
            || trimmed.starts_with('#')
            || trimmed.starts_with("/*")
            || trimmed.starts_with('*')
        {
            continue;
        }
        let indent = (raw_line.len() - trimmed.len()) as u16;
        let parsed = match ext {
            "rs" => parse_rust_symbol(trimmed),
            "go" => parse_go_symbol(trimmed),
            "ts" | "tsx" | "mts" | "cts" | "js" | "jsx" | "mjs" | "cjs" => {
                parse_ts_symbol(trimmed)
            }
            "py" => parse_python_symbol(trimmed),
            _ => parse_generic_symbol(trimmed),
        };
        if let Some((kind, name)) = parsed {
            out.push(IndexedSymbol {
                name: name.to_string(),
                kind,
                file_idx,
                line: line_idx as u32,
                col: indent,
            });
        }
    }
    out
}

fn take_ident(s: &str) -> Option<&str> {
    let s = s.trim_start();
    let end = s
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .unwrap_or(s.len());
    if end == 0 {
        return None;
    }
    let ident = &s[..end];
    if ident.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        return None;
    }
    Some(ident)
}

fn strip_rust_vis(mut s: &str) -> &str {
    if let Some(rest) = s.strip_prefix("pub") {
        if rest.starts_with('(') {
            if let Some(close) = rest.find(')') {
                s = rest[close + 1..].trim_start();
            }
        } else if rest.starts_with(char::is_whitespace) {
            s = rest.trim_start();
        }
    }
    for kw in ["default ", "async ", "unsafe ", "const ", "extern \"C\" "] {
        if let Some(rest) = s.strip_prefix(kw) {
            s = rest.trim_start();
        }
    }
    s
}

fn parse_rust_symbol(trimmed: &str) -> Option<(SymbolKind, &str)> {
    let s = strip_rust_vis(trimmed);
    if let Some(rest) = s.strip_prefix("fn ") {
        return take_ident(rest).map(|n| (SymbolKind::Function, n));
    }
    if let Some(rest) = s.strip_prefix("struct ") {
        return take_ident(rest).map(|n| (SymbolKind::Struct, n));
    }
    if let Some(rest) = s.strip_prefix("enum ") {
        return take_ident(rest).map(|n| (SymbolKind::Enum, n));
    }
    if let Some(rest) = s.strip_prefix("trait ") {
        return take_ident(rest).map(|n| (SymbolKind::Trait, n));
    }
    if let Some(rest) = s.strip_prefix("type ") {
        return take_ident(rest).map(|n| (SymbolKind::Type, n));
    }
    if let Some(rest) = s.strip_prefix("mod ") {
        return take_ident(rest).map(|n| (SymbolKind::Module, n));
    }
    if trimmed.starts_with("pub const ") || trimmed.starts_with("const ") {
        let after = trimmed
            .strip_prefix("pub const ")
            .or_else(|| trimmed.strip_prefix("const "))?;
        return take_ident(after).map(|n| (SymbolKind::Const, n));
    }
    None
}

fn parse_go_symbol(trimmed: &str) -> Option<(SymbolKind, &str)> {
    if let Some(rest) = trimmed.strip_prefix("func ") {
        let rest = rest.trim_start();
        let after_recv = if rest.starts_with('(') {
            rest.find(')').map(|i| rest[i + 1..].trim_start())?
        } else {
            rest
        };
        return take_ident(after_recv).map(|n| (SymbolKind::Function, n));
    }
    if let Some(rest) = trimmed.strip_prefix("type ") {
        let name = take_ident(rest)?;
        let tail = rest[name.len()..].trim_start();
        let kind = if tail.starts_with("struct") {
            SymbolKind::Struct
        } else if tail.starts_with("interface") {
            SymbolKind::Interface
        } else {
            SymbolKind::Type
        };
        return Some((kind, name));
    }
    None
}

fn parse_ts_symbol(trimmed: &str) -> Option<(SymbolKind, &str)> {
    let mut s = trimmed;
    for kw in ["export ", "default ", "declare ", "async ", "abstract "] {
        if let Some(rest) = s.strip_prefix(kw) {
            s = rest.trim_start();
        }
    }
    if let Some(rest) = s.strip_prefix("function ") {
        return take_ident(rest).map(|n| (SymbolKind::Function, n));
    }
    if let Some(rest) = s.strip_prefix("class ") {
        return take_ident(rest).map(|n| (SymbolKind::Class, n));
    }
    if let Some(rest) = s.strip_prefix("interface ") {
        return take_ident(rest).map(|n| (SymbolKind::Interface, n));
    }
    if let Some(rest) = s.strip_prefix("enum ") {
        return take_ident(rest).map(|n| (SymbolKind::Enum, n));
    }
    if let Some(rest) = s.strip_prefix("type ") {
        return take_ident(rest).map(|n| (SymbolKind::Type, n));
    }
    None
}

fn parse_python_symbol(trimmed: &str) -> Option<(SymbolKind, &str)> {
    let s = trimmed.strip_prefix("async ").unwrap_or(trimmed);
    if let Some(rest) = s.strip_prefix("def ") {
        return take_ident(rest).map(|n| (SymbolKind::Function, n));
    }
    if let Some(rest) = s.strip_prefix("class ") {
        return take_ident(rest).map(|n| (SymbolKind::Class, n));
    }
    None
}

fn parse_generic_symbol(trimmed: &str) -> Option<(SymbolKind, &str)> {
    for (prefix, kind) in [
        ("fn ", SymbolKind::Function),
        ("func ", SymbolKind::Function),
        ("class ", SymbolKind::Class),
        ("struct ", SymbolKind::Struct),
        ("enum ", SymbolKind::Enum),
        ("interface ", SymbolKind::Interface),
    ] {
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            return take_ident(rest).map(|n| (kind, n));
        }
    }
    None
}

pub fn search_files<'a>(
    snap: &'a IndexSnapshot,
    raw_query: &str,
    limit: usize,
) -> Vec<(&'a IndexedFile, Option<u32>)> {
    let (query, target_line) = parse_file_line_query(raw_query);
    if query.is_empty() {
        return snap
            .files
            .iter()
            .take(limit)
            .map(|f| (f, target_line))
            .collect();
    }
    let mut scored: Vec<(i32, &'a IndexedFile)> = Vec::new();
    for f in &snap.files {
        let best = match (
            fuzzy_score(query, f.file_name()),
            fuzzy_score(query, &f.relative),
        ) {
            (Some(n), Some(p)) => Some((n + 500).max(p)),
            (Some(n), None) => Some(n + 500),
            (None, Some(p)) => Some(p),
            (None, None) => None,
        };
        if let Some(s) = best {
            scored.push((s, f));
        }
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.relative.cmp(&b.1.relative)));
    scored
        .into_iter()
        .take(limit)
        .map(|(_, f)| (f, target_line))
        .collect()
}

pub fn search_symbols<'a>(
    snap: &'a IndexSnapshot,
    query: &str,
    limit: usize,
) -> Vec<(&'a IndexedSymbol, &'a IndexedFile)> {
    let q = query.trim();
    if q.is_empty() {
        return snap
            .symbols
            .iter()
            .take(limit)
            .filter_map(|s| snap.files.get(s.file_idx as usize).map(|f| (s, f)))
            .collect();
    }
    let mut scored: Vec<(i32, &'a IndexedSymbol, &'a IndexedFile)> = Vec::new();
    for sym in &snap.symbols {
        if let Some(score) = fuzzy_score(q, &sym.name)
            && let Some(file) = snap.files.get(sym.file_idx as usize)
        {
            let exact_bonus = if sym.name.eq_ignore_ascii_case(q) {
                1000
            } else {
                0
            };
            scored.push((score + exact_bonus, sym, file));
        }
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
    scored
        .into_iter()
        .take(limit)
        .map(|(_, s, f)| (s, f))
        .collect()
}

pub fn normalize_dir_filter(raw: &str) -> Option<String> {
    let cleaned = raw
        .trim()
        .replace('\\', "/")
        .trim_start_matches("./")
        .trim_start_matches('/')
        .trim_end_matches('/')
        .to_string();
    if cleaned.is_empty() || cleaned == "." {
        None
    } else {
        Some(cleaned)
    }
}

pub fn filter_indexed_dirs<'a>(
    snap: &'a IndexSnapshot,
    query: &str,
    limit: usize,
) -> Vec<&'a str> {
    let q = query.trim();
    if q.is_empty() {
        return snap.dirs.iter().take(limit).map(|s| s.as_str()).collect();
    }
    let mut scored: Vec<(i32, &'a str)> = snap
        .dirs
        .iter()
        .filter_map(|d| {
            let name = d.rsplit('/').next().unwrap_or(d.as_str());
            let score = match (fuzzy_score(q, name), fuzzy_score(q, d)) {
                (Some(a), Some(b)) => Some((a + 300).max(b)),
                (Some(a), None) => Some(a + 300),
                (None, Some(b)) => Some(b),
                (None, None) => None,
            }?;
            Some((score, d.as_str()))
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));
    scored.into_iter().take(limit).map(|(_, d)| d).collect()
}

/// Streaming case-insensitive full-text search across indexed project files with
/// optional relative directory filter, binary detection (NUL byte in first 512 bytes),
/// 1 MiB file cap, early termination, and instant epoch-based cancellation.
pub fn search_text(
    snap: &IndexSnapshot,
    query: &str,
    dir_filter: Option<&str>,
    limit: usize,
    epoch_ref: &AtomicU64,
    my_epoch: u64,
) -> (Vec<TextMatch>, bool) {
    let needle = query.trim().to_ascii_lowercase();
    if needle.is_empty() {
        return (Vec::new(), false);
    }
    let norm_dir = dir_filter.and_then(normalize_dir_filter);
    let dir_prefix = norm_dir.as_ref().map(|d| format!("{d}/"));
    let mut matches = Vec::new();
    let mut truncated = false;

    for f in &snap.files {
        if epoch_ref.load(Ordering::Acquire) != my_epoch {
            return (Vec::new(), false);
        }
        if let Some(ref prefix) = dir_prefix
            && !f.relative.starts_with(prefix)
        {
            continue;
        }
        let Ok(meta) = fs::metadata(&f.abs_path) else {
            continue;
        };
        if meta.len() == 0 || meta.len() > MAX_TEXT_SEARCH_FILE_BYTES {
            continue;
        }
        let Ok(mut file) = File::open(&f.abs_path) else {
            continue;
        };
        let mut probe = [0u8; 512];
        let Ok(n) = file.read(&mut probe) else {
            continue;
        };
        if probe[..n].contains(&0) {
            continue;
        }
        let Ok(content) = fs::read_to_string(&f.abs_path) else {
            continue;
        };
        for (line_idx, line) in content.lines().enumerate() {
            let lower = line.to_ascii_lowercase();
            if let Some(col) = lower.find(&needle) {
                let snippet: String = line.trim().chars().take(160).collect();
                matches.push(TextMatch {
                    relative: f.relative.clone(),
                    abs_path: f.abs_path.clone(),
                    line: line_idx as u32,
                    col: col as u16,
                    line_text: snippet,
                });
                if matches.len() >= limit {
                    truncated = true;
                    return (matches, truncated);
                }
            }
        }
    }
    (matches, truncated)
}

/// Lazily loads file metadata and a focused code snippet around `center_line_0`
/// (or the top 16 lines when `None`) for the intuitive right-hand preview pane.
pub fn load_file_preview(
    abs_path: &Path,
    relative: String,
    center_line_0: Option<u32>,
) -> FilePreview {
    let language = language_for_path(abs_path).to_string();
    let (size_bytes, modified_label) = match fs::metadata(abs_path) {
        Ok(m) => {
            let mod_str = m
                .modified()
                .ok()
                .map(format_system_time)
                .unwrap_or_else(|| "Unknown".to_string());
            (m.len(), mod_str)
        }
        Err(_) => (0, "Unknown".to_string()),
    };

    let Ok(mut probe_file) = File::open(abs_path) else {
        return FilePreview {
            abs_path: abs_path.to_path_buf(),
            relative,
            language,
            size_bytes,
            total_lines: 0,
            modified_label,
            lines: Vec::new(),
            highlight_line: None,
            is_binary: false,
        };
    };
    let mut probe = [0u8; 512];
    let n = probe_file.read(&mut probe).unwrap_or(0);
    if probe[..n].contains(&0) {
        return FilePreview {
            abs_path: abs_path.to_path_buf(),
            relative,
            language,
            size_bytes,
            total_lines: 0,
            modified_label,
            lines: Vec::new(),
            highlight_line: None,
            is_binary: true,
        };
    }

    let Ok(file) = File::open(abs_path) else {
        return FilePreview {
            abs_path: abs_path.to_path_buf(),
            relative,
            language,
            size_bytes,
            total_lines: 0,
            modified_label,
            lines: Vec::new(),
            highlight_line: None,
            is_binary: false,
        };
    };
    let reader = BufReader::new(file);
    let mut all_lines = Vec::new();
    for line in reader.lines().take(5000).flatten() {
        all_lines.push(line);
    }
    let total_lines = all_lines.len();
    let (start_idx, end_idx, highlight_line) = if let Some(target) = center_line_0 {
        let t = (target as usize).min(total_lines.saturating_sub(1));
        let start = t.saturating_sub(5);
        let end = (start + 13).min(total_lines);
        (start, end, Some(t + 1))
    } else {
        (0, total_lines.min(14), None)
    };

    let lines = all_lines[start_idx..end_idx]
        .iter()
        .enumerate()
        .map(|(i, text)| {
            let clipped: String = text.chars().take(120).collect();
            (start_idx + i + 1, clipped)
        })
        .collect();

    FilePreview {
        abs_path: abs_path.to_path_buf(),
        relative,
        language,
        size_bytes,
        total_lines,
        modified_label,
        lines,
        highlight_line,
        is_binary: false,
    }
}

pub fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.2} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

fn format_system_time(time: SystemTime) -> String {
    let secs = time
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hour = rem / 3_600;
    let min = (rem % 3_600) / 60;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}-{m:02}-{d:02} {hour:02}:{min:02} UTC")
}

#[derive(Clone, Debug, Default)]
pub struct ReplaceOptions {
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub dir_filter: Option<String>,
}

#[derive(Clone, Debug)]
pub struct FileReplacePreview {
    pub relative: String,
    pub abs_path: PathBuf,
    pub match_count: usize,
    pub preview_lines: Vec<(u32, String, String)>,
    pub unified_diff: String,
}

fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

pub fn replace_in_line(
    line: &str,
    query: &str,
    replacement: &str,
    case_sensitive: bool,
    whole_word: bool,
) -> (String, usize) {
    if query.is_empty() {
        return (line.to_string(), 0);
    }
    let hay = if case_sensitive {
        line.to_string()
    } else {
        line.to_ascii_lowercase()
    };
    let needle = if case_sensitive {
        query.to_string()
    } else {
        query.to_ascii_lowercase()
    };
    let bytes = line.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut count = 0usize;
    let mut pos = 0usize;
    while let Some(rel) = hay[pos..].find(&needle) {
        let start = pos + rel;
        let end = start + needle.len();
        if whole_word {
            let left_ok = start == 0 || !is_word_byte(bytes[start - 1]);
            let right_ok = end >= bytes.len() || !is_word_byte(bytes[end]);
            if !left_ok || !right_ok {
                let step = line[start..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
                out.push_str(&line[pos..start + step]);
                pos = start + step;
                continue;
            }
        }
        out.push_str(&line[pos..start]);
        out.push_str(replacement);
        count += 1;
        pos = end;
    }
    out.push_str(&line[pos..]);
    (out, count)
}

pub fn preview_workspace_replace(
    snap: &IndexSnapshot,
    query: &str,
    replacement: &str,
    opts: &ReplaceOptions,
    max_files: usize,
    epoch_ref: &AtomicU64,
    my_epoch: u64,
) -> (Vec<FileReplacePreview>, bool) {
    let q = query.trim();
    if q.is_empty() {
        return (Vec::new(), false);
    }
    let norm_dir = opts.dir_filter.as_deref().and_then(normalize_dir_filter);
    let dir_prefix = norm_dir.as_ref().map(|d| format!("{d}/"));
    let mut previews = Vec::new();
    let mut truncated = false;

    for f in &snap.files {
        if epoch_ref.load(Ordering::Acquire) != my_epoch {
            return (Vec::new(), false);
        }
        if let Some(ref prefix) = dir_prefix
            && !f.relative.starts_with(prefix)
        {
            continue;
        }
        let Ok(meta) = fs::metadata(&f.abs_path) else {
            continue;
        };
        if meta.len() == 0 || meta.len() > MAX_TEXT_SEARCH_FILE_BYTES {
            continue;
        }
        let Ok(mut file) = File::open(&f.abs_path) else {
            continue;
        };
        let mut probe = [0u8; 512];
        let Ok(n) = file.read(&mut probe) else {
            continue;
        };
        if probe[..n].contains(&0) {
            continue;
        }
        let Ok(content) = fs::read_to_string(&f.abs_path) else {
            continue;
        };
        let mut match_count = 0usize;
        let mut preview_lines = Vec::new();
        let mut new_lines = Vec::new();
        for (idx, line) in content.lines().enumerate() {
            let (replaced, c) =
                replace_in_line(line, q, replacement, opts.case_sensitive, opts.whole_word);
            if c > 0 {
                match_count += c;
                if preview_lines.len() < 8 {
                    preview_lines.push((
                        idx as u32 + 1,
                        line.trim().chars().take(120).collect(),
                        replaced.trim().chars().take(120).collect(),
                    ));
                }
            }
            new_lines.push(replaced);
        }
        if match_count > 0 {
            let mut new_content = new_lines.join("\n");
            if content.ends_with('\n') {
                new_content.push('\n');
            }
            let unified_diff =
                crate::studio::diff_engine::compute_unified_diff(&content, &new_content, &f.relative)
                    .raw_diff;
            previews.push(FileReplacePreview {
                relative: f.relative.clone(),
                abs_path: f.abs_path.clone(),
                match_count,
                preview_lines,
                unified_diff,
            });
            if previews.len() >= max_files {
                truncated = true;
                break;
            }
        }
    }
    (previews, truncated)
}

pub fn apply_workspace_replace(
    files: &[PathBuf],
    query: &str,
    replacement: &str,
    opts: &ReplaceOptions,
) -> anyhow::Result<(usize, usize)> {
    let q = query.trim();
    if q.is_empty() {
        return Ok((0, 0));
    }
    let mut files_modified = 0usize;
    let mut total_replacements = 0usize;
    for path in files {
        let Ok(content) = fs::read_to_string(path) else {
            continue;
        };
        let mut file_count = 0usize;
        let mut new_lines = Vec::new();
        for line in content.lines() {
            let (replaced, c) =
                replace_in_line(line, q, replacement, opts.case_sensitive, opts.whole_word);
            file_count += c;
            new_lines.push(replaced);
        }
        if file_count > 0 {
            let mut new_content = new_lines.join("\n");
            if content.ends_with('\n') {
                new_content.push('\n');
            }
            fs::write(path, new_content)?;
            files_modified += 1;
            total_replacements += file_count;
        }
    }
    Ok((files_modified, total_replacements))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scope_prefix_resolution_and_file_line_parsing() {
        assert_eq!(
            SearchScope::resolve_query(SearchScope::All, "@terminal.rs:796"),
            (SearchScope::Files, "terminal.rs:796")
        );
        assert_eq!(
            SearchScope::resolve_query(SearchScope::All, "#StudioState"),
            (SearchScope::Symbols, "StudioState")
        );
        assert_eq!(
            SearchScope::resolve_query(SearchScope::All, "/occlude"),
            (SearchScope::Text, "occlude")
        );
        assert_eq!(
            SearchScope::resolve_query(SearchScope::All, ">debug"),
            (SearchScope::Actions, "debug")
        );
        assert_eq!(
            parse_file_line_query("terminal.rs:796"),
            ("terminal.rs", Some(795))
        );
        assert_eq!(parse_file_line_query("root.rs"), ("root.rs", None));
    }

    #[test]
    fn extracts_symbols_across_rust_go_ts_and_python() {
        let rust = "pub struct StudioState {}\npub async fn launch_app() {}\nenum Mode { A }\npub trait Runner {}\n";
        let r_syms = extract_symbols_from_str(0, "rs", rust);
        assert_eq!(r_syms.len(), 4);
        assert_eq!(r_syms[0].name, "StudioState");
        assert_eq!(r_syms[0].kind, SymbolKind::Struct);
        assert_eq!(r_syms[1].name, "launch_app");
        assert_eq!(r_syms[1].kind, SymbolKind::Function);
        assert_eq!(r_syms[2].kind, SymbolKind::Enum);
        assert_eq!(r_syms[3].kind, SymbolKind::Trait);

        let go = "type Server struct {}\nfunc (s *Server) Start() {}\n";
        let g_syms = extract_symbols_from_str(1, "go", go);
        assert_eq!(g_syms.len(), 2);
        assert_eq!(g_syms[0].name, "Server");
        assert_eq!(g_syms[0].kind, SymbolKind::Struct);
        assert_eq!(g_syms[1].name, "Start");
        assert_eq!(g_syms[1].kind, SymbolKind::Function);

        let ts = "export interface Config {}\nexport async function runTest() {}\n";
        let t_syms = extract_symbols_from_str(2, "ts", ts);
        assert_eq!(t_syms.len(), 2);
        assert_eq!(t_syms[0].name, "Config");
        assert_eq!(t_syms[1].name, "runTest");

        let py = "class Worker:\n    async def run(self):\n        pass\n";
        let p_syms = extract_symbols_from_str(3, "py", py);
        assert_eq!(p_syms.len(), 2);
        assert_eq!(p_syms[0].name, "Worker");
        assert_eq!(p_syms[1].name, "run");
    }

    #[test]
    fn gitignore_and_text_search_skip_binaries_and_ignored_paths() {
        let dir = std::env::temp_dir().join(format!("tul-search-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::create_dir_all(dir.join("other")).unwrap();
        fs::create_dir_all(dir.join("ignored_dir")).unwrap();
        fs::write(dir.join(".gitignore"), "ignored_dir/\n*.log\n").unwrap();
        fs::write(dir.join("src/main.rs"), "pub fn hello_world() { /* needle_token */ }\n").unwrap();
        fs::write(dir.join("other/lib.rs"), "pub fn other_fn() { /* needle_token */ }\n").unwrap();
        fs::write(dir.join("src/bin.dat"), b"\x00\x01needle_token\x02").unwrap();
        fs::write(dir.join("debug.log"), "needle_token in log\n").unwrap();
        fs::write(dir.join("ignored_dir/skip.rs"), "pub fn skip_me() { needle_token }\n").unwrap();

        let epoch = AtomicU64::new(1);
        let (files, dirs) = collect_indexed_files(&dir, 100, &epoch, 1);
        let rels: Vec<&str> = files.iter().map(|f| f.relative.as_str()).collect();
        assert!(rels.contains(&"src/main.rs"));
        assert!(rels.contains(&"other/lib.rs"));
        assert!(!rels.contains(&"debug.log"));
        assert!(!rels.contains(&"ignored_dir/skip.rs"));
        assert!(dirs.contains(&"src".to_string()));
        assert!(dirs.contains(&"other".to_string()));
        assert!(!dirs.contains(&"ignored_dir".to_string()));

        let syms = extract_project_symbols(&files, &epoch, 1);
        assert!(syms.iter().any(|s| s.name == "hello_world"));
        assert!(!syms.iter().any(|s| s.name == "skip_me"));

        let snap = IndexSnapshot {
            root: dir.clone(),
            files,
            dirs,
            symbols: syms,
            files_ready: true,
            symbols_ready: true,
        };
        let (hits_all, truncated) = search_text(&snap, "needle_token", None, 50, &epoch, 1);
        assert!(!truncated);
        assert_eq!(hits_all.len(), 2);

        let (hits_src, _) = search_text(&snap, "needle_token", Some("src/"), 50, &epoch, 1);
        assert_eq!(hits_src.len(), 1);
        assert_eq!(hits_src[0].relative, "src/main.rs");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn replace_in_line_supports_case_and_whole_word() {
        let (out1, c1) = replace_in_line("let foo = foo_bar + Foo;", "foo", "baz", true, true);
        assert_eq!(out1, "let baz = foo_bar + Foo;");
        assert_eq!(c1, 1);

        let (out2, c2) = replace_in_line("let foo = foo_bar + Foo;", "foo", "baz", false, false);
        assert_eq!(out2, "let baz = baz_bar + baz;");
        assert_eq!(c2, 3);
    }

    #[test]
    fn preview_and_apply_workspace_replace_updates_files_and_generates_diff() {
        let dir = std::env::temp_dir().join(format!("tul_replace_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("src")).unwrap();
        let file_a = dir.join("src/a.rs");
        fs::write(&file_a, "fn old_fn() {}\nfn keep() { old_fn(); }\n").unwrap();

        let snap = IndexSnapshot {
            root: dir.clone(),
            files: vec![IndexedFile {
                relative: "src/a.rs".into(),
                abs_path: file_a.clone(),
                file_name_start: 4,
                ext: "rs".into(),
            }],
            dirs: vec!["src".into()],
            symbols: vec![],
            files_ready: true,
            symbols_ready: true,
        };
        let opts = ReplaceOptions {
            case_sensitive: true,
            whole_word: true,
            dir_filter: None,
        };
        let epoch = AtomicU64::new(1);
        let (previews, trunc) = preview_workspace_replace(&snap, "old_fn", "new_fn", &opts, 50, &epoch, 1);
        assert!(!trunc);
        assert_eq!(previews.len(), 1);
        assert_eq!(previews[0].match_count, 2);
        assert!(previews[0].unified_diff.contains("-fn old_fn() {}"));
        assert!(previews[0].unified_diff.contains("+fn new_fn() {}"));

        let (files_mod, reps) = apply_workspace_replace(&[file_a.clone()], "old_fn", "new_fn", &opts).unwrap();
        assert_eq!((files_mod, reps), (1, 2));
        let updated = fs::read_to_string(&file_a).unwrap();
        assert_eq!(updated, "fn new_fn() {}\nfn keep() { new_fn(); }\n");

        let _ = fs::remove_dir_all(&dir);
    }
}
