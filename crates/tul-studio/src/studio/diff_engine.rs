#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiffOp {
    Equal(String),
    Insert(String),
    Delete(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnifiedDiff {
    pub added: usize,
    pub removed: usize,
    pub raw_diff: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SideBySideRow {
    pub left_line: Option<usize>,
    pub left_text: String,
    pub right_line: Option<usize>,
    pub right_text: String,
    pub kind: &'static str,
}

pub fn compute_line_ops(old: &str, new: &str) -> Vec<DiffOp> {
    let a: Vec<&str> = old.lines().collect();
    let b: Vec<&str> = new.lines().collect();
    let (n, m) = (a.len(), b.len());
    let mut dp = vec![vec![0usize; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i][j] = if a[i] == b[j] {
                dp[i + 1][j + 1] + 1
            } else {
                dp[i + 1][j].max(dp[i][j + 1])
            };
        }
    }
    let mut ops = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if a[i] == b[j] {
            ops.push(DiffOp::Equal(a[i].to_string()));
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            ops.push(DiffOp::Delete(a[i].to_string()));
            i += 1;
        } else {
            ops.push(DiffOp::Insert(b[j].to_string()));
            j += 1;
        }
    }
    while i < n {
        ops.push(DiffOp::Delete(a[i].to_string()));
        i += 1;
    }
    while j < m {
        ops.push(DiffOp::Insert(b[j].to_string()));
        j += 1;
    }
    ops
}

pub fn compute_unified_diff(old: &str, new: &str, path: &str) -> UnifiedDiff {
    let ops = compute_line_ops(old, new);
    let mut added = 0usize;
    let mut removed = 0usize;
    let mut lines = vec![
        format!("--- a/{path}"),
        format!("+++ b/{path}"),
        format!(
            "@@ -1,{} +1,{} @@",
            old.lines().count(),
            new.lines().count()
        ),
    ];
    for op in ops {
        match op {
            DiffOp::Equal(s) => lines.push(format!(" {s}")),
            DiffOp::Insert(s) => {
                added += 1;
                lines.push(format!("+{s}"));
            }
            DiffOp::Delete(s) => {
                removed += 1;
                lines.push(format!("-{s}"));
            }
        }
    }
    UnifiedDiff {
        added,
        removed,
        raw_diff: lines.join("\n"),
    }
}

pub fn build_side_by_side(old: &str, new: &str) -> Vec<SideBySideRow> {
    let ops = compute_line_ops(old, new);
    let mut rows = Vec::new();
    let (mut lno, mut rno) = (1usize, 1usize);
    for op in ops {
        match op {
            DiffOp::Equal(s) => {
                rows.push(SideBySideRow {
                    left_line: Some(lno),
                    left_text: s.clone(),
                    right_line: Some(rno),
                    right_text: s,
                    kind: "equal",
                });
                lno += 1;
                rno += 1;
            }
            DiffOp::Delete(s) => {
                rows.push(SideBySideRow {
                    left_line: Some(lno),
                    left_text: s,
                    right_line: None,
                    right_text: String::new(),
                    kind: "delete",
                });
                lno += 1;
            }
            DiffOp::Insert(s) => {
                rows.push(SideBySideRow {
                    left_line: None,
                    left_text: String::new(),
                    right_line: Some(rno),
                    right_text: s,
                    kind: "insert",
                });
                rno += 1;
            }
        }
    }
    rows
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiffRowKind {
    Context,
    Added,
    Removed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnchangedRegion {
    pub id: usize,
    pub file_path: Option<String>,
    pub unified_range: std::ops::Range<usize>,
    pub split_range: std::ops::Range<usize>,
    pub start_line: u32,
    pub end_line: u32,
    pub line_count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnifiedDiffRow {
    pub file_path: Option<String>,
    pub old_line: Option<u32>,
    pub new_line: Option<u32>,
    pub kind: DiffRowKind,
    pub text: String,
    pub is_hunk_header: bool,
    pub unchanged_region: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SplitDiffRow {
    pub file_path: Option<String>,
    pub left_line: Option<u32>,
    pub left_text: String,
    pub left_kind: Option<DiffRowKind>,
    pub right_line: Option<u32>,
    pub right_text: String,
    pub right_kind: Option<DiffRowKind>,
    pub is_hunk_header: bool,
    pub hunk_label: String,
    pub unchanged_region: Option<usize>,
}

#[derive(Clone, Debug, Default)]
pub struct ParsedUnifiedDiff {
    pub files: Vec<String>,
    pub unified: Vec<UnifiedDiffRow>,
    pub split: Vec<SplitDiffRow>,
    pub added: usize,
    pub removed: usize,
    pub hunk_indices_unified: Vec<usize>,
    pub hunk_indices_split: Vec<usize>,
    pub unchanged_regions: Vec<UnchangedRegion>,
}

fn parse_hunk_starts(line: &str) -> Option<(u32, u32, String)> {
    let rest = line.strip_prefix("@@ -")?;
    let (old_part, after_old) = rest.split_once(" +")?;
    let (new_part, ctx) = after_old.split_once(" @@")?;
    let old_start = old_part.split(',').next()?.parse::<u32>().ok()?;
    let new_start = new_part.split(',').next()?.parse::<u32>().ok()?;
    Some((old_start, new_start, ctx.trim().to_string()))
}

pub fn parse_unified_diff(raw: &str) -> ParsedUnifiedDiff {
    let mut out = ParsedUnifiedDiff::default();
    let is_multi_file = raw
        .lines()
        .filter(|l| l.starts_with("diff --git "))
        .take(2)
        .count()
        > 1;
    let mut current_file: Option<String> = None;
    let mut hunks_in_current_file: usize = 0;
    let mut old_ln: u32 = 1;
    let mut new_ln: u32 = 1;
    let mut pending_removed: Vec<(u32, String)> = Vec::new();
    let mut pending_added: Vec<(u32, String)> = Vec::new();
    let mut cur_ctx_run: Option<(usize, usize, Option<String>)> = None;
    let mut context_runs: Vec<(std::ops::Range<usize>, std::ops::Range<usize>, Option<String>)> =
        Vec::new();

    let flush_ctx_run = |cur: &mut Option<(usize, usize, Option<String>)>,
                         runs: &mut Vec<(
                             std::ops::Range<usize>,
                             std::ops::Range<usize>,
                             Option<String>,
                         )>,
                         u_len: usize,
                         s_len: usize| {
        if let Some((u_start, s_start, fp)) = cur.take() {
            if u_len > u_start && s_len > s_start {
                runs.push((u_start..u_len, s_start..s_len, fp));
            }
        }
    };

    let flush_split_run = |out: &mut ParsedUnifiedDiff,
                           file_path: &Option<String>,
                           rem: &mut Vec<(u32, String)>,
                           add: &mut Vec<(u32, String)>| {
        let pairs = rem.len().max(add.len());
        for i in 0..pairs {
            let l = rem.get(i).cloned();
            let r = add.get(i).cloned();
            out.split.push(SplitDiffRow {
                file_path: file_path.clone(),
                left_line: l.as_ref().map(|(n, _)| *n),
                left_text: l.map(|(_, t)| t).unwrap_or_default(),
                left_kind: if i < rem.len() {
                    Some(DiffRowKind::Removed)
                } else {
                    None
                },
                right_line: r.as_ref().map(|(n, _)| *n),
                right_text: r.map(|(_, t)| t).unwrap_or_default(),
                right_kind: if i < add.len() {
                    Some(DiffRowKind::Added)
                } else {
                    None
                },
                is_hunk_header: false,
                hunk_label: String::new(),
                unchanged_region: None,
            });
        }
        rem.clear();
        add.clear();
    };

    for line in raw.lines() {
        if let Some(rest) = line.strip_prefix("diff --git ") {
            flush_ctx_run(
                &mut cur_ctx_run,
                &mut context_runs,
                out.unified.len(),
                out.split.len(),
            );
            flush_split_run(&mut out, &current_file, &mut pending_removed, &mut pending_added);
            hunks_in_current_file = 0;
            if let Some(b_path) = rest.split(" b/").nth(1) {
                let p = b_path.trim().to_string();
                if !p.is_empty() {
                    if !out.files.contains(&p) {
                        out.files.push(p.clone());
                    }
                    current_file = Some(p);
                }
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("+++ b/") {
            let p = rest.trim().to_string();
            if !p.is_empty() {
                if !out.files.contains(&p) {
                    out.files.push(p.clone());
                }
                current_file = Some(p);
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("--- a/") {
            if current_file.is_none() {
                let p = rest.trim().to_string();
                if !p.is_empty() {
                    if !out.files.contains(&p) {
                        out.files.push(p.clone());
                    }
                    current_file = Some(p);
                }
            }
            continue;
        }
        if line.starts_with("index ")
            || line.starts_with("--- ")
            || line.starts_with("+++ ")
            || line.starts_with("new file mode")
            || line.starts_with("deleted file mode")
            || line.starts_with("\\ No newline at end of file")
        {
            continue;
        }
        if let Some((os, ns, ctx)) = parse_hunk_starts(line) {
            flush_ctx_run(
                &mut cur_ctx_run,
                &mut context_runs,
                out.unified.len(),
                out.split.len(),
            );
            flush_split_run(&mut out, &current_file, &mut pending_removed, &mut pending_added);
            hunks_in_current_file += 1;
            old_ln = os.max(1);
            new_ln = ns.max(1);
            let needs_separator = is_multi_file || hunks_in_current_file > 1 || os > 1 || ns > 1;
            if needs_separator {
                let base = if out.files.len() > 1 {
                    current_file
                        .as_deref()
                        .and_then(|p| p.rsplit('/').next())
                        .map(|b| format!("{b} · "))
                        .unwrap_or_default()
                } else {
                    String::new()
                };
                let label = if ctx.is_empty() {
                    format!("{base}Lines {old_ln} → {new_ln}")
                } else {
                    format!("{base}Lines {old_ln} → {new_ln} · {ctx}")
                };
                out.unified.push(UnifiedDiffRow {
                    file_path: current_file.clone(),
                    old_line: None,
                    new_line: None,
                    kind: DiffRowKind::Context,
                    text: label.clone(),
                    is_hunk_header: true,
                    unchanged_region: None,
                });
                out.split.push(SplitDiffRow {
                    file_path: current_file.clone(),
                    left_line: None,
                    left_text: String::new(),
                    left_kind: None,
                    right_line: None,
                    right_text: String::new(),
                    right_kind: None,
                    is_hunk_header: true,
                    hunk_label: label,
                    unchanged_region: None,
                });
            }
            continue;
        }

        if let Some(code) = line.strip_prefix('+') {
            flush_ctx_run(
                &mut cur_ctx_run,
                &mut context_runs,
                out.unified.len(),
                out.split.len(),
            );
            out.added += 1;
            let ln = new_ln;
            new_ln += 1;
            out.unified.push(UnifiedDiffRow {
                file_path: current_file.clone(),
                old_line: None,
                new_line: Some(ln),
                kind: DiffRowKind::Added,
                text: code.to_string(),
                is_hunk_header: false,
                unchanged_region: None,
            });
            pending_added.push((ln, code.to_string()));
        } else if let Some(code) = line.strip_prefix('-') {
            flush_ctx_run(
                &mut cur_ctx_run,
                &mut context_runs,
                out.unified.len(),
                out.split.len(),
            );
            out.removed += 1;
            let ln = old_ln;
            old_ln += 1;
            out.unified.push(UnifiedDiffRow {
                file_path: current_file.clone(),
                old_line: Some(ln),
                new_line: None,
                kind: DiffRowKind::Removed,
                text: code.to_string(),
                is_hunk_header: false,
                unchanged_region: None,
            });
            pending_removed.push((ln, code.to_string()));
        } else {
            flush_split_run(&mut out, &current_file, &mut pending_removed, &mut pending_added);
            if cur_ctx_run.is_none() {
                cur_ctx_run = Some((out.unified.len(), out.split.len(), current_file.clone()));
            }
            let code = line.strip_prefix(' ').unwrap_or(line);
            let (ol, nl) = (old_ln, new_ln);
            old_ln += 1;
            new_ln += 1;
            out.unified.push(UnifiedDiffRow {
                file_path: current_file.clone(),
                old_line: Some(ol),
                new_line: Some(nl),
                kind: DiffRowKind::Context,
                text: code.to_string(),
                is_hunk_header: false,
                unchanged_region: None,
            });
            out.split.push(SplitDiffRow {
                file_path: current_file.clone(),
                left_line: Some(ol),
                left_text: code.to_string(),
                left_kind: Some(DiffRowKind::Context),
                right_line: Some(nl),
                right_text: code.to_string(),
                right_kind: Some(DiffRowKind::Context),
                is_hunk_header: false,
                hunk_label: String::new(),
                unchanged_region: None,
            });
        }
    }
    flush_ctx_run(
        &mut cur_ctx_run,
        &mut context_runs,
        out.unified.len(),
        out.split.len(),
    );
    flush_split_run(&mut out, &current_file, &mut pending_removed, &mut pending_added);

    const CONTEXT_LINES: usize = 3;
    const MIN_COLLAPSE_LINES: usize = 3;
    for (u_range, s_range, fp) in context_runs {
        let has_change_before = u_range.start > 0 && {
            let prev = &out.unified[u_range.start - 1];
            prev.file_path == fp && !prev.is_hunk_header && prev.kind != DiffRowKind::Context
        };
        let has_change_after = u_range.end < out.unified.len() && {
            let next = &out.unified[u_range.end];
            next.file_path == fp && !next.is_hunk_header && next.kind != DiffRowKind::Context
        };
        let keep_head = if has_change_before { CONTEXT_LINES } else { 0 };
        let keep_tail = if has_change_after { CONTEXT_LINES } else { 0 };
        if u_range.len() >= keep_head + keep_tail + MIN_COLLAPSE_LINES
            && s_range.len() == u_range.len()
        {
            let fold_u = (u_range.start + keep_head)..(u_range.end - keep_tail);
            let fold_s = (s_range.start + keep_head)..(s_range.end - keep_tail);
            let reg_id = out.unchanged_regions.len();
            let start_line = out.unified[fold_u.start]
                .new_line
                .or(out.unified[fold_u.start].old_line)
                .unwrap_or(1);
            let end_line = out.unified[fold_u.end - 1]
                .new_line
                .or(out.unified[fold_u.end - 1].old_line)
                .unwrap_or(start_line);
            let line_count = fold_u.len();
            for i in fold_u.clone() {
                out.unified[i].unchanged_region = Some(reg_id);
            }
            for j in fold_s.clone() {
                out.split[j].unchanged_region = Some(reg_id);
            }
            out.unchanged_regions.push(UnchangedRegion {
                id: reg_id,
                file_path: fp,
                unified_range: fold_u,
                split_range: fold_s,
                start_line,
                end_line,
                line_count,
            });
        }
    }

    let mut in_group = false;
    let mut prev_fp: Option<&str> = None;
    for (idx, row) in out.unified.iter().enumerate() {
        let fp = row.file_path.as_deref();
        if row.is_hunk_header || row.unchanged_region.is_some() || fp != prev_fp {
            in_group = false;
        }
        prev_fp = fp;
        if !row.is_hunk_header && row.kind != DiffRowKind::Context {
            if !in_group {
                out.hunk_indices_unified.push(idx);
                in_group = true;
            }
        }
    }

    let mut in_group = false;
    let mut prev_fp: Option<&str> = None;
    for (idx, row) in out.split.iter().enumerate() {
        let fp = row.file_path.as_deref();
        if row.is_hunk_header || row.unchanged_region.is_some() || fp != prev_fp {
            in_group = false;
        }
        prev_fp = fp;
        let is_changed = !row.is_hunk_header
            && (row.left_kind == Some(DiffRowKind::Removed)
                || row.right_kind == Some(DiffRowKind::Added));
        if is_changed && !in_group {
            out.hunk_indices_split.push(idx);
            in_group = true;
        }
    }

    out
}

/// Returns `(identifier, 0-based UTF-16 start column)` if `char_col` (0-based display column)
/// falls inside an identifier token `[A-Za-z_][A-Za-z0-9_]*` on `line`.
pub fn ident_at_col(line: &str, char_col: usize) -> Option<(String, u32)> {
    let mut cur_col: usize = 0;
    let mut utf16_col: u32 = 0;
    let mut chars = line.char_indices().peekable();
    while let Some((idx, ch)) = chars.next() {
        if ch.is_ascii_alphabetic() || ch == '_' {
            let start_col = cur_col;
            let start_utf16 = utf16_col;
            let mut end_idx = idx + ch.len_utf8();
            cur_col += 1;
            utf16_col += ch.len_utf16() as u32;
            while let Some(&(nidx, nch)) = chars.peek() {
                if nch.is_ascii_alphanumeric() || nch == '_' {
                    end_idx = nidx + nch.len_utf8();
                    cur_col += 1;
                    utf16_col += nch.len_utf16() as u32;
                    chars.next();
                } else {
                    break;
                }
            }
            if char_col >= start_col && char_col < cur_col {
                return Some((line[idx..end_idx].to_string(), start_utf16));
            }
        } else {
            cur_col += if ch == '\t' { 4 } else { 1 };
            utf16_col += ch.len_utf16() as u32;
        }
    }
    None
}

pub fn extract_diff_symbols(line: &str) -> Vec<(String, u32)> {
    const KEYWORDS: &[&str] = &[
        "let", "mut", "pub", "fn", "impl", "struct", "enum", "trait", "type", "const", "static",
        "mod", "use", "for", "while", "loop", "match", "if", "else", "return", "self", "Self",
        "true", "false", "None", "Some", "Ok", "Err", "async", "await", "move", "where", "ref",
        "crate", "super", "func", "var", "package", "import", "defer", "chan", "interface",
        "class", "export", "default", "function", "from", "void", "null", "undefined", "new",
        "this", "def", "elif", "pass", "with", "yield", "lambda", "and", "not",
    ];
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut utf16_col: u32 = 0;
    let mut chars = line.char_indices().peekable();
    while let Some((idx, ch)) = chars.next() {
        if ch.is_ascii_alphabetic() || ch == '_' {
            let start_col = utf16_col;
            let mut end_idx = idx + ch.len_utf8();
            utf16_col += ch.len_utf16() as u32;
            while let Some(&(nidx, nch)) = chars.peek() {
                if nch.is_ascii_alphanumeric() || nch == '_' {
                    end_idx = nidx + nch.len_utf8();
                    utf16_col += nch.len_utf16() as u32;
                    chars.next();
                } else {
                    break;
                }
            }
            let ident = &line[idx..end_idx];
            if ident.len() >= 3
                && !KEYWORDS.contains(&ident)
                && seen.insert(ident.to_string())
            {
                out.push((ident.to_string(), start_col));
                if out.len() >= 8 {
                    break;
                }
            }
        } else {
            utf16_col += ch.len_utf16() as u32;
        }
    }
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffBlameEntry {
    pub commit: String,
    pub author: String,
    pub summary: String,
    pub is_uncommitted: bool,
}

impl DiffBlameEntry {
    pub fn short_label(&self, max_author_chars: usize) -> String {
        if self.is_uncommitted {
            "Uncommitted".to_string()
        } else {
            let auth: String = self.author.chars().take(max_author_chars).collect();
            format!("{} {}", self.commit, auth)
        }
    }
}

pub fn parse_git_blame_porcelain(raw: &str) -> std::collections::HashMap<u32, DiffBlameEntry> {
    let mut out = std::collections::HashMap::new();
    let mut commit_meta: std::collections::HashMap<String, (String, String)> =
        std::collections::HashMap::new();
    let mut cur_hash: Option<String> = None;
    let mut cur_line: u32 = 0;
    let mut cur_author = String::new();
    let mut cur_summary = String::new();

    for line in raw.lines() {
        if line.starts_with('\t') {
            if let Some(hash) = cur_hash.take()
                && cur_line > 0
            {
                if !cur_author.is_empty() {
                    commit_meta.insert(
                        hash.clone(),
                        (cur_author.clone(), cur_summary.clone()),
                    );
                }
                let is_uncommitted = hash.bytes().all(|b| b == b'0');
                let short = if is_uncommitted {
                    "0000000".to_string()
                } else {
                    hash.chars().take(7).collect()
                };
                out.insert(
                    cur_line,
                    DiffBlameEntry {
                        commit: short,
                        author: cur_author.clone(),
                        summary: cur_summary.clone(),
                        is_uncommitted,
                    },
                );
            }
            cur_line = 0;
            continue;
        }
        if let Some(rest) = line.strip_prefix("author ") {
            cur_author = rest.trim().to_string();
        } else if let Some(rest) = line.strip_prefix("summary ") {
            cur_summary = rest.trim().to_string();
        } else {
            let mut parts = line.split_whitespace();
            if let (Some(hash), Some(_orig), Some(final_l)) =
                (parts.next(), parts.next(), parts.next())
                && hash.len() == 40
                && hash.bytes().all(|b| b.is_ascii_hexdigit())
                && let Ok(l) = final_l.parse::<u32>()
            {
                cur_hash = Some(hash.to_string());
                cur_line = l;
                if let Some((a, s)) = commit_meta.get(hash) {
                    cur_author = a.clone();
                    cur_summary = s.clone();
                } else {
                    cur_author.clear();
                    cur_summary.clear();
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_unified_diff_strips_headers_and_prefixes_and_pairs_split() {
        let raw = "diff --git a/foo.rs b/foo.rs\nindex 123..456 100644\n--- a/foo.rs\n+++ b/foo.rs\n@@ -10,3 +10,3 @@ fn demo()\n keep\n-old_line\n+new_line\n";
        let parsed = parse_unified_diff(raw);
        assert_eq!(parsed.added, 1);
        assert_eq!(parsed.removed, 1);
        assert_eq!(parsed.unified.len(), 4);
        assert!(parsed.unified[0].is_hunk_header);
        assert_eq!(parsed.unified[0].text, "Lines 10 → 10 · fn demo()");
        assert_eq!(parsed.unified[1].text, "keep");
        assert_eq!(parsed.unified[2].text, "old_line");
        assert_eq!(parsed.unified[3].text, "new_line");
        assert_eq!(parsed.split.len(), 3);
        assert_eq!(parsed.files, vec!["foo.rs".to_string()]);
        assert_eq!(parsed.unified[0].file_path.as_deref(), Some("foo.rs"));
        assert_eq!(parsed.split[2].file_path.as_deref(), Some("foo.rs"));
        assert_eq!(parsed.split[2].left_text, "old_line");
        assert_eq!(parsed.split[2].right_text, "new_line");
    }

    #[test]
    fn extract_diff_symbols_filters_keywords_and_tracks_columns() {
        let syms = extract_diff_symbols("    let res = parse_unified_diff(raw_input);");
        assert_eq!(
            syms,
            vec![
                ("res".to_string(), 8),
                ("parse_unified_diff".to_string(), 14),
                ("raw_input".to_string(), 33),
            ]
        );
    }

    #[test]
    fn ident_at_col_finds_identifier_and_utf16_column() {
        let line = "\tfn demo_fn(arg_one: u32)";
        assert_eq!(ident_at_col(line, 0), None);
        assert_eq!(ident_at_col(line, 7), Some(("demo_fn".to_string(), 4)));
        assert_eq!(ident_at_col(line, 13), Some(("demo_fn".to_string(), 4)));
        assert_eq!(ident_at_col(line, 14), None);
        assert_eq!(ident_at_col(line, 15), Some(("arg_one".to_string(), 12)));
    }

    #[test]
    fn unified_and_side_by_side_diff_work() {
        let old = "a\nb\nc\n";
        let new = "a\nb2\nc\nd\n";
        let u = compute_unified_diff(old, new, "demo.txt");
        assert_eq!(u.added, 2);
        assert_eq!(u.removed, 1);
        assert!(u.raw_diff.contains("+b2"));
        assert!(u.raw_diff.contains("-b"));
        let sbs = build_side_by_side(old, new);
        assert!(sbs.iter().any(|r| r.kind == "delete" && r.left_text == "b"));
        assert!(sbs.iter().any(|r| r.kind == "insert" && r.right_text == "d"));
    }

    #[test]
    fn parse_full_context_diff_folds_unchanged_regions_and_omits_redundant_hunk_header() {
        let mut raw = String::from(
            "diff --git a/demo.rs b/demo.rs\nindex 111..222 100644\n--- a/demo.rs\n+++ b/demo.rs\n@@ -1,45 +1,45 @@\n",
        );
        for i in 1..=45 {
            if i == 15 || i == 35 {
                raw.push_str(&format!("-let old_{i} = 1;\n+let new_{i} = 2;\n"));
            } else {
                raw.push_str(&format!(" let line_{i} = {i};\n"));
            }
        }
        let pd = parse_unified_diff(&raw);
        assert!(!pd.unified.iter().any(|r| r.is_hunk_header));
        assert!(!pd.split.iter().any(|r| r.is_hunk_header));
        assert_eq!(pd.unchanged_regions.len(), 3);
        assert_eq!(pd.unchanged_regions[0].start_line, 1);
        assert_eq!(pd.unchanged_regions[0].end_line, 11);
        assert_eq!(pd.unchanged_regions[1].start_line, 19);
        assert_eq!(pd.unchanged_regions[1].end_line, 31);
        assert_eq!(pd.unchanged_regions[2].start_line, 39);
        assert_eq!(pd.unchanged_regions[2].end_line, 45);
        for reg in &pd.unchanged_regions {
            assert_eq!(reg.unified_range.len(), reg.split_range.len());
        }
        assert_eq!(pd.hunk_indices_unified.len(), 2);
        assert_eq!(pd.hunk_indices_split.len(), 2);
    }

    #[test]
    fn parse_full_context_diff_keeps_small_gaps_unfolded() {
        let mut raw = String::from(
            "diff --git a/demo.rs b/demo.rs\n--- a/demo.rs\n+++ b/demo.rs\n@@ -1,10 +1,10 @@\n",
        );
        for i in 1..=10 {
            if i == 2 || i == 7 {
                raw.push_str(&format!("-old_{i}\n+new_{i}\n"));
            } else {
                raw.push_str(&format!(" ctx_{i}\n"));
            }
        }
        let pd = parse_unified_diff(&raw);
        // Gap between line 2 and line 7 is 4 context lines (< 3+3+3=9), so no region is folded.
        assert!(pd.unchanged_regions.is_empty());
        assert_eq!(pd.hunk_indices_unified.len(), 1);
    }

    #[test]
    fn parse_git_blame_porcelain_handles_repeated_commits_and_uncommitted() {
        let raw = "\
a1b2c3d4e5f60718293a4b5c6d7e8f9012345678 1 1 2
author Alice
author-mail <alice@example.com>
author-time 1700000000
summary Initial commit
filename src/lib.rs
\tfn main() {
a1b2c3d4e5f60718293a4b5c6d7e8f9012345678 2 2
\t    println!(\"hi\");
0000000000000000000000000000000000000000 3 3 1
author Not Committed Yet
summary Version of src/lib.rs from working tree
filename src/lib.rs
\t}
";
        let map = parse_git_blame_porcelain(raw);
        assert_eq!(map.len(), 3);
        assert_eq!(map[&1].commit, "a1b2c3d");
        assert_eq!(map[&1].author, "Alice");
        assert_eq!(map[&1].summary, "Initial commit");
        assert!(!map[&1].is_uncommitted);
        assert_eq!(map[&2].commit, "a1b2c3d");
        assert_eq!(map[&2].author, "Alice");
        assert_eq!(map[&2].summary, "Initial commit");
        assert!(!map[&2].is_uncommitted);
        assert!(map[&3].is_uncommitted);
        assert_eq!(map[&3].short_label(10), "Uncommitted");
    }
}
