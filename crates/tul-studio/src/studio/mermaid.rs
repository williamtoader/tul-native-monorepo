use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use gpui_kit::{Hsla, RenderImage};
use tul_gpui::{Theme, ThemeId};

pub const MAX_MERMAID_BYTES: usize = 32 * 1024;
pub const MAX_MERMAID_NODES: usize = 200;
pub const MAX_MERMAID_EDGES: usize = 300;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MermaidDiagramKind {
    Flowchart,
    Sequence,
    State,
    Class,
    Er,
    Unsupported(String),
}

impl MermaidDiagramKind {
    pub fn badge(&self) -> String {
        match self {
            Self::Flowchart => "Flowchart".to_string(),
            Self::Sequence => "Sequence".to_string(),
            Self::State => "State".to_string(),
            Self::Class => "Class".to_string(),
            Self::Er => "ER".to_string(),
            Self::Unsupported(kind) => {
                if kind.is_empty() {
                    "Mermaid".to_string()
                } else {
                    kind.clone()
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MermaidRenderKey {
    pub content_hash: u64,
    pub theme_id: ThemeId,
    pub scale_factor_x100: u16,
}

#[derive(Clone)]
pub enum MermaidRenderResult {
    Ready {
        image: Arc<RenderImage>,
        svg: String,
        width: u32,
        height: u32,
    },
    Error {
        message: String,
    },
    Unsupported {
        kind: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MermaidRenderError {
    Empty,
    TooLarge(String),
    Unsupported(String),
    Parse(String),
}

impl std::fmt::Display for MermaidRenderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => write!(f, "Empty Mermaid diagram"),
            Self::TooLarge(m) | Self::Parse(m) => write!(f, "{m}"),
            Self::Unsupported(k) => write!(f, "Unsupported Mermaid diagram type: {k}"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct MermaidPalette {
    pub is_dark: bool,
    pub bg: String,
    pub surface: String,
    pub header_bg: String,
    pub subgraph_bg: String,
    pub border: String,
    pub accent: String,
    pub text: String,
    pub text_muted: String,
    pub edge: String,
    pub label_bg: String,
}

fn hsla_to_rgba_u8(c: Hsla) -> (u8, u8, u8, f32) {
    let h = c.h.rem_euclid(1.0);
    let s = c.s.clamp(0.0, 1.0);
    let l = c.l.clamp(0.0, 1.0);
    let (r, g, b) = if s == 0.0 {
        (l, l, l)
    } else {
        let q = if l < 0.5 {
            l * (1.0 + s)
        } else {
            l + s - l * s
        };
        let p = 2.0 * l - q;
        let hue_to_rgb = |t: f32| {
            let t = t.rem_euclid(1.0);
            if t < 1.0 / 6.0 {
                p + (q - p) * 6.0 * t
            } else if t < 0.5 {
                q
            } else if t < 2.0 / 3.0 {
                p + (q - p) * (2.0 / 3.0 - t) * 6.0
            } else {
                p
            }
        };
        (
            hue_to_rgb(h + 1.0 / 3.0),
            hue_to_rgb(h),
            hue_to_rgb(h - 1.0 / 3.0),
        )
    };
    (
        (r * 255.0).round().clamp(0.0, 255.0) as u8,
        (g * 255.0).round().clamp(0.0, 255.0) as u8,
        (b * 255.0).round().clamp(0.0, 255.0) as u8,
        c.a.clamp(0.0, 1.0),
    )
}

fn hsla_to_css(c: Hsla) -> String {
    let (r, g, b, a) = hsla_to_rgba_u8(c);
    if a >= 0.995 {
        format!("#{r:02x}{g:02x}{b:02x}")
    } else {
        format!("rgba({r},{g},{b},{a:.3})")
    }
}

fn blend_hex(fg: Hsla, bg: Hsla, alpha: f32) -> String {
    let (fr, fg_c, fb, _) = hsla_to_rgba_u8(fg);
    let (br, bg_c, bb, _) = hsla_to_rgba_u8(bg);
    let a = alpha.clamp(0.0, 1.0);
    let mix = |f: u8, b: u8| -> u8 {
        ((f as f32) * a + (b as f32) * (1.0 - a))
            .round()
            .clamp(0.0, 255.0) as u8
    };
    format!("#{:02x}{:02x}{:02x}", mix(fr, br), mix(fg_c, bg_c), mix(fb, bb))
}

impl MermaidPalette {
    pub fn from_theme(theme: &Theme) -> Self {
        let is_dark = !theme.id.is_light();
        Self {
            is_dark,
            bg: hsla_to_css(theme.bg_editor),
            surface: hsla_to_css(theme.bg_panel),
            header_bg: blend_hex(theme.accent, theme.bg_panel, 0.14),
            subgraph_bg: blend_hex(theme.bg_tab, theme.bg_editor, 0.75),
            border: blend_hex(theme.accent, theme.border, 0.35),
            accent: hsla_to_css(theme.accent),
            text: hsla_to_css(theme.text_primary),
            text_muted: hsla_to_css(theme.text_secondary),
            edge: blend_hex(theme.text_secondary, theme.accent, 0.35),
            label_bg: hsla_to_css(theme.bg_editor),
        }
    }
}

pub fn hash_mermaid_source(src: &str) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in src.as_bytes() {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

pub fn extract_mermaid_blocks(markdown_src: &str) -> Vec<(u64, String)> {
    let mut out = Vec::new();
    let mut fence: Option<(char, usize, bool)> = None;
    let mut buf = String::new();

    for raw_line in markdown_src.lines() {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let leading = line.bytes().take_while(|&b| b == b' ').count();
        let trimmed = &line[leading..];

        if let Some((f_char, f_len, is_mermaid)) = fence {
            if leading <= 3 {
                let run = trimmed.chars().take_while(|&c| c == f_char).count();
                if run >= f_len && trimmed[run * f_char.len_utf8()..].trim().is_empty() {
                    if is_mermaid {
                        let hash = hash_mermaid_source(&buf);
                        out.push((hash, buf.clone()));
                        buf.clear();
                    }
                    fence = None;
                    continue;
                }
            }
            if is_mermaid {
                if !buf.is_empty() {
                    buf.push('\n');
                }
                buf.push_str(line);
            }
            continue;
        }

        if leading <= 3
            && let Some(first) = trimmed.chars().next()
            && (first == '`' || first == '~')
        {
            let run = trimmed.chars().take_while(|&c| c == first).count();
            if run >= 3 {
                let info = trimmed[run * first.len_utf8()..].trim();
                if first == '~' || !info.contains('`') {
                    let lang = info.split_whitespace().next().unwrap_or("");
                    let is_mermaid = lang.eq_ignore_ascii_case("mermaid");
                    buf.clear();
                    fence = Some((first, run, is_mermaid));
                }
            }
        }
    }

    out
}

fn strip_mermaid_preamble(src: &str) -> Vec<&str> {
    let mut lines: Vec<&str> = src
        .lines()
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect();

    // Skip optional YAML frontmatter inside mermaid block (`--- ... ---`)
    if lines.first().is_some_and(|l| l.trim() == "---")
        && let Some(end_idx) = lines.iter().skip(1).position(|l| l.trim() == "---")
    {
        lines.drain(0..=end_idx + 1);
    }

    lines
        .into_iter()
        .filter(|l| {
            let t = l.trim();
            !t.is_empty() && !t.starts_with("%%")
        })
        .collect()
}

pub fn classify_mermaid_header(src: &str) -> Option<MermaidDiagramKind> {
    let lines = strip_mermaid_preamble(src);
    let first = lines.first()?.trim();
    let head = first.split_whitespace().next().unwrap_or("");
    let lower = head.to_ascii_lowercase();
    if lower == "flowchart" || lower == "graph" || lower == "flowchart-v2" {
        Some(MermaidDiagramKind::Flowchart)
    } else if lower == "sequencediagram" {
        Some(MermaidDiagramKind::Sequence)
    } else if lower == "statediagram" || lower == "statediagram-v2" {
        Some(MermaidDiagramKind::State)
    } else if lower == "classdiagram" || lower == "classdiagram-v2" {
        Some(MermaidDiagramKind::Class)
    } else if lower == "erdiagram" {
        Some(MermaidDiagramKind::Er)
    } else {
        Some(MermaidDiagramKind::Unsupported(head.to_string()))
    }
}

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn normalize_br(s: &str) -> String {
    s.replace("<br/>", "\n")
        .replace("<br />", "\n")
        .replace("<br>", "\n")
        .replace("\\n", "\n")
}

fn wrap_label(raw: &str, max_chars: usize) -> Vec<String> {
    let normalized = normalize_br(raw);
    let mut lines = Vec::new();
    for para in normalized.lines() {
        let trimmed = para.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut current = String::new();
        for word in trimmed.split_whitespace() {
            if current.is_empty() {
                current.push_str(word);
            } else if current.chars().count() + 1 + word.chars().count() <= max_chars {
                current.push(' ');
                current.push_str(word);
            } else {
                lines.push(current);
                current = word.to_string();
            }
        }
        if !current.is_empty() {
            lines.push(current);
        }
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

fn text_width_est(lines: &[String], font_size: f32) -> f32 {
    let max_chars = lines
        .iter()
        .map(|l| l.chars().count())
        .max()
        .unwrap_or(1)
        .max(1);
    (max_chars as f32) * (font_size * 0.58)
}

struct SvgBuilder {
    body: String,
    min_x: f32,
    min_y: f32,
    max_x: f32,
    max_y: f32,
}

impl SvgBuilder {
    fn new() -> Self {
        Self {
            body: String::new(),
            min_x: f32::INFINITY,
            min_y: f32::INFINITY,
            max_x: f32::NEG_INFINITY,
            max_y: f32::NEG_INFINITY,
        }
    }

    fn expand(&mut self, x: f32, y: f32) {
        self.min_x = self.min_x.min(x);
        self.min_y = self.min_y.min(y);
        self.max_x = self.max_x.max(x);
        self.max_y = self.max_y.max(y);
    }

    fn expand_rect(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.expand(x, y);
        self.expand(x + w, y + h);
    }

    fn rect(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        rx: f32,
        fill: &str,
        stroke: &str,
        stroke_w: f32,
        dashed: bool,
    ) {
        self.expand_rect(x, y, w, h);
        let dash = if dashed {
            " stroke-dasharray=\"5 4\""
        } else {
            ""
        };
        self.body.push_str(&format!(
            "<rect x=\"{x:.1}\" y=\"{y:.1}\" width=\"{w:.1}\" height=\"{h:.1}\" rx=\"{rx:.1}\" fill=\"{fill}\" stroke=\"{stroke}\" stroke-width=\"{stroke_w:.1}\"{dash}/>\n"
        ));
    }

    fn circle(&mut self, cx: f32, cy: f32, r: f32, fill: &str, stroke: &str, stroke_w: f32) {
        self.expand_rect(cx - r, cy - r, r * 2.0, r * 2.0);
        self.body.push_str(&format!(
            "<circle cx=\"{cx:.1}\" cy=\"{cy:.1}\" r=\"{r:.1}\" fill=\"{fill}\" stroke=\"{stroke}\" stroke-width=\"{stroke_w:.1}\"/>\n"
        ));
    }

    fn polygon(&mut self, pts: &[(f32, f32)], fill: &str, stroke: &str, stroke_w: f32) {
        let mut pts_str = String::new();
        for (i, &(x, y)) in pts.iter().enumerate() {
            self.expand(x, y);
            if i > 0 {
                pts_str.push(' ');
            }
            pts_str.push_str(&format!("{x:.1},{y:.1}"));
        }
        self.body.push_str(&format!(
            "<polygon points=\"{pts_str}\" fill=\"{fill}\" stroke=\"{stroke}\" stroke-width=\"{stroke_w:.1}\"/>\n"
        ));
    }

    fn line(
        &mut self,
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        stroke: &str,
        stroke_w: f32,
        dashed: bool,
        marker_end: Option<&str>,
    ) {
        self.expand(x1, y1);
        self.expand(x2, y2);
        let dash = if dashed {
            " stroke-dasharray=\"5 4\""
        } else {
            ""
        };
        let marker = marker_end
            .map(|m| format!(" marker-end=\"url(#{m})\""))
            .unwrap_or_default();
        self.body.push_str(&format!(
            "<line x1=\"{x1:.1}\" y1=\"{y1:.1}\" x2=\"{x2:.1}\" y2=\"{y2:.1}\" stroke=\"{stroke}\" stroke-width=\"{stroke_w:.1}\"{dash}{marker}/>\n"
        ));
    }

    fn path_cubic(
        &mut self,
        x1: f32,
        y1: f32,
        cx1: f32,
        cy1: f32,
        cx2: f32,
        cy2: f32,
        x2: f32,
        y2: f32,
        stroke: &str,
        stroke_w: f32,
        dashed: bool,
        marker_end: Option<&str>,
    ) {
        self.expand(x1, y1);
        self.expand(cx1, cy1);
        self.expand(cx2, cy2);
        self.expand(x2, y2);
        let dash = if dashed {
            " stroke-dasharray=\"5 4\""
        } else {
            ""
        };
        let marker = marker_end
            .map(|m| format!(" marker-end=\"url(#{m})\""))
            .unwrap_or_default();
        self.body.push_str(&format!(
            "<path d=\"M {x1:.1} {y1:.1} C {cx1:.1} {cy1:.1}, {cx2:.1} {cy2:.1}, {x2:.1} {y2:.1}\" fill=\"none\" stroke=\"{stroke}\" stroke-width=\"{stroke_w:.1}\"{dash}{marker}/>\n"
        ));
    }

    fn text(
        &mut self,
        x: f32,
        y: f32,
        text: &str,
        size: f32,
        fill: &str,
        anchor: &str,
        bold: bool,
    ) {
        let est_w = (text.chars().count() as f32) * size * 0.58;
        match anchor {
            "middle" => {
                self.expand(x - est_w * 0.5, y - size);
                self.expand(x + est_w * 0.5, y + 4.0);
            }
            "end" => {
                self.expand(x - est_w, y - size);
                self.expand(x, y + 4.0);
            }
            _ => {
                self.expand(x, y - size);
                self.expand(x + est_w, y + 4.0);
            }
        }
        let weight = if bold { " font-weight=\"600\"" } else { "" };
        let escaped = xml_escape(text);
        self.body.push_str(&format!(
            "<text x=\"{x:.1}\" y=\"{y:.1}\" font-family=\"Inter, Helvetica Neue, Arial, sans-serif\" font-size=\"{size:.1}\" fill=\"{fill}\" text-anchor=\"{anchor}\"{weight}>{escaped}</text>\n"
        ));
    }

    fn text_lines_centered(
        &mut self,
        cx: f32,
        cy: f32,
        lines: &[String],
        size: f32,
        line_h: f32,
        fill: &str,
        bold: bool,
    ) {
        let total_h = (lines.len() as f32) * line_h;
        let first_baseline = cy - total_h * 0.5 + size * 0.85;
        for (i, line) in lines.iter().enumerate() {
            let y = first_baseline + (i as f32) * line_h;
            self.text(cx, y, line, size, fill, "middle", bold);
        }
    }

    fn finish(self, palette: &MermaidPalette) -> (String, u32, u32) {
        let pad = 24.0;
        let (min_x, min_y, w, h) = if self.min_x.is_finite() {
            let vx = self.min_x - pad;
            let vy = self.min_y - pad;
            let vw = (self.max_x - self.min_x + pad * 2.0).max(160.0);
            let vh = (self.max_y - self.min_y + pad * 2.0).max(90.0);
            (vx, vy, vw, vh)
        } else {
            (0.0, 0.0, 240.0, 120.0)
        };
        let iw = w.ceil() as u32;
        let ih = h.ceil() as u32;
        let svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{iw}\" height=\"{ih}\" viewBox=\"{min_x:.1} {min_y:.1} {w:.1} {h:.1}\">\n\
<defs>\n\
  <marker id=\"arrow\" viewBox=\"0 0 10 10\" refX=\"9\" refY=\"5\" markerWidth=\"7\" markerHeight=\"7\" orient=\"auto-start-reverse\">\n\
    <path d=\"M 0 1 L 10 5 L 0 9 z\" fill=\"{edge}\"/>\n\
  </marker>\n\
  <marker id=\"arrow-accent\" viewBox=\"0 0 10 10\" refX=\"9\" refY=\"5\" markerWidth=\"7\" markerHeight=\"7\" orient=\"auto-start-reverse\">\n\
    <path d=\"M 0 1 L 10 5 L 0 9 z\" fill=\"{accent}\"/>\n\
  </marker>\n\
  <marker id=\"open-triangle\" viewBox=\"0 0 12 12\" refX=\"11\" refY=\"6\" markerWidth=\"9\" markerHeight=\"9\" orient=\"auto-start-reverse\">\n\
    <path d=\"M 1 1 L 11 6 L 1 11 z\" fill=\"{bg}\" stroke=\"{edge}\" stroke-width=\"1.4\"/>\n\
  </marker>\n\
  <marker id=\"diamond-filled\" viewBox=\"0 0 12 12\" refX=\"11\" refY=\"6\" markerWidth=\"9\" markerHeight=\"9\" orient=\"auto-start-reverse\">\n\
    <path d=\"M 1 6 L 6 1 L 11 6 L 6 11 z\" fill=\"{edge}\"/>\n\
  </marker>\n\
  <marker id=\"diamond-open\" viewBox=\"0 0 12 12\" refX=\"11\" refY=\"6\" markerWidth=\"9\" markerHeight=\"9\" orient=\"auto-start-reverse\">\n\
    <path d=\"M 1 6 L 6 1 L 11 6 L 6 11 z\" fill=\"{bg}\" stroke=\"{edge}\" stroke-width=\"1.4\"/>\n\
  </marker>\n\
</defs>\n\
<rect x=\"{min_x:.1}\" y=\"{min_y:.1}\" width=\"{w:.1}\" height=\"{h:.1}\" fill=\"{bg}\"/>\n\
{body}</svg>\n",
            edge = palette.edge,
            accent = palette.accent,
            bg = palette.bg,
            body = self.body,
        );
        (svg, iw, ih)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FlowDir {
    Td,
    Bt,
    Lr,
    Rl,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum NodeShape {
    Rect,
    Round,
    Diamond,
    Circle,
    Stadium,
    StartCircle,
    EndCircle,
    UmlBox,
    ErBox,
}

#[derive(Clone)]
struct GraphNode {
    id: String,
    label: String,
    shape: NodeShape,
    subgraph: Option<usize>,
    comp1: Vec<String>,
    comp2: Vec<String>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    rank: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EdgeStyle {
    SolidArrow,
    SolidLine,
    DashedArrow,
    ThickArrow,
    InheritArrow,
    ComposeArrow,
    AggregateArrow,
}

#[derive(Clone)]
struct GraphEdge {
    from: usize,
    to: usize,
    label: String,
    style: EdgeStyle,
}

#[derive(Clone)]
struct SubgraphBox {
    title: String,
    nodes: Vec<usize>,
}

struct GraphModel {
    dir: FlowDir,
    nodes: Vec<GraphNode>,
    node_index: HashMap<String, usize>,
    edges: Vec<GraphEdge>,
    subgraphs: Vec<SubgraphBox>,
}

impl GraphModel {
    fn new(dir: FlowDir) -> Self {
        Self {
            dir,
            nodes: Vec::new(),
            node_index: HashMap::new(),
            edges: Vec::new(),
            subgraphs: Vec::new(),
        }
    }

    fn ensure_node(
        &mut self,
        id: &str,
        label: Option<String>,
        shape: Option<NodeShape>,
        subgraph: Option<usize>,
    ) -> Result<usize, MermaidRenderError> {
        if let Some(&idx) = self.node_index.get(id) {
            if let Some(lbl) = label
                && self.nodes[idx].label == self.nodes[idx].id
            {
                self.nodes[idx].label = lbl;
            }
            if let Some(sh) = shape
                && self.nodes[idx].shape == NodeShape::Rect
            {
                self.nodes[idx].shape = sh;
            }
            if let Some(sg) = subgraph {
                if self.nodes[idx].subgraph.is_none() {
                    self.nodes[idx].subgraph = Some(sg);
                }
                if !self.subgraphs[sg].nodes.contains(&idx) {
                    self.subgraphs[sg].nodes.push(idx);
                }
            }
            return Ok(idx);
        }

        if self.nodes.len() >= MAX_MERMAID_NODES {
            return Err(MermaidRenderError::TooLarge(format!(
                "Mermaid diagram exceeds {MAX_MERMAID_NODES} node limit"
            )));
        }

        let idx = self.nodes.len();
        self.node_index.insert(id.to_string(), idx);
        self.nodes.push(GraphNode {
            id: id.to_string(),
            label: label.unwrap_or_else(|| id.to_string()),
            shape: shape.unwrap_or(NodeShape::Rect),
            subgraph,
            comp1: Vec::new(),
            comp2: Vec::new(),
            x: 0.0,
            y: 0.0,
            w: 110.0,
            h: 40.0,
            rank: 0,
        });
        if let Some(sg) = subgraph {
            self.subgraphs[sg].nodes.push(idx);
        }
        Ok(idx)
    }

    fn add_edge(
        &mut self,
        from: usize,
        to: usize,
        label: String,
        style: EdgeStyle,
    ) -> Result<(), MermaidRenderError> {
        if self.edges.len() >= MAX_MERMAID_EDGES {
            return Err(MermaidRenderError::TooLarge(format!(
                "Mermaid diagram exceeds {MAX_MERMAID_EDGES} edge limit"
            )));
        }
        self.edges.push(GraphEdge {
            from,
            to,
            label,
            style,
        });
        Ok(())
    }
}

fn unquote(s: &str) -> String {
    let t = s.trim();
    if t.len() >= 2
        && ((t.starts_with('"') && t.ends_with('"')) || (t.starts_with('\'') && t.ends_with('\'')))
    {
        t[1..t.len() - 1].to_string()
    } else {
        t.to_string()
    }
}

fn parse_node_token(raw: &str) -> (String, Option<String>, Option<NodeShape>) {
    let t = raw.trim();
    let delim_pos = t.find(['[', '(', '{']);
    let Some(pos) = delim_pos else {
        return (t.to_string(), None, None);
    };
    let id = t[..pos].trim().to_string();
    let rest = t[pos..].trim();

    let (shape, inner) = if rest.starts_with("([") && rest.ends_with("])") && rest.len() >= 4 {
        (NodeShape::Stadium, &rest[2..rest.len() - 2])
    } else if rest.starts_with("((") && rest.ends_with("))") && rest.len() >= 4 {
        (NodeShape::Circle, &rest[2..rest.len() - 2])
    } else if rest.starts_with("[(") && rest.ends_with(")]") && rest.len() >= 4 {
        (NodeShape::Round, &rest[2..rest.len() - 2])
    } else if rest.starts_with("[[") && rest.ends_with("]]") && rest.len() >= 4 {
        (NodeShape::Rect, &rest[2..rest.len() - 2])
    } else if rest.starts_with('[') && rest.ends_with(']') && rest.len() >= 2 {
        (NodeShape::Rect, &rest[1..rest.len() - 1])
    } else if rest.starts_with('(') && rest.ends_with(')') && rest.len() >= 2 {
        (NodeShape::Round, &rest[1..rest.len() - 1])
    } else if rest.starts_with('{') && rest.ends_with('}') && rest.len() >= 2 {
        (NodeShape::Diamond, &rest[1..rest.len() - 1])
    } else {
        return (t.to_string(), None, None);
    };

    let clean_id = if id.is_empty() {
        t.to_string()
    } else {
        id
    };
    (clean_id, Some(unquote(inner)), Some(shape))
}

fn find_next_flow_arrow(s: &str) -> Option<(usize, usize, String, EdgeStyle)> {
    let bytes = s.as_bytes();
    let mut in_quote: Option<u8> = None;
    let mut brace_depth = 0i32;
    let mut i = 0usize;

    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = in_quote {
            if b == q {
                in_quote = None;
            }
            i += 1;
            continue;
        }
        if b == b'"' || b == b'\'' {
            in_quote = Some(b);
            i += 1;
            continue;
        }
        if matches!(b, b'[' | b'(' | b'{') {
            brace_depth += 1;
            i += 1;
            continue;
        }
        if matches!(b, b']' | b')' | b'}') {
            brace_depth = (brace_depth - 1).max(0);
            i += 1;
            continue;
        }
        if brace_depth > 0 {
            i += 1;
            continue;
        }

        let tail = &s[i..];
        let matched = if tail.starts_with("-.->") {
            Some((4, EdgeStyle::DashedArrow))
        } else if tail.starts_with("==>") {
            Some((3, EdgeStyle::ThickArrow))
        } else if tail.starts_with("-->") {
            Some((3, EdgeStyle::SolidArrow))
        } else if tail.starts_with("---") {
            Some((3, EdgeStyle::SolidLine))
        } else if tail.starts_with("-. ") {
            if let Some(end_rel) = tail[3..].find(".->") {
                let lbl = tail[3..3 + end_rel].trim().to_string();
                return Some((i, i + 3 + end_rel + 3, lbl, EdgeStyle::DashedArrow));
            }
            None
        } else if tail.starts_with("-- ") {
            if let Some(end_rel) = tail[3..].find("-->") {
                let lbl = tail[3..3 + end_rel].trim().to_string();
                return Some((i, i + 3 + end_rel + 3, lbl, EdgeStyle::SolidArrow));
            }
            if let Some(end_rel) = tail[3..].find("---") {
                let lbl = tail[3..3 + end_rel].trim().to_string();
                return Some((i, i + 3 + end_rel + 3, lbl, EdgeStyle::SolidLine));
            }
            None
        } else if tail.starts_with("== ") {
            if let Some(end_rel) = tail[3..].find("==>") {
                let lbl = tail[3..3 + end_rel].trim().to_string();
                return Some((i, i + 3 + end_rel + 3, lbl, EdgeStyle::ThickArrow));
            }
            None
        } else {
            None
        };

        if let Some((len, style)) = matched {
            let mut end = i + len;
            let mut label = String::new();
            let after = s[end..].trim_start();
            if let Some(rest_pipe) = after.strip_prefix('|')
                && let Some(close_pipe) = rest_pipe.find('|')
            {
                label = unquote(&rest_pipe[..close_pipe]);
                let ws = s[end..].len() - after.len();
                end += ws + 1 + close_pipe + 1;
            }
            return Some((i, end, label, style));
        }
        i += 1;
    }

    None
}

fn parse_flowchart(lines: &[&str]) -> Result<GraphModel, MermaidRenderError> {
    let header = lines[0].trim();
    let dir_tok = header.split_whitespace().nth(1).unwrap_or("TD");
    let dir = match dir_tok.to_ascii_uppercase().as_str() {
        "LR" => FlowDir::Lr,
        "RL" => FlowDir::Rl,
        "BT" => FlowDir::Bt,
        _ => FlowDir::Td,
    };

    let mut model = GraphModel::new(dir);
    let mut sg_stack: Vec<usize> = Vec::new();

    for &raw_line in &lines[1..] {
        for stmt in raw_line.split(';') {
            let line = stmt.trim();
            if line.is_empty() {
                continue;
            }
            let lower = line.to_ascii_lowercase();
            if lower.starts_with("classdef ")
                || lower.starts_with("style ")
                || lower.starts_with("linkstyle ")
                || lower.starts_with("click ")
                || lower.starts_with("class ")
            {
                continue;
            }
            if lower == "end" {
                sg_stack.pop();
                continue;
            }
            if lower.starts_with("subgraph ") {
                let rest = line[9..].trim();
                let title = if let Some(b1) = rest.find('[')
                    && let Some(b2) = rest.rfind(']')
                {
                    unquote(&rest[b1 + 1..b2])
                } else {
                    unquote(rest)
                };
                let sg_idx = model.subgraphs.len();
                model.subgraphs.push(SubgraphBox {
                    title,
                    nodes: Vec::new(),
                });
                sg_stack.push(sg_idx);
                continue;
            }
            if lower.starts_with("direction ") {
                continue;
            }

            let cur_sg = sg_stack.last().copied();
            let mut cursor = line;
            let mut prev_group: Vec<usize> = Vec::new();
            let mut pending_edge: Option<(String, EdgeStyle)> = None;

            loop {
                if let Some((a_start, a_end, lbl, style)) = find_next_flow_arrow(cursor) {
                    let left = cursor[..a_start].trim();
                    let mut cur_group = Vec::new();
                    for part in left.split('&') {
                        let tok = part.trim();
                        if !tok.is_empty() {
                            let (id, label, shape) = parse_node_token(tok);
                            let idx = model.ensure_node(&id, label, shape, cur_sg)?;
                            cur_group.push(idx);
                        }
                    }
                    if let Some((e_lbl, e_style)) = pending_edge.take() {
                        for &p in &prev_group {
                            for &c in &cur_group {
                                model.add_edge(p, c, e_lbl.clone(), e_style)?;
                            }
                        }
                    }
                    if !cur_group.is_empty() {
                        prev_group = cur_group;
                    }
                    pending_edge = Some((lbl, style));
                    cursor = cursor[a_end..].trim();
                } else {
                    let tail = cursor.trim();
                    if !tail.is_empty() {
                        let mut cur_group = Vec::new();
                        for part in tail.split('&') {
                            let tok = part.trim();
                            if !tok.is_empty() {
                                let (id, label, shape) = parse_node_token(tok);
                                let idx = model.ensure_node(&id, label, shape, cur_sg)?;
                                cur_group.push(idx);
                            }
                        }
                        if let Some((e_lbl, e_style)) = pending_edge.take() {
                            for &p in &prev_group {
                                for &c in &cur_group {
                                    model.add_edge(p, c, e_lbl.clone(), e_style)?;
                                }
                            }
                        }
                    } else if pending_edge.is_some() {
                        return Err(MermaidRenderError::Parse(format!(
                            "Incomplete edge near `{line}`"
                        )));
                    }
                    break;
                }
            }
        }
    }

    if model.nodes.is_empty() {
        return Err(MermaidRenderError::Parse(
            "No nodes or edges found in flowchart".to_string(),
        ));
    }
    Ok(model)
}

fn parse_state_diagram(lines: &[&str]) -> Result<GraphModel, MermaidRenderError> {
    let mut dir = FlowDir::Td;
    let mut model = GraphModel::new(dir);
    let mut sg_stack: Vec<usize> = Vec::new();
    let mut start_counter = 0usize;
    let mut end_counter = 0usize;

    for &raw_line in &lines[1..] {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let lower = line.to_ascii_lowercase();
        if lower.starts_with("direction ") {
            if lower.contains("lr") {
                dir = FlowDir::Lr;
                model.dir = dir;
            }
            continue;
        }
        if line == "}" {
            sg_stack.pop();
            continue;
        }
        if lower.starts_with("state ") {
            if let Some(brace_pos) = line.find('{') {
                let title = unquote(line[6..brace_pos].trim());
                let sg_idx = model.subgraphs.len();
                model.subgraphs.push(SubgraphBox {
                    title,
                    nodes: Vec::new(),
                });
                sg_stack.push(sg_idx);
                continue;
            }
            if let Some(as_pos) = lower.find(" as ") {
                let label = unquote(line[6..as_pos].trim());
                let id = line[as_pos + 4..].trim();
                model.ensure_node(
                    id,
                    Some(label),
                    Some(NodeShape::Round),
                    sg_stack.last().copied(),
                )?;
                continue;
            }
        }
        if lower.starts_with("note ") || lower == "end note" {
            continue;
        }

        if let Some(arrow_pos) = line.find("-->") {
            let left_raw = line[..arrow_pos].trim();
            let right_and_lbl = line[arrow_pos + 3..].trim();
            let (right_raw, lbl) = match right_and_lbl.split_once(':') {
                Some((r, l)) => (r.trim(), l.trim().to_string()),
                None => (right_and_lbl, String::new()),
            };
            let cur_sg = sg_stack.last().copied();
            let from_idx = if left_raw == "[*]" {
                start_counter += 1;
                model.ensure_node(
                    &format!("__start_{start_counter}"),
                    Some(String::new()),
                    Some(NodeShape::StartCircle),
                    cur_sg,
                )?
            } else {
                model.ensure_node(left_raw, None, Some(NodeShape::Round), cur_sg)?
            };
            let to_idx = if right_raw == "[*]" {
                end_counter += 1;
                model.ensure_node(
                    &format!("__end_{end_counter}"),
                    Some(String::new()),
                    Some(NodeShape::EndCircle),
                    cur_sg,
                )?
            } else {
                model.ensure_node(right_raw, None, Some(NodeShape::Round), cur_sg)?
            };
            model.add_edge(from_idx, to_idx, lbl, EdgeStyle::SolidArrow)?;
        } else if let Some((id_part, desc_part)) = line.split_once(':') {
            let id = id_part.trim();
            if !id.is_empty() {
                let idx = model.ensure_node(
                    id,
                    Some(format!("{id}\n{}", desc_part.trim())),
                    Some(NodeShape::Round),
                    sg_stack.last().copied(),
                )?;
                model.nodes[idx].label = format!("{id}\n{}", desc_part.trim());
            }
        }
    }

    if model.nodes.is_empty() {
        return Err(MermaidRenderError::Parse(
            "No states or transitions found in stateDiagram".to_string(),
        ));
    }
    Ok(model)
}

fn parse_class_diagram(lines: &[&str]) -> Result<GraphModel, MermaidRenderError> {
    let mut model = GraphModel::new(FlowDir::Td);
    let mut current_class: Option<usize> = None;

    let rel_tokens: &[(&str, EdgeStyle, bool)] = &[
        ("<|--", EdgeStyle::InheritArrow, true),
        ("--|>", EdgeStyle::InheritArrow, false),
        ("<|..", EdgeStyle::InheritArrow, true),
        ("..|>", EdgeStyle::InheritArrow, false),
        ("*--", EdgeStyle::ComposeArrow, true),
        ("--*", EdgeStyle::ComposeArrow, false),
        ("o--", EdgeStyle::AggregateArrow, true),
        ("--o", EdgeStyle::AggregateArrow, false),
        ("..>", EdgeStyle::DashedArrow, false),
        ("<..", EdgeStyle::DashedArrow, true),
        ("-->", EdgeStyle::SolidArrow, false),
        ("<--", EdgeStyle::SolidArrow, true),
        ("--", EdgeStyle::SolidLine, false),
    ];

    for &raw_line in &lines[1..] {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(cls_idx) = current_class {
            if line == "}" {
                current_class = None;
                continue;
            }
            if line.contains('(') {
                model.nodes[cls_idx].comp2.push(line.to_string());
            } else {
                model.nodes[cls_idx].comp1.push(line.to_string());
            }
            continue;
        }
        if line.to_ascii_lowercase().starts_with("direction ") {
            if line.to_ascii_uppercase().contains("LR") {
                model.dir = FlowDir::Lr;
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("class ") {
            let name = rest
                .trim_end_matches('{')
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim();
            if !name.is_empty() {
                let idx = model.ensure_node(name, Some(name.to_string()), Some(NodeShape::UmlBox), None)?;
                if line.ends_with('{') {
                    current_class = Some(idx);
                }
            }
            continue;
        }

        let mut matched_rel = false;
        for &(tok, style, reversed) in rel_tokens {
            if let Some(pos) = line.find(tok) {
                let left = line[..pos].trim();
                let right_rest = line[pos + tok.len()..].trim();
                let (right, lbl) = match right_rest.split_once(':') {
                    Some((r, l)) => (r.trim(), l.trim().to_string()),
                    None => (right_rest, String::new()),
                };
                let left_id = left.split_whitespace().next().unwrap_or("");
                let right_id = right.split_whitespace().last().unwrap_or("");
                if !left_id.is_empty() && !right_id.is_empty() {
                    let a = model.ensure_node(
                        left_id,
                        Some(left_id.to_string()),
                        Some(NodeShape::UmlBox),
                        None,
                    )?;
                    let b = model.ensure_node(
                        right_id,
                        Some(right_id.to_string()),
                        Some(NodeShape::UmlBox),
                        None,
                    )?;
                    if reversed {
                        model.add_edge(b, a, lbl, style)?;
                    } else {
                        model.add_edge(a, b, lbl, style)?;
                    }
                    matched_rel = true;
                    break;
                }
            }
        }
        if matched_rel {
            continue;
        }

        if let Some((cls_name, member)) = line.split_once(':') {
            let name = cls_name.trim();
            if !name.is_empty() {
                let idx = model.ensure_node(name, Some(name.to_string()), Some(NodeShape::UmlBox), None)?;
                let m = member.trim();
                if m.contains('(') {
                    model.nodes[idx].comp2.push(m.to_string());
                } else if !m.is_empty() {
                    model.nodes[idx].comp1.push(m.to_string());
                }
            }
        }
    }

    if model.nodes.is_empty() {
        return Err(MermaidRenderError::Parse(
            "No classes or relationships found in classDiagram".to_string(),
        ));
    }
    Ok(model)
}

fn parse_er_diagram(lines: &[&str]) -> Result<GraphModel, MermaidRenderError> {
    let mut model = GraphModel::new(FlowDir::Lr);
    let mut current_entity: Option<usize> = None;

    for &raw_line in &lines[1..] {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(ent_idx) = current_entity {
            if line == "}" {
                current_entity = None;
                continue;
            }
            model.nodes[ent_idx].comp1.push(line.to_string());
            continue;
        }
        if line.ends_with('{') {
            let name = line.trim_end_matches('{').trim();
            if !name.is_empty() {
                let idx =
                    model.ensure_node(name, Some(name.to_string()), Some(NodeShape::ErBox), None)?;
                current_entity = Some(idx);
            }
            continue;
        }

        if let Some(conn_pos) = line.find("--").or_else(|| line.find("..")) {
            let dashed = &line[conn_pos..conn_pos + 2] == "..";
            let left_slice = line[..conn_pos].trim();
            let right_slice = line[conn_pos + 2..].trim();
            let left_ent = left_slice.split_whitespace().next().unwrap_or("");
            let left_card = left_slice.strip_prefix(left_ent).unwrap_or("").trim();

            let (right_part, lbl) = match right_slice.split_once(':') {
                Some((r, l)) => (r.trim(), unquote(l)),
                None => (right_slice, String::new()),
            };
            let right_ent = right_part.split_whitespace().last().unwrap_or("");
            let right_card = right_part.strip_suffix(right_ent).unwrap_or("").trim();

            if !left_ent.is_empty() && !right_ent.is_empty() {
                let a = model.ensure_node(
                    left_ent,
                    Some(left_ent.to_string()),
                    Some(NodeShape::ErBox),
                    None,
                )?;
                let b = model.ensure_node(
                    right_ent,
                    Some(right_ent.to_string()),
                    Some(NodeShape::ErBox),
                    None,
                )?;
                let full_lbl = if lbl.is_empty() {
                    format!("{left_card}..{right_card}")
                } else {
                    format!("{left_card} {lbl} {right_card}").trim().to_string()
                };
                model.add_edge(
                    a,
                    b,
                    full_lbl,
                    if dashed {
                        EdgeStyle::DashedArrow
                    } else {
                        EdgeStyle::SolidLine
                    },
                )?;
            }
        }
    }

    if model.nodes.is_empty() {
        return Err(MermaidRenderError::Parse(
            "No entities or relationships found in erDiagram".to_string(),
        ));
    }
    Ok(model)
}

fn layout_and_render_graph(model: &mut GraphModel, palette: &MermaidPalette) -> (String, u32, u32) {
    let n = model.nodes.len();
    // 1. Measure node sizes
    for node in &mut model.nodes {
        match node.shape {
            NodeShape::StartCircle => {
                node.w = 22.0;
                node.h = 22.0;
            }
            NodeShape::EndCircle => {
                node.w = 26.0;
                node.h = 26.0;
            }
            NodeShape::UmlBox | NodeShape::ErBox => {
                let mut max_w = text_width_est(&[node.label.clone()], 13.0) + 28.0;
                max_w = max_w.max(text_width_est(&node.comp1, 11.5) + 28.0);
                max_w = max_w.max(text_width_est(&node.comp2, 11.5) + 28.0);
                node.w = max_w.clamp(130.0, 320.0);
                let mut h = 32.0;
                if !node.comp1.is_empty() {
                    h += 10.0 + (node.comp1.len() as f32) * 16.0;
                }
                if !node.comp2.is_empty() {
                    h += 10.0 + (node.comp2.len() as f32) * 16.0;
                }
                node.h = h.max(36.0);
            }
            _ => {
                let lines = wrap_label(&node.label, 28);
                let tw = text_width_est(&lines, 13.0);
                let th = (lines.len() as f32) * 17.0;
                match node.shape {
                    NodeShape::Diamond => {
                        node.w = (tw + 52.0).clamp(96.0, 260.0);
                        node.h = (th + 42.0).clamp(64.0, 170.0);
                    }
                    NodeShape::Circle => {
                        let d = (tw.max(th) + 28.0).clamp(52.0, 180.0);
                        node.w = d;
                        node.h = d;
                    }
                    _ => {
                        node.w = (tw + 32.0).clamp(90.0, 280.0);
                        node.h = (th + 22.0).clamp(38.0, 180.0);
                    }
                }
            }
        }
    }

    // 2. Topological longest-path rank assignment (relaxation bounded by n passes to tolerate cycles)
    let mut ranks = vec![0usize; n];
    for _ in 0..n {
        let mut changed = false;
        for edge in &model.edges {
            if edge.from != edge.to && ranks[edge.to] <= ranks[edge.from] {
                let next = (ranks[edge.from] + 1).min(n.saturating_sub(1));
                if next != ranks[edge.to] {
                    ranks[edge.to] = next;
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    let max_rank = ranks.iter().copied().max().unwrap_or(0);
    for (i, node) in model.nodes.iter_mut().enumerate() {
        node.rank = ranks[i];
    }

    let mut layers: Vec<Vec<usize>> = vec![Vec::new(); max_rank + 1];
    for (i, &r) in ranks.iter().enumerate() {
        layers[r].push(i);
    }

    // Simple barycenter pass to reduce edge crossings
    for r in 1..layers.len() {
        let mut pos_in_prev: HashMap<usize, usize> = HashMap::new();
        for (pos, &nid) in layers[r - 1].iter().enumerate() {
            pos_in_prev.insert(nid, pos);
        }
        layers[r].sort_by(|&a, &b| {
            let avg = |nid: usize| -> f32 {
                let mut sum = 0.0;
                let mut cnt = 0.0;
                for e in &model.edges {
                    if e.to == nid && let Some(&p) = pos_in_prev.get(&e.from) {
                        sum += p as f32;
                        cnt += 1.0;
                    }
                }
                if cnt > 0.0 {
                    sum / cnt
                } else {
                    nid as f32
                }
            };
            avg(a).partial_cmp(&avg(b)).unwrap_or(std::cmp::Ordering::Equal)
        });
    }

    // 3. Assign coordinates
    let horizontal = matches!(model.dir, FlowDir::Lr | FlowDir::Rl);
    let reversed = matches!(model.dir, FlowDir::Bt | FlowDir::Rl);
    let layer_gap = 64.0;
    let node_gap = 34.0;

    let mut layer_depths = Vec::with_capacity(layers.len());
    let mut layer_spans = Vec::with_capacity(layers.len());
    for layer in &layers {
        let mut max_d = 40.0f32;
        let mut total_s = 0.0f32;
        for (idx, &nid) in layer.iter().enumerate() {
            let (d, s) = if horizontal {
                (model.nodes[nid].w, model.nodes[nid].h)
            } else {
                (model.nodes[nid].h, model.nodes[nid].w)
            };
            max_d = max_d.max(d);
            total_s += s;
            if idx + 1 < layer.len() {
                total_s += node_gap;
            }
        }
        layer_depths.push(max_d);
        layer_spans.push(total_s);
    }

    let max_span = layer_spans.iter().copied().fold(0.0f32, f32::max);
    let mut layer_offsets = Vec::with_capacity(layers.len());
    let mut acc = 0.0f32;
    for d in &layer_depths {
        layer_offsets.push(acc);
        acc += d + layer_gap;
    }
    let total_depth = acc - layer_gap;

    for (r, layer) in layers.iter().enumerate() {
        let mut cross = (max_span - layer_spans[r]) * 0.5;
        let depth_start = if reversed {
            total_depth - layer_offsets[r] - layer_depths[r]
        } else {
            layer_offsets[r]
        };
        for &nid in layer {
            let (nw, nh) = (model.nodes[nid].w, model.nodes[nid].h);
            if horizontal {
                model.nodes[nid].x = depth_start + (layer_depths[r] - nw) * 0.5;
                model.nodes[nid].y = cross;
                cross += nh + node_gap;
            } else {
                model.nodes[nid].x = cross;
                model.nodes[nid].y = depth_start + (layer_depths[r] - nh) * 0.5;
                cross += nw + node_gap;
            }
        }
    }

    // 4. Emit SVG
    let mut svg = SvgBuilder::new();

    // Subgraphs behind edges/nodes
    for sg in &model.subgraphs {
        if sg.nodes.is_empty() {
            continue;
        }
        let mut x0 = f32::INFINITY;
        let mut y0 = f32::INFINITY;
        let mut x1 = f32::NEG_INFINITY;
        let mut y1 = f32::NEG_INFINITY;
        for &nid in &sg.nodes {
            let nd = &model.nodes[nid];
            x0 = x0.min(nd.x);
            y0 = y0.min(nd.y);
            x1 = x1.max(nd.x + nd.w);
            y1 = y1.max(nd.y + nd.h);
        }
        let pad_x = 18.0;
        let pad_top = 34.0;
        let pad_bot = 16.0;
        svg.rect(
            x0 - pad_x,
            y0 - pad_top,
            (x1 - x0) + pad_x * 2.0,
            (y1 - y0) + pad_top + pad_bot,
            8.0,
            &palette.subgraph_bg,
            &palette.border,
            1.2,
            true,
        );
        svg.text(
            x0 - pad_x + 12.0,
            y0 - pad_top + 20.0,
            &sg.title,
            12.0,
            &palette.text_muted,
            "start",
            true,
        );
    }

    // Edges
    for edge in &model.edges {
        let a = &model.nodes[edge.from];
        let b = &model.nodes[edge.to];
        let (ax, ay) = (a.x + a.w * 0.5, a.y + a.h * 0.5);
        let (bx, by) = (b.x + b.w * 0.5, b.y + b.h * 0.5);

        let (x1, y1, cx1, cy1, cx2, cy2, x2, y2) = if edge.from == edge.to {
            let sx = a.x + a.w;
            let sy = ay - 6.0;
            let ex = a.x + a.w;
            let ey = ay + 6.0;
            (sx, sy, sx + 48.0, sy - 26.0, ex + 48.0, ey + 26.0, ex, ey)
        } else if horizontal {
            let forward = bx >= ax;
            let sx = if forward { a.x + a.w } else { a.x };
            let ex = if forward { b.x } else { b.x + b.w };
            let mid_x = (sx + ex) * 0.5;
            (sx, ay, mid_x, ay, mid_x, by, ex, by)
        } else {
            let forward = by >= ay;
            let sy = if forward { a.y + a.h } else { a.y };
            let ey = if forward { b.y } else { b.y + b.h };
            let mid_y = (sy + ey) * 0.5;
            (ax, sy, ax, mid_y, bx, mid_y, bx, ey)
        };

        let (stroke_w, dashed, marker) = match edge.style {
            EdgeStyle::SolidArrow => (1.7, false, Some("arrow")),
            EdgeStyle::SolidLine => (1.6, false, None),
            EdgeStyle::DashedArrow => (1.6, true, Some("arrow")),
            EdgeStyle::ThickArrow => (2.8, false, Some("arrow-accent")),
            EdgeStyle::InheritArrow => (1.6, false, Some("open-triangle")),
            EdgeStyle::ComposeArrow => (1.6, false, Some("diamond-filled")),
            EdgeStyle::AggregateArrow => (1.6, false, Some("diamond-open")),
        };
        let stroke = if edge.style == EdgeStyle::ThickArrow {
            &palette.accent
        } else {
            &palette.edge
        };
        svg.path_cubic(x1, y1, cx1, cy1, cx2, cy2, x2, y2, stroke, stroke_w, dashed, marker);

        if !edge.label.is_empty() {
            let lx = (x1 + x2) * 0.5;
            let ly = (y1 + y2) * 0.5;
            let lw = text_width_est(&[edge.label.clone()], 11.0) + 12.0;
            svg.rect(
                lx - lw * 0.5,
                ly - 10.0,
                lw,
                20.0,
                4.0,
                &palette.label_bg,
                &palette.border,
                0.8,
                false,
            );
            svg.text(lx, ly + 4.0, &edge.label, 11.0, &palette.text_muted, "middle", false);
        }
    }

    // Nodes
    for node in &model.nodes {
        let cx = node.x + node.w * 0.5;
        let cy = node.y + node.h * 0.5;
        match node.shape {
            NodeShape::StartCircle => {
                svg.circle(cx, cy, 10.0, &palette.accent, &palette.accent, 1.5);
            }
            NodeShape::EndCircle => {
                svg.circle(cx, cy, 12.0, &palette.bg, &palette.accent, 2.0);
                svg.circle(cx, cy, 7.0, &palette.accent, &palette.accent, 1.0);
            }
            NodeShape::Diamond => {
                let pts = [
                    (cx, node.y),
                    (node.x + node.w, cy),
                    (cx, node.y + node.h),
                    (node.x, cy),
                ];
                svg.polygon(&pts, &palette.surface, &palette.border, 1.6);
                let lines = wrap_label(&node.label, 22);
                svg.text_lines_centered(cx, cy, &lines, 12.5, 16.0, &palette.text, true);
            }
            NodeShape::Circle => {
                svg.circle(cx, cy, node.w * 0.5, &palette.surface, &palette.border, 1.6);
                let lines = wrap_label(&node.label, 20);
                svg.text_lines_centered(cx, cy, &lines, 12.5, 16.0, &palette.text, true);
            }
            NodeShape::UmlBox | NodeShape::ErBox => {
                svg.rect(
                    node.x,
                    node.y,
                    node.w,
                    node.h,
                    6.0,
                    &palette.surface,
                    &palette.border,
                    1.5,
                    false,
                );
                svg.rect(
                    node.x,
                    node.y,
                    node.w,
                    30.0,
                    6.0,
                    &palette.header_bg,
                    &palette.border,
                    1.2,
                    false,
                );
                svg.text(cx, node.y + 20.0, &node.label, 12.5, &palette.text, "middle", true);
                let mut cur_y = node.y + 30.0;
                if !node.comp1.is_empty() {
                    svg.line(
                        node.x,
                        cur_y,
                        node.x + node.w,
                        cur_y,
                        &palette.border,
                        1.0,
                        false,
                        None,
                    );
                    cur_y += 16.0;
                    for item in &node.comp1 {
                        svg.text(
                            node.x + 10.0,
                            cur_y,
                            item,
                            11.5,
                            &palette.text_muted,
                            "start",
                            false,
                        );
                        cur_y += 16.0;
                    }
                    cur_y -= 6.0;
                }
                if !node.comp2.is_empty() {
                    svg.line(
                        node.x,
                        cur_y,
                        node.x + node.w,
                        cur_y,
                        &palette.border,
                        1.0,
                        false,
                        None,
                    );
                    cur_y += 16.0;
                    for item in &node.comp2 {
                        svg.text(
                            node.x + 10.0,
                            cur_y,
                            item,
                            11.5,
                            &palette.text,
                            "start",
                            false,
                        );
                        cur_y += 16.0;
                    }
                }
            }
            NodeShape::Round | NodeShape::Stadium | NodeShape::Rect => {
                let rx = match node.shape {
                    NodeShape::Stadium => node.h * 0.5,
                    NodeShape::Round => 10.0,
                    _ => 5.0,
                };
                svg.rect(
                    node.x,
                    node.y,
                    node.w,
                    node.h,
                    rx,
                    &palette.surface,
                    &palette.border,
                    1.6,
                    false,
                );
                let lines = wrap_label(&node.label, 28);
                svg.text_lines_centered(cx, cy, &lines, 13.0, 17.0, &palette.text, false);
            }
        }
    }

    svg.finish(palette)
}

#[derive(Clone)]
struct SeqParticipant {
    label: String,
}

enum SeqItem {
    Message {
        from: usize,
        to: usize,
        label: String,
        dashed: bool,
    },
    Note {
        from: usize,
        to: usize,
        text: String,
    },
    BlockStart {
        kind: String,
        title: String,
    },
    BlockElse {
        title: String,
    },
    BlockEnd,
}

fn render_sequence(lines: &[&str], palette: &MermaidPalette) -> Result<(String, u32, u32), MermaidRenderError> {
    let mut participants: Vec<SeqParticipant> = Vec::new();
    let mut p_map: HashMap<String, usize> = HashMap::new();
    let mut items: Vec<SeqItem> = Vec::new();

    let ensure_p = |id: &str,
                    lbl: Option<String>,
                    ps: &mut Vec<SeqParticipant>,
                    pm: &mut HashMap<String, usize>|
     -> Result<usize, MermaidRenderError> {
        if let Some(&idx) = pm.get(id) {
            if let Some(l) = lbl {
                ps[idx].label = l;
            }
            return Ok(idx);
        }
        if ps.len() >= MAX_MERMAID_NODES {
            return Err(MermaidRenderError::TooLarge(format!(
                "Sequence diagram exceeds {MAX_MERMAID_NODES} participants limit"
            )));
        }
        let idx = ps.len();
        pm.insert(id.to_string(), idx);
        ps.push(SeqParticipant {
            label: lbl.unwrap_or_else(|| id.to_string()),
        });
        Ok(idx)
    };

    let msg_arrows: &[(&str, bool)] = &[
        ("-->>", true),
        ("->>", false),
        ("--x", true),
        ("-x", false),
        ("-->", true),
        ("->", false),
    ];

    for &raw_line in &lines[1..] {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let lower = line.to_ascii_lowercase();
        if lower == "autonumber" || lower.starts_with("activate ") || lower.starts_with("deactivate ") {
            continue;
        }
        if lower.starts_with("participant ") || lower.starts_with("actor ") {
            let rest = line.split_once(' ').map(|(_, r)| r.trim()).unwrap_or("");
            if let Some((id_part, lbl_part)) = rest.split_once(" as ") {
                ensure_p(
                    id_part.trim(),
                    Some(unquote(lbl_part)),
                    &mut participants,
                    &mut p_map,
                )?;
            } else if !rest.is_empty() {
                ensure_p(rest, None, &mut participants, &mut p_map)?;
            }
            continue;
        }
        if lower.starts_with("loop ")
            || lower.starts_with("alt ")
            || lower.starts_with("opt ")
            || lower.starts_with("par ")
        {
            let (k, t) = line.split_once(' ').unwrap_or((line, ""));
            items.push(SeqItem::BlockStart {
                kind: k.to_string(),
                title: t.trim().to_string(),
            });
            continue;
        }
        if lower.starts_with("else") {
            let t = line.split_once(' ').map(|(_, r)| r.trim()).unwrap_or("");
            items.push(SeqItem::BlockElse {
                title: t.to_string(),
            });
            continue;
        }
        if lower == "end" {
            items.push(SeqItem::BlockEnd);
            continue;
        }
        if lower.starts_with("note ")
            && let Some((lhs, text)) = line.split_once(':')
        {
            let target_part = lhs
                .split(" of ")
                .nth(1)
                .or_else(|| lhs.split(" over ").nth(1))
                .unwrap_or("")
                .trim();
            let mut ids = target_part.split(',').map(|s| s.trim()).filter(|s| !s.is_empty());
            if let Some(first_id) = ids.next() {
                let a = ensure_p(first_id, None, &mut participants, &mut p_map)?;
                let b = match ids.next() {
                    Some(second_id) => ensure_p(second_id, None, &mut participants, &mut p_map)?,
                    None => a,
                };
                items.push(SeqItem::Note {
                    from: a,
                    to: b,
                    text: text.trim().to_string(),
                });
            }
            continue;
        }

        for &(arrow, dashed) in msg_arrows {
            if let Some(pos) = line.find(arrow) {
                let left = line[..pos].trim();
                let right_rest = line[pos + arrow.len()..].trim();
                let (right, lbl) = match right_rest.split_once(':') {
                    Some((r, l)) => (r.trim(), l.trim().to_string()),
                    None => (right_rest, String::new()),
                };
                let from_id = left.trim_end_matches(['+', '-']).trim();
                let to_id = right.trim_start_matches(['+', '-']).trim();
                if !from_id.is_empty() && !to_id.is_empty() {
                    if items.len() >= MAX_MERMAID_EDGES {
                        return Err(MermaidRenderError::TooLarge(format!(
                            "Sequence diagram exceeds {MAX_MERMAID_EDGES} messages limit"
                        )));
                    }
                    let a = ensure_p(from_id, None, &mut participants, &mut p_map)?;
                    let b = ensure_p(to_id, None, &mut participants, &mut p_map)?;
                    items.push(SeqItem::Message {
                        from: a,
                        to: b,
                        label: lbl,
                        dashed,
                    });
                    break;
                }
            }
        }
    }

    if participants.is_empty() {
        return Err(MermaidRenderError::Parse(
            "No participants or messages found in sequenceDiagram".to_string(),
        ));
    }

    let box_h = 38.0;
    let col_gap = 175.0f32;
    let p_widths: Vec<f32> = participants
        .iter()
        .map(|p| (text_width_est(&[p.label.clone()], 13.0) + 28.0).clamp(100.0, 220.0))
        .collect();
    let mut p_x = Vec::with_capacity(participants.len());
    let mut cur_x = 0.0f32;
    for (i, w) in p_widths.iter().enumerate() {
        p_x.push(cur_x + w * 0.5);
        cur_x += w.max(col_gap) + if i + 1 < p_widths.len() { 24.0 } else { 0.0 };
    }

    let msg_rows = items.len().max(1);
    let row_h = 44.0f32;
    let body_top = box_h + 28.0;
    let body_bottom = body_top + (msg_rows as f32) * row_h + 16.0;

    let mut svg = SvgBuilder::new();
    // Lifelines
    for &cx in &p_x {
        svg.line(cx, box_h, cx, body_bottom, &palette.border, 1.3, true, None);
    }

    // Participant top & bottom boxes
    for (i, p) in participants.iter().enumerate() {
        let w = p_widths[i];
        let x = p_x[i] - w * 0.5;
        svg.rect(x, 0.0, w, box_h, 6.0, &palette.surface, &palette.border, 1.5, false);
        svg.text(p_x[i], 23.5, &p.label, 12.5, &palette.text, "middle", true);

        svg.rect(
            x,
            body_bottom,
            w,
            box_h,
            6.0,
            &palette.surface,
            &palette.border,
            1.5,
            false,
        );
        svg.text(
            p_x[i],
            body_bottom + 23.5,
            &p.label,
            12.5,
            &palette.text,
            "middle",
            true,
        );
    }

    // Track loop/alt frames and draw items
    let mut block_stack: Vec<(String, String, f32)> = Vec::new();
    let frame_left = p_x.first().copied().unwrap_or(0.0) - p_widths.first().copied().unwrap_or(100.0) * 0.5 - 12.0;
    let frame_right = p_x.last().copied().unwrap_or(100.0) + p_widths.last().copied().unwrap_or(100.0) * 0.5 + 12.0;

    for (idx, item) in items.iter().enumerate() {
        let y = body_top + (idx as f32) * row_h + 22.0;
        match item {
            SeqItem::BlockStart { kind, title } => {
                block_stack.push((kind.clone(), title.clone(), y - 14.0));
            }
            SeqItem::BlockElse { title } => {
                svg.line(
                    frame_left,
                    y,
                    frame_right,
                    y,
                    &palette.border,
                    1.1,
                    true,
                    None,
                );
                if !title.is_empty() {
                    svg.text(
                        frame_left + 12.0,
                        y + 15.0,
                        &format!("[{title}]"),
                        11.0,
                        &palette.text_muted,
                        "start",
                        true,
                    );
                }
            }
            SeqItem::BlockEnd => {
                if let Some((kind, title, start_y)) = block_stack.pop() {
                    let h = (y + 10.0 - start_y).max(28.0);
                    svg.rect(
                        frame_left,
                        start_y,
                        frame_right - frame_left,
                        h,
                        4.0,
                        "none",
                        &palette.border,
                        1.2,
                        false,
                    );
                    let badge = if title.is_empty() {
                        kind
                    } else {
                        format!("{kind}: {title}")
                    };
                    let bw = text_width_est(&[badge.clone()], 11.0) + 16.0;
                    svg.rect(
                        frame_left,
                        start_y,
                        bw,
                        20.0,
                        4.0,
                        &palette.header_bg,
                        &palette.border,
                        1.0,
                        false,
                    );
                    svg.text(
                        frame_left + 8.0,
                        start_y + 14.0,
                        &badge,
                        11.0,
                        &palette.text,
                        "start",
                        true,
                    );
                }
            }
            SeqItem::Note { from, to, text } => {
                let x_min = p_x[*from].min(p_x[*to]);
                let x_max = p_x[*from].max(p_x[*to]);
                let nw = (text_width_est(&[text.clone()], 11.5) + 22.0).max(x_max - x_min + 40.0);
                let nx = (x_min + x_max) * 0.5 - nw * 0.5;
                svg.rect(
                    nx,
                    y - 14.0,
                    nw,
                    28.0,
                    4.0,
                    &palette.header_bg,
                    &palette.border,
                    1.1,
                    false,
                );
                svg.text(
                    nx + nw * 0.5,
                    y + 4.0,
                    text,
                    11.5,
                    &palette.text,
                    "middle",
                    false,
                );
            }
            SeqItem::Message {
                from,
                to,
                label,
                dashed,
            } => {
                let x1 = p_x[*from];
                let x2 = p_x[*to];
                if from == to {
                    svg.path_cubic(
                        x1,
                        y - 8.0,
                        x1 + 48.0,
                        y - 8.0,
                        x1 + 48.0,
                        y + 12.0,
                        x1 + 2.0,
                        y + 12.0,
                        &palette.edge,
                        1.6,
                        *dashed,
                        Some("arrow"),
                    );
                    if !label.is_empty() {
                        svg.text(
                            x1 + 54.0,
                            y + 5.0,
                            label,
                            11.5,
                            &palette.text,
                            "start",
                            false,
                        );
                    }
                } else {
                    svg.line(
                        x1,
                        y,
                        x2,
                        y,
                        &palette.edge,
                        1.7,
                        *dashed,
                        Some("arrow"),
                    );
                    if !label.is_empty() {
                        let mx = (x1 + x2) * 0.5;
                        let lw = text_width_est(&[label.clone()], 11.5) + 10.0;
                        svg.rect(
                            mx - lw * 0.5,
                            y - 20.0,
                            lw,
                            16.0,
                            3.0,
                            &palette.bg,
                            "none",
                            0.0,
                            false,
                        );
                        svg.text(mx, y - 8.0, label, 11.5, &palette.text, "middle", false);
                    }
                }
            }
        }
    }

    Ok(svg.finish(palette))
}

pub fn render_mermaid_to_svg(
    src: &str,
    palette: &MermaidPalette,
) -> Result<(MermaidDiagramKind, String, u32, u32), MermaidRenderError> {
    if src.len() > MAX_MERMAID_BYTES {
        return Err(MermaidRenderError::TooLarge(format!(
            "Mermaid block exceeds {} KB limit ({} bytes)",
            MAX_MERMAID_BYTES / 1024,
            src.len()
        )));
    }
    let lines = strip_mermaid_preamble(src);
    if lines.is_empty() {
        return Err(MermaidRenderError::Empty);
    }
    let kind = classify_mermaid_header(src).ok_or(MermaidRenderError::Empty)?;
    match &kind {
        MermaidDiagramKind::Flowchart => {
            let mut model = parse_flowchart(&lines)?;
            let (svg, w, h) = layout_and_render_graph(&mut model, palette);
            Ok((kind, svg, w, h))
        }
        MermaidDiagramKind::Sequence => {
            let (svg, w, h) = render_sequence(&lines, palette)?;
            Ok((kind, svg, w, h))
        }
        MermaidDiagramKind::State => {
            let mut model = parse_state_diagram(&lines)?;
            let (svg, w, h) = layout_and_render_graph(&mut model, palette);
            Ok((kind, svg, w, h))
        }
        MermaidDiagramKind::Class => {
            let mut model = parse_class_diagram(&lines)?;
            let (svg, w, h) = layout_and_render_graph(&mut model, palette);
            Ok((kind, svg, w, h))
        }
        MermaidDiagramKind::Er => {
            let mut model = parse_er_diagram(&lines)?;
            let (svg, w, h) = layout_and_render_graph(&mut model, palette);
            Ok((kind, svg, w, h))
        }
        MermaidDiagramKind::Unsupported(other) => {
            Err(MermaidRenderError::Unsupported(other.clone()))
        }
    }
}

fn shared_fontdb() -> &'static Arc<resvg::usvg::fontdb::Database> {
    static FONTDB: OnceLock<Arc<resvg::usvg::fontdb::Database>> = OnceLock::new();
    FONTDB.get_or_init(|| {
        let mut db = resvg::usvg::fontdb::Database::new();
        db.load_system_fonts();
        Arc::new(db)
    })
}

fn rasterize_svg_rgba(svg: &str, scale: f32) -> Result<(u32, u32, Vec<u8>), String> {
    let opts = resvg::usvg::Options {
        fontdb: shared_fontdb().clone(),
        ..Default::default()
    };
    let tree =
        resvg::usvg::Tree::from_str(svg, &opts).map_err(|e| format!("SVG parse failed: {e}"))?;
    let s = scale.clamp(1.0, 3.0);
    let size = tree.size();
    let pw = ((size.width() * s).ceil() as u32).clamp(1, 4096);
    let ph = ((size.height() * s).ceil() as u32).clamp(1, 4096);
    let mut pixmap = resvg::tiny_skia::Pixmap::new(pw, ph)
        .ok_or_else(|| "Failed to allocate raster pixmap".to_string())?;
    let sx = pw as f32 / size.width().max(1.0);
    let sy = ph as f32 / size.height().max(1.0);
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(sx, sy),
        &mut pixmap.as_mut(),
    );

    let mut out = Vec::with_capacity((pw * ph * 4) as usize);
    for px in pixmap.pixels() {
        let a = px.alpha();
        if a == 0 {
            out.extend_from_slice(&[0, 0, 0, 0]);
        } else if a == 255 {
            out.extend_from_slice(&[px.red(), px.green(), px.blue(), 255]);
        } else {
            let unpre = |c: u8| -> u8 {
                (((c as u16) * 255) / (a as u16)).min(255) as u8
            };
            out.extend_from_slice(&[unpre(px.red()), unpre(px.green()), unpre(px.blue()), a]);
        }
    }
    Ok((pw, ph, out))
}

pub fn rasterize_svg_to_render_image(
    svg: &str,
    scale: f32,
) -> Result<(Arc<RenderImage>, u32, u32), String> {
    let (pw, ph, mut pixels) = rasterize_svg_rgba(svg, scale)?;
    // GPUI RenderImage expects BGRA pixel layout
    for chunk in pixels.chunks_exact_mut(4) {
        chunk.swap(0, 2);
    }
    let img = image::RgbaImage::from_raw(pw, ph, pixels)
        .ok_or_else(|| "Failed to build RgbaImage from raster buffer".to_string())?;
    Ok((Arc::new(RenderImage::new(vec![image::Frame::new(img)])), pw, ph))
}

pub fn rasterize_svg_to_png_bytes(svg: &str, scale: f32) -> Result<Vec<u8>, String> {
    let (pw, ph, pixels) = rasterize_svg_rgba(svg, scale)?;
    let img = image::RgbaImage::from_raw(pw, ph, pixels)
        .ok_or_else(|| "Failed to build RgbaImage for PNG".to_string())?;
    let mut buf = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(img)
        .write_to(&mut buf, image::ImageFormat::Png)
        .map_err(|e| format!("PNG encode failed: {e}"))?;
    Ok(buf.into_inner())
}

fn render_with_mmdc_cli(
    src: &str,
    cli_path: &str,
    is_dark: bool,
    scale: f32,
) -> MermaidRenderResult {
    let exe = Path::new(cli_path.trim());
    if !exe.is_absolute() && !cli_path.contains(std::path::MAIN_SEPARATOR) {
        // Allow bare binary name (e.g. "mmdc") only when explicitly configured in settings,
        // resolved via PATH without invoking a shell.
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp_dir = std::env::temp_dir().join(format!(
        "tul_mermaid_{}_{}",
        std::process::id(),
        stamp
    ));
    if let Err(e) = std::fs::create_dir_all(&tmp_dir) {
        return MermaidRenderResult::Error {
            message: format!("Failed to create temp dir for mmdc: {e}"),
        };
    }
    let in_path = tmp_dir.join("diagram.mmd");
    let out_path = tmp_dir.join("diagram.svg");
    if let Err(e) = std::fs::write(&in_path, src) {
        let _ = std::fs::remove_dir_all(&tmp_dir);
        return MermaidRenderResult::Error {
            message: format!("Failed to write temp Mermaid source: {e}"),
        };
    }

    let mut child = match std::process::Command::new(exe)
        .arg("-i")
        .arg(&in_path)
        .arg("-o")
        .arg(&out_path)
        .arg("-t")
        .arg(if is_dark { "dark" } else { "default" })
        .arg("-b")
        .arg("transparent")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&tmp_dir);
            return MermaidRenderResult::Error {
                message: format!("Failed to invoke mmdc ({cli_path}): {e}"),
            };
        }
    };

    let deadline = Instant::now() + Duration::from_secs(5);
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break Ok(st),
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    break Err("mmdc timed out after 5s".to_string());
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(e) => break Err(format!("mmdc wait failed: {e}")),
        }
    };

    let result = match status {
        Ok(st) if st.success() => match std::fs::read_to_string(&out_path) {
            Ok(svg) => match rasterize_svg_to_render_image(&svg, scale) {
                Ok((image, pw, ph)) => {
                    let s = scale.clamp(1.0, 3.0);
                    MermaidRenderResult::Ready {
                        image,
                        svg,
                        width: ((pw as f32) / s).round().max(1.0) as u32,
                        height: ((ph as f32) / s).round().max(1.0) as u32,
                    }
                }
                Err(e) => MermaidRenderResult::Error { message: e },
            },
            Err(e) => MermaidRenderResult::Error {
                message: format!("mmdc produced no SVG output: {e}"),
            },
        },
        Ok(st) => MermaidRenderResult::Error {
            message: format!("mmdc exited with status {st}"),
        },
        Err(msg) => MermaidRenderResult::Error { message: msg },
    };

    let _ = std::fs::remove_dir_all(&tmp_dir);
    result
}

pub fn render_mermaid_block(
    src: &str,
    palette: &MermaidPalette,
    scale: f32,
    cli_fallback: Option<&str>,
) -> MermaidRenderResult {
    match render_mermaid_to_svg(src, palette) {
        Ok((_kind, svg, logical_w, logical_h)) => match rasterize_svg_to_render_image(&svg, scale) {
            Ok((image, _, _)) => MermaidRenderResult::Ready {
                image,
                svg,
                width: logical_w,
                height: logical_h,
            },
            Err(message) => MermaidRenderResult::Error { message },
        },
        Err(MermaidRenderError::Unsupported(kind)) => {
            if let Some(cli) = cli_fallback.filter(|s| !s.trim().is_empty()) {
                return render_with_mmdc_cli(src, cli, palette.is_dark, scale);
            }
            MermaidRenderResult::Unsupported { kind }
        }
        Err(err) => MermaidRenderResult::Error {
            message: err.to_string(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_palette() -> MermaidPalette {
        MermaidPalette::from_theme(&Theme::from_id(ThemeId::Orbit))
    }

    #[test]
    fn classifies_headers_and_skips_comments() {
        assert_eq!(
            classify_mermaid_header("%% comment\nflowchart LR\nA-->B"),
            Some(MermaidDiagramKind::Flowchart)
        );
        assert_eq!(
            classify_mermaid_header("graph TD\nA-->B"),
            Some(MermaidDiagramKind::Flowchart)
        );
        assert_eq!(
            classify_mermaid_header("sequenceDiagram\nA->>B: Hi"),
            Some(MermaidDiagramKind::Sequence)
        );
        assert_eq!(
            classify_mermaid_header("stateDiagram-v2\n[*]-->Idle"),
            Some(MermaidDiagramKind::State)
        );
        assert_eq!(
            classify_mermaid_header("classDiagram\nA <|-- B"),
            Some(MermaidDiagramKind::Class)
        );
        assert_eq!(
            classify_mermaid_header("erDiagram\nUSER ||--o{ ORDER : places"),
            Some(MermaidDiagramKind::Er)
        );
        assert_eq!(
            classify_mermaid_header("gitGraph\ncommit"),
            Some(MermaidDiagramKind::Unsupported("gitGraph".to_string()))
        );
        assert_eq!(classify_mermaid_header("   \n%% only comment"), None);
    }

    #[test]
    fn extracts_mermaid_fences_only() {
        let md = "\
# Doc
```rust
fn main() {}
```
```mermaid
flowchart TD
  A --> B
```
~~~MERMAID
sequenceDiagram
  Alice->>Bob: Hello
~~~
";
        let blocks = extract_mermaid_blocks(md);
        assert_eq!(blocks.len(), 2);
        assert!(blocks[0].1.contains("flowchart TD"));
        assert!(blocks[1].1.contains("Alice->>Bob"));
    }

    #[test]
    fn renders_all_five_core_diagram_families_to_valid_svg_and_raster() {
        let pal = test_palette();
        let samples = [
            (
                MermaidDiagramKind::Flowchart,
                "flowchart LR\nsubgraph Core\nA[Start] --> B{Ready?}\nend\nB -->|Yes| C((Run))\nB -.-> D([Fallback])",
            ),
            (
                MermaidDiagramKind::Sequence,
                "sequenceDiagram\nparticipant U as User\nparticipant S as Studio\nU->>S: Open Spec\nloop Debounce\nS-->>U: Preview\nend",
            ),
            (
                MermaidDiagramKind::State,
                "stateDiagram-v2\n[*] --> Source\nSource --> Split : toggle\nSplit --> Preview : cmd+shift+v\nPreview --> [*]",
            ),
            (
                MermaidDiagramKind::Class,
                "classDiagram\nclass Renderer {\n+cache\n+render()\n}\nRenderer <|-- MermaidRenderer : implements",
            ),
            (
                MermaidDiagramKind::Er,
                "erDiagram\nWORKSPACE {\nstring id PK\nstring root\n}\nWORKSPACE ||--o{ TAB : owns",
            ),
        ];

        for (expected_kind, src) in samples {
            let (kind, svg, w, h) =
                render_mermaid_to_svg(src, &pal).expect("diagram should render to SVG");
            assert_eq!(kind, expected_kind);
            assert!(svg.contains("<svg "));
            assert!(svg.contains("</svg>"));
            assert!(w >= 160 && h >= 90);

            let (img, pw, ph) =
                rasterize_svg_to_render_image(&svg, 2.0).expect("SVG should rasterize");
            assert!(pw >= w && ph >= h);
            assert_eq!(img.size(0).width.0 as u32, pw);
        }
    }

    #[test]
    fn enforces_complexity_limits_and_reports_parse_errors() {
        let pal = test_palette();
        let oversized = format!("flowchart TD\n{}", "A --> B\n".repeat(6000));
        assert!(matches!(
            render_mermaid_to_svg(&oversized, &pal),
            Err(MermaidRenderError::TooLarge(_))
        ));

        let too_many_nodes: String = (0..210).fold("flowchart TD\n".to_string(), |mut acc, i| {
            acc.push_str(&format!("N{i}[Node {i}]\n"));
            acc
        });
        assert!(matches!(
            render_mermaid_to_svg(&too_many_nodes, &pal),
            Err(MermaidRenderError::TooLarge(_))
        ));

        assert!(matches!(
            render_mermaid_to_svg("flowchart TD\nA -->", &pal),
            Err(MermaidRenderError::Parse(_))
        ));
    }
}
