use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

pub const DEFAULT_MAX_PREVIEW_BYTES: usize = 256 * 1024;
pub const DEFAULT_MAX_PREVIEW_LINES: usize = 5_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MarkdownPreviewMode {
    #[default]
    Source,
    Split,
    Preview,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarkdownHeading {
    pub level: u8,
    pub title: String,
    pub slug: String,
    pub line: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MarkdownLinkTarget {
    WorkspaceFile { path: PathBuf, line: Option<u32> },
    Anchor(String),
    ExternalUrl(String),
    Blocked(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PluginLinkTarget {
    LocalFile {
        path: PathBuf,
        line: Option<u32>,
        col: Option<u32>,
    },
    ExternalUrl(String),
    Blocked(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PreparedMarkdown {
    pub frontmatter: Option<Vec<(String, String)>>,
    pub body: String,
    pub headings: Vec<MarkdownHeading>,
    pub truncated: bool,
    pub total_lines: usize,
    pub total_bytes: usize,
}

pub fn is_markdown_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            ext.eq_ignore_ascii_case("md")
                || ext.eq_ignore_ascii_case("markdown")
                || ext.eq_ignore_ascii_case("mdx")
        })
}

pub fn split_frontmatter(src: &str) -> (Option<Vec<(String, String)>>, &str) {
    let after_open = if let Some(rest) = src.strip_prefix("---\r\n") {
        rest
    } else if let Some(rest) = src.strip_prefix("---\n") {
        rest
    } else {
        return (None, src);
    };

    let mut offset = 0usize;
    let mut close_start = None;
    let mut close_end = None;

    for chunk in after_open.split_inclusive('\n') {
        let trimmed = chunk.trim_end_matches(['\r', '\n']);
        if trimmed == "---" || trimmed == "..." {
            close_start = Some(offset);
            close_end = Some(offset + chunk.len());
            break;
        }
        offset += chunk.len();
    }

    // Handle closing delimiter on the final line without a trailing newline.
    if close_start.is_none() && offset < after_open.len() {
        let tail = after_open[offset..].trim_end_matches('\r');
        if tail == "---" || tail == "..." {
            close_start = Some(offset);
            close_end = Some(after_open.len());
        }
    }

    let (Some(fm_end), Some(body_start)) = (close_start, close_end) else {
        return (None, src);
    };

    let fm_block = &after_open[..fm_end];
    let mut entries = Vec::new();
    for raw_line in fm_block.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim().to_string();
            let val = v.trim().to_string();
            entries.push((key, val));
        } else {
            entries.push((String::new(), line.to_string()));
        }
    }

    (Some(entries), &after_open[body_start..])
}

pub fn slugify_heading(title: &str) -> String {
    let mut out = String::with_capacity(title.len());
    let mut prev_hyphen = false;

    for ch in title.chars() {
        if ch.is_alphanumeric() {
            for lc in ch.to_lowercase() {
                out.push(lc);
            }
            prev_hyphen = false;
        } else if ch == '-' || ch == '_' || ch.is_whitespace() {
            if !out.is_empty() && !prev_hyphen {
                out.push('-');
                prev_hyphen = true;
            }
        }
    }

    while out.ends_with('-') {
        out.pop();
    }

    out
}

pub fn extract_markdown_headings(src: &str) -> Vec<MarkdownHeading> {
    let mut headings = Vec::new();
    let mut slug_counts: HashMap<String, usize> = HashMap::new();
    let mut fence: Option<(char, usize)> = None;

    for (idx, raw_line) in src.lines().enumerate() {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let leading_spaces = line.bytes().take_while(|&b| b == b' ').count();
        let trimmed = &line[leading_spaces..];

        if let Some((f_char, f_len)) = fence {
            if leading_spaces <= 3 {
                let run = trimmed.chars().take_while(|&c| c == f_char).count();
                if run >= f_len && trimmed[run * f_char.len_utf8()..].trim().is_empty() {
                    fence = None;
                }
            }
            continue;
        }

        if leading_spaces <= 3 {
            if let Some(first) = trimmed.chars().next()
                && (first == '`' || first == '~')
            {
                let run = trimmed.chars().take_while(|&c| c == first).count();
                if run >= 3 {
                    let info = &trimmed[run * first.len_utf8()..];
                    if first == '~' || !info.contains('`') {
                        fence = Some((first, run));
                        continue;
                    }
                }
            }

            let hash_count = trimmed.bytes().take_while(|&b| b == b'#').count();
            if (1..=6).contains(&hash_count) {
                let after_hashes = &trimmed[hash_count..];
                if after_hashes.is_empty()
                    || after_hashes.starts_with(' ')
                    || after_hashes.starts_with('\t')
                {
                    let mut title = after_hashes.trim();
                    // Strip optional CommonMark closing sequence ` #*`
                    let without_trailing_hashes = title.trim_end_matches('#');
                    if without_trailing_hashes.len() < title.len()
                        && (without_trailing_hashes.is_empty()
                            || without_trailing_hashes.ends_with(' ')
                            || without_trailing_hashes.ends_with('\t'))
                    {
                        title = without_trailing_hashes.trim();
                    }

                    if !title.is_empty() {
                        let base_slug = slugify_heading(title);
                        let count = slug_counts.entry(base_slug.clone()).or_insert(0);
                        let slug = if *count == 0 {
                            base_slug
                        } else {
                            format!("{base_slug}-{}", *count)
                        };
                        *count += 1;

                        headings.push(MarkdownHeading {
                            level: hash_count as u8,
                            title: title.to_string(),
                            slug,
                            line: (idx + 1) as u32,
                        });
                    }
                }
            }
        }
    }

    headings
}

fn normalize_lexical_path(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::Prefix(p) => out.push(p.as_os_str()),
            Component::RootDir => out.push(Component::RootDir.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push(comp.as_os_str());
                }
            }
            Component::Normal(seg) => out.push(seg),
        }
    }
    out
}

fn parse_line_fragment(fragment: &str) -> Option<u32> {
    let frag = fragment.trim();
    let rest = frag.strip_prefix('L').or_else(|| frag.strip_prefix('l'))?;
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        return None;
    }
    digits.parse::<u32>().ok().filter(|&n| n > 0)
}

fn resolve_contained_path(
    candidate: PathBuf,
    workspace_root: &Path,
) -> Result<PathBuf, String> {
    let norm_root = normalize_lexical_path(workspace_root);
    let norm_cand = normalize_lexical_path(&candidate);

    let canon_root = std::fs::canonicalize(&norm_root).ok();
    let canon_cand = std::fs::canonicalize(&norm_cand).ok();

    match (&canon_root, &canon_cand) {
        (Some(root), Some(cand)) => {
            if cand.starts_with(root) {
                Ok(cand.clone())
            } else {
                Err(format!(
                    "Blocked link outside workspace: {}",
                    candidate.display()
                ))
            }
        }
        _ => {
            if norm_cand.starts_with(&norm_root) {
                Ok(norm_cand)
            } else {
                Err(format!(
                    "Blocked link outside workspace: {}",
                    candidate.display()
                ))
            }
        }
    }
}

pub fn resolve_markdown_link(
    href: &str,
    doc_path: &Path,
    workspace_root: &Path,
) -> MarkdownLinkTarget {
    let trimmed = href.trim();
    if trimmed.is_empty() {
        return MarkdownLinkTarget::Blocked("Empty link".to_string());
    }

    if let Some(frag) = trimmed.strip_prefix('#') {
        return MarkdownLinkTarget::Anchor(frag.trim().to_ascii_lowercase());
    }

    // Detect URI scheme (`scheme:...`) before any `/`, `?`, or `#`.
    let scheme_end = trimmed.find([':', '/', '?', '#']);
    if let Some(idx) = scheme_end
        && trimmed.as_bytes()[idx] == b':'
    {
        let scheme = &trimmed[..idx];
        let valid_scheme = !scheme.is_empty()
            && scheme
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'));
        if valid_scheme {
            let lower = scheme.to_ascii_lowercase();
            if lower == "http" || lower == "https" {
                return MarkdownLinkTarget::ExternalUrl(trimmed.to_string());
            }
            if lower == "file" {
                let raw_after = trimmed[idx + 1..].trim_start_matches("//");
                let (path_part, frag_part) = match raw_after.split_once('#') {
                    Some((p, f)) => (p, Some(f)),
                    None => (raw_after, None),
                };
                let line = frag_part.and_then(parse_line_fragment);
                let candidate = PathBuf::from(path_part);
                return match resolve_contained_path(candidate, workspace_root) {
                    Ok(path) => MarkdownLinkTarget::WorkspaceFile { path, line },
                    Err(reason) => MarkdownLinkTarget::Blocked(reason),
                };
            }
            return MarkdownLinkTarget::Blocked(format!(
                "Blocked unsupported URI scheme `{lower}:`"
            ));
        }
    }

    let (without_frag, frag_part) = match trimmed.split_once('#') {
        Some((p, f)) => (p, Some(f)),
        None => (trimmed, None),
    };
    let path_part = without_frag
        .split_once('?')
        .map(|(p, _)| p)
        .unwrap_or(without_frag);
    let line = frag_part.and_then(parse_line_fragment);

    if path_part.is_empty() {
        if let Some(frag) = frag_part {
            return MarkdownLinkTarget::Anchor(frag.trim().to_ascii_lowercase());
        }
        return MarkdownLinkTarget::Blocked("Empty link target".to_string());
    }

    let candidate = if let Some(rel_to_root) = path_part.strip_prefix('/') {
        workspace_root.join(rel_to_root)
    } else {
        let base_dir = doc_path.parent().unwrap_or(workspace_root);
        base_dir.join(path_part)
    };

    match resolve_contained_path(candidate, workspace_root) {
        Ok(path) => MarkdownLinkTarget::WorkspaceFile { path, line },
        Err(reason) => MarkdownLinkTarget::Blocked(reason),
    }
}

fn percent_decode_path(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(10 + (b - b'a')),
        b'A'..=b'F' => Some(10 + (b - b'A')),
        _ => None,
    }
}

fn strip_colon_line_col(path_str: &str) -> (&str, Option<u32>, Option<u32>) {
    if let Some((before, last)) = path_str.rsplit_once(':')
        && !last.is_empty()
        && last.bytes().all(|b| b.is_ascii_digit())
        && let Ok(n_last) = last.parse::<u32>()
    {
        if let Some((before2, mid)) = before.rsplit_once(':')
            && !mid.is_empty()
            && mid.bytes().all(|b| b.is_ascii_digit())
            && !before2.is_empty()
            && let Ok(n_line) = mid.parse::<u32>()
        {
            return (before2, (n_line > 0).then_some(n_line), (n_last > 0).then_some(n_last));
        }
        if !before.is_empty() {
            return (before, (n_last > 0).then_some(n_last), None);
        }
    }
    (path_str, None, None)
}

/// Resolves markdown links clicked inside plugin panels (such as ACP Chat).
/// Unlike `resolve_markdown_link`, this permits local `file://` and absolute paths
/// outside `workspace_root` (e.g. brain artifacts/plans) so they open in TulStudio.
pub fn resolve_plugin_markdown_link(href: &str, workspace_root: &Path) -> PluginLinkTarget {
    let trimmed = href.trim();
    if trimmed.is_empty() {
        return PluginLinkTarget::Blocked("Empty link".to_string());
    }

    let scheme_end = trimmed.find([':', '/', '?', '#']);
    if let Some(idx) = scheme_end
        && trimmed.as_bytes()[idx] == b':'
    {
        let scheme = &trimmed[..idx];
        let valid_scheme = !scheme.is_empty()
            && scheme
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'));
        if valid_scheme {
            let lower = scheme.to_ascii_lowercase();
            if lower == "http" || lower == "https" {
                return PluginLinkTarget::ExternalUrl(trimmed.to_string());
            }
            if lower == "file" {
                let after_scheme = &trimmed[idx + 1..];
                let raw_path = if let Some(rest) = after_scheme.strip_prefix("//localhost/") {
                    format!("/{rest}")
                } else if let Some(rest) = after_scheme.strip_prefix("//") {
                    rest.to_string()
                } else {
                    after_scheme.to_string()
                };
                let (without_frag, frag_part) = match raw_path.split_once('#') {
                    Some((p, f)) => (p, Some(f)),
                    None => (raw_path.as_str(), None),
                };
                let without_query = without_frag
                    .split_once('?')
                    .map(|(p, _)| p)
                    .unwrap_or(without_frag);
                let (path_no_lc, colon_line, colon_col) = strip_colon_line_col(without_query);
                let line = frag_part.and_then(parse_line_fragment).or(colon_line);
                let decoded = percent_decode_path(path_no_lc);
                let path = PathBuf::from(decoded);
                return PluginLinkTarget::LocalFile {
                    path,
                    line,
                    col: colon_col,
                };
            }
            return PluginLinkTarget::Blocked(format!(
                "Blocked unsupported URI scheme `{lower}:`"
            ));
        }
    }

    let (without_frag, frag_part) = match trimmed.split_once('#') {
        Some((p, f)) => (p, Some(f)),
        None => (trimmed, None),
    };
    let without_query = without_frag
        .split_once('?')
        .map(|(p, _)| p)
        .unwrap_or(without_frag);
    let (path_no_lc, colon_line, colon_col) = strip_colon_line_col(without_query);
    let line = frag_part.and_then(parse_line_fragment).or(colon_line);
    let decoded = percent_decode_path(path_no_lc);
    if decoded.is_empty() {
        return PluginLinkTarget::Blocked("Empty link target".to_string());
    }
    let raw = PathBuf::from(&decoded);
    let path = if raw.is_absolute() {
        raw
    } else {
        workspace_root.join(raw)
    };
    PluginLinkTarget::LocalFile {
        path,
        line,
        col: colon_col,
    }
}

pub fn prepare_markdown_preview(
    src: &str,
    max_bytes: usize,
    max_lines: usize,
) -> PreparedMarkdown {
    let total_bytes = src.len();
    let total_lines = src.lines().count();
    let headings = extract_markdown_headings(src);
    let (frontmatter, body_slice) = split_frontmatter(src);

    let mut truncated = false;
    let mut kept = String::new();
    let mut kept_lines = 0usize;

    for chunk in body_slice.split_inclusive('\n') {
        if kept.len() + chunk.len() > max_bytes || kept_lines + 1 > max_lines {
            truncated = true;
            break;
        }
        kept.push_str(chunk);
        kept_lines += 1;
    }

    // Handle single huge line without newline exceeding max_bytes
    if !truncated && body_slice.len() > kept.len() {
        let rem = &body_slice[kept.len()..];
        if rem.len() <= max_bytes.saturating_sub(kept.len()) && kept_lines < max_lines {
            kept.push_str(rem);
        } else {
            truncated = true;
            let avail = max_bytes.saturating_sub(kept.len());
            if avail > 0 {
                let mut end = avail.min(rem.len());
                while end > 0 && !rem.is_char_boundary(end) {
                    end -= 1;
                }
                kept.push_str(&rem[..end]);
            }
        }
    }

    if truncated {
        kept.push_str(&format!(
            "\n\n---\n\n> **Preview truncated**: Showing first {kept_lines} lines ({} bytes) of {total_lines} lines ({total_bytes} bytes).",
            kept.len()
        ));
    }

    PreparedMarkdown {
        frontmatter,
        body: kept,
        headings,
        truncated,
        total_lines,
        total_bytes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_markdown_extensions_case_insensitively() {
        assert!(is_markdown_path(Path::new("README.md")));
        assert!(is_markdown_path(Path::new("docs/GUIDE.MD")));
        assert!(is_markdown_path(Path::new("notes.markdown")));
        assert!(is_markdown_path(Path::new("component.mdx")));
        assert!(!is_markdown_path(Path::new("main.rs")));
        assert!(!is_markdown_path(Path::new("Makefile")));
    }

    #[test]
    fn splits_yaml_frontmatter_and_ignores_body_rules() {
        let doc = "---\ntitle: Architecture\nauthor: TulStudio\n# comment\n---\n# Heading\nBody";
        let (fm, body) = split_frontmatter(doc);
        assert_eq!(
            fm,
            Some(vec![
                ("title".to_string(), "Architecture".to_string()),
                ("author".to_string(), "TulStudio".to_string()),
            ])
        );
        assert_eq!(body, "# Heading\nBody");

        let crlf_doc = "---\r\nstatus: Draft\r\n---\r\nHello";
        let (fm2, body2) = split_frontmatter(crlf_doc);
        assert_eq!(
            fm2,
            Some(vec![("status".to_string(), "Draft".to_string())])
        );
        assert_eq!(body2, "Hello");

        let unclosed = "---\ntitle: Missing Close\n# Heading";
        let (fm3, body3) = split_frontmatter(unclosed);
        assert_eq!(fm3, None);
        assert_eq!(body3, unclosed);

        let hr_only = "\n---\n# Not Frontmatter";
        let (fm4, body4) = split_frontmatter(hr_only);
        assert_eq!(fm4, None);
        assert_eq!(body4, hr_only);
    }

    #[test]
    fn extracts_headings_skipping_fenced_blocks_and_deduplicates_slugs() {
        let doc = "\
# Intro
Some text
```rust
# Not a heading
## Also in backtick fence
```
~~~bash
### Not a heading in tilde fence
~~~
## Setup Guide ##
### Setup Guide
### Setup Guide
###### Deep Section
";
        let headings = extract_markdown_headings(doc);
        assert_eq!(
            headings,
            vec![
                MarkdownHeading {
                    level: 1,
                    title: "Intro".to_string(),
                    slug: "intro".to_string(),
                    line: 1,
                },
                MarkdownHeading {
                    level: 2,
                    title: "Setup Guide".to_string(),
                    slug: "setup-guide".to_string(),
                    line: 10,
                },
                MarkdownHeading {
                    level: 3,
                    title: "Setup Guide".to_string(),
                    slug: "setup-guide-1".to_string(),
                    line: 11,
                },
                MarkdownHeading {
                    level: 3,
                    title: "Setup Guide".to_string(),
                    slug: "setup-guide-2".to_string(),
                    line: 12,
                },
                MarkdownHeading {
                    level: 6,
                    title: "Deep Section".to_string(),
                    slug: "deep-section".to_string(),
                    line: 13,
                },
            ]
        );
    }

    #[test]
    fn resolves_links_and_blocks_traversal_and_unsafe_schemes() {
        let root = Path::new("/workspace/repo");
        let doc = Path::new("/workspace/repo/docs/guide.md");

        assert_eq!(
            resolve_markdown_link("#Setup-Guide", doc, root),
            MarkdownLinkTarget::Anchor("setup-guide".to_string())
        );

        assert_eq!(
            resolve_markdown_link("https://example.com/docs?q=1#top", doc, root),
            MarkdownLinkTarget::ExternalUrl("https://example.com/docs?q=1#top".to_string())
        );

        assert_eq!(
            resolve_markdown_link("../crates/tul-studio/src/lib.rs#L42-L50", doc, root),
            MarkdownLinkTarget::WorkspaceFile {
                path: PathBuf::from("/workspace/repo/crates/tul-studio/src/lib.rs"),
                line: Some(42),
            }
        );

        assert_eq!(
            resolve_markdown_link("sibling.md#L7", doc, root),
            MarkdownLinkTarget::WorkspaceFile {
                path: PathBuf::from("/workspace/repo/docs/sibling.md"),
                line: Some(7),
            }
        );

        assert!(matches!(
            resolve_markdown_link("../../etc/passwd", doc, root),
            MarkdownLinkTarget::Blocked(_)
        ));
        assert!(matches!(
            resolve_markdown_link("javascript:alert(1)", doc, root),
            MarkdownLinkTarget::Blocked(_)
        ));
        assert!(matches!(
            resolve_markdown_link("data:text/html,<script>alert(1)</script>", doc, root),
            MarkdownLinkTarget::Blocked(_)
        ));
        assert!(matches!(
            resolve_markdown_link("file:///etc/passwd", doc, root),
            MarkdownLinkTarget::Blocked(_)
        ));
    }

    #[test]
    fn prepares_preview_and_truncates_large_buffers() {
        let small = "---\ntitle: Demo\n---\n# Hi\nHello world\n";
        let prep_small = prepare_markdown_preview(small, 1024, 100);
        assert!(!prep_small.truncated);
        assert_eq!(prep_small.headings.len(), 1);
        assert_eq!(prep_small.body, "# Hi\nHello world\n");

        let large = "line\n".repeat(50);
        let prep_large = prepare_markdown_preview(&large, 1024, 10);
        assert!(prep_large.truncated);
        assert!(prep_large.body.contains("Preview truncated"));
        assert_eq!(prep_large.total_lines, 50);
    }

    #[test]
    fn resolves_plugin_markdown_links_including_external_file_uris_and_percent_encoding() {
        let root = Path::new("/Users/dev/project");
        assert_eq!(
            resolve_plugin_markdown_link("file:///Users/dev/project/src/main.rs#L10-L20", root),
            PluginLinkTarget::LocalFile {
                path: PathBuf::from("/Users/dev/project/src/main.rs"),
                line: Some(10),
                col: None,
            }
        );
        assert_eq!(
            resolve_plugin_markdown_link(
                "file:///Users/dev/.gemini/brain/My%20Plan/notes.md:42:8",
                root
            ),
            PluginLinkTarget::LocalFile {
                path: PathBuf::from("/Users/dev/.gemini/brain/My Plan/notes.md"),
                line: Some(42),
                col: Some(8),
            }
        );
        assert_eq!(
            resolve_plugin_markdown_link("crates/tul-studio/src/lib.rs#L7", root),
            PluginLinkTarget::LocalFile {
                path: PathBuf::from("/Users/dev/project/crates/tul-studio/src/lib.rs"),
                line: Some(7),
                col: None,
            }
        );
        assert_eq!(
            resolve_plugin_markdown_link("https://example.com/docs", root),
            PluginLinkTarget::ExternalUrl("https://example.com/docs".to_string())
        );
        assert!(matches!(
            resolve_plugin_markdown_link("javascript:alert(1)", root),
            PluginLinkTarget::Blocked(_)
        ));
    }
}
