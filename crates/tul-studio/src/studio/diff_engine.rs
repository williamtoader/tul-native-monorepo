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
pub struct UnifiedDiffRow {
    pub old_line: Option<u32>,
    pub new_line: Option<u32>,
    pub kind: DiffRowKind,
    pub text: String,
    pub is_hunk_header: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SplitDiffRow {
    pub left_line: Option<u32>,
    pub left_text: String,
    pub left_kind: Option<DiffRowKind>,
    pub right_line: Option<u32>,
    pub right_text: String,
    pub right_kind: Option<DiffRowKind>,
    pub is_hunk_header: bool,
    pub hunk_label: String,
}

#[derive(Clone, Debug, Default)]
pub struct ParsedUnifiedDiff {
    pub unified: Vec<UnifiedDiffRow>,
    pub split: Vec<SplitDiffRow>,
    pub added: usize,
    pub removed: usize,
    pub hunk_indices_unified: Vec<usize>,
    pub hunk_indices_split: Vec<usize>,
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
    let mut old_ln: u32 = 1;
    let mut new_ln: u32 = 1;
    let mut pending_removed: Vec<(u32, String)> = Vec::new();
    let mut pending_added: Vec<(u32, String)> = Vec::new();

    let flush_split_run = |out: &mut ParsedUnifiedDiff,
                           rem: &mut Vec<(u32, String)>,
                           add: &mut Vec<(u32, String)>| {
        let pairs = rem.len().max(add.len());
        for i in 0..pairs {
            let l = rem.get(i).cloned();
            let r = add.get(i).cloned();
            out.split.push(SplitDiffRow {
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
            });
        }
        rem.clear();
        add.clear();
    };

    for line in raw.lines() {
        if line.starts_with("diff --git")
            || line.starts_with("index ")
            || line.starts_with("--- ")
            || line.starts_with("+++ ")
            || line.starts_with("new file mode")
            || line.starts_with("deleted file mode")
            || line.starts_with("\\ No newline at end of file")
        {
            continue;
        }
        if let Some((os, ns, ctx)) = parse_hunk_starts(line) {
            flush_split_run(&mut out, &mut pending_removed, &mut pending_added);
            old_ln = os.max(1);
            new_ln = ns.max(1);
            let label = if ctx.is_empty() {
                format!("Lines {old_ln} → {new_ln}")
            } else {
                format!("Lines {old_ln} → {new_ln} · {ctx}")
            };
            out.hunk_indices_unified.push(out.unified.len());
            out.unified.push(UnifiedDiffRow {
                old_line: None,
                new_line: None,
                kind: DiffRowKind::Context,
                text: label.clone(),
                is_hunk_header: true,
            });
            out.hunk_indices_split.push(out.split.len());
            out.split.push(SplitDiffRow {
                left_line: None,
                left_text: String::new(),
                left_kind: None,
                right_line: None,
                right_text: String::new(),
                right_kind: None,
                is_hunk_header: true,
                hunk_label: label,
            });
            continue;
        }

        if let Some(code) = line.strip_prefix('+') {
            out.added += 1;
            let ln = new_ln;
            new_ln += 1;
            out.unified.push(UnifiedDiffRow {
                old_line: None,
                new_line: Some(ln),
                kind: DiffRowKind::Added,
                text: code.to_string(),
                is_hunk_header: false,
            });
            pending_added.push((ln, code.to_string()));
        } else if let Some(code) = line.strip_prefix('-') {
            out.removed += 1;
            let ln = old_ln;
            old_ln += 1;
            out.unified.push(UnifiedDiffRow {
                old_line: Some(ln),
                new_line: None,
                kind: DiffRowKind::Removed,
                text: code.to_string(),
                is_hunk_header: false,
            });
            pending_removed.push((ln, code.to_string()));
        } else {
            flush_split_run(&mut out, &mut pending_removed, &mut pending_added);
            let code = line.strip_prefix(' ').unwrap_or(line);
            let (ol, nl) = (old_ln, new_ln);
            old_ln += 1;
            new_ln += 1;
            out.unified.push(UnifiedDiffRow {
                old_line: Some(ol),
                new_line: Some(nl),
                kind: DiffRowKind::Context,
                text: code.to_string(),
                is_hunk_header: false,
            });
            out.split.push(SplitDiffRow {
                left_line: Some(ol),
                left_text: code.to_string(),
                left_kind: Some(DiffRowKind::Context),
                right_line: Some(nl),
                right_text: code.to_string(),
                right_kind: Some(DiffRowKind::Context),
                is_hunk_header: false,
                hunk_label: String::new(),
            });
        }
    }
    flush_split_run(&mut out, &mut pending_removed, &mut pending_added);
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
        assert_eq!(parsed.split[2].left_text, "old_line");
        assert_eq!(parsed.split[2].right_text, "new_line");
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
}
