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
        tree: Arc<resvg::usvg::Tree>,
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
            "<text x=\"{x:.1}\" y=\"{y:.1}\" font-family=\"Inter, Helvetica Neue, Ubuntu, Cantarell, Noto Sans, DejaVu Sans, Liberation Sans, Arial, sans-serif\" font-size=\"{size:.1}\" fill=\"{fill}\" text-anchor=\"{anchor}\"{weight}>{escaped}</text>\n"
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

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum EdgeEndpoint {
    Node(usize),
    Subgraph(usize),
}

#[derive(Clone)]
struct GraphEdge {
    from: EdgeEndpoint,
    to: EdgeEndpoint,
    label: String,
    style: EdgeStyle,
}

#[derive(Clone)]
struct SubgraphBox {
    title: String,
    nodes: Vec<usize>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

struct GraphModel {
    dir: FlowDir,
    nodes: Vec<GraphNode>,
    node_index: HashMap<String, usize>,
    edges: Vec<GraphEdge>,
    subgraphs: Vec<SubgraphBox>,
    subgraph_ids: HashMap<String, usize>,
}

impl GraphModel {
    fn new(dir: FlowDir) -> Self {
        Self {
            dir,
            nodes: Vec::new(),
            node_index: HashMap::new(),
            edges: Vec::new(),
            subgraphs: Vec::new(),
            subgraph_ids: HashMap::new(),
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

    fn resolve_endpoint(
        &mut self,
        tok: &str,
        cur_sg: Option<usize>,
    ) -> Result<EdgeEndpoint, MermaidRenderError> {
        let (id, label, shape) = parse_node_token(tok);
        if label.is_none()
            && shape.is_none()
            && let Some(&sg_idx) = self.subgraph_ids.get(&id)
        {
            return Ok(EdgeEndpoint::Subgraph(sg_idx));
        }
        let nid = self.ensure_node(&id, label, shape, cur_sg)?;
        Ok(EdgeEndpoint::Node(nid))
    }

    fn add_edge_ep(
        &mut self,
        from: EdgeEndpoint,
        to: EdgeEndpoint,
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

    fn add_edge(
        &mut self,
        from: usize,
        to: usize,
        label: String,
        style: EdgeStyle,
    ) -> Result<(), MermaidRenderError> {
        self.add_edge_ep(EdgeEndpoint::Node(from), EdgeEndpoint::Node(to), label, style)
    }
}

fn parse_subgraph_header(rest: &str) -> (String, String) {
    let trimmed = rest.trim();
    if let Some(b1) = trimmed.find('[')
        && let Some(b2) = trimmed.rfind(']')
        && b1 < b2
    {
        let id = trimmed[..b1].trim();
        let title = unquote(&trimmed[b1 + 1..b2]);
        let sg_id = if id.is_empty() {
            title.clone()
        } else {
            id.to_string()
        };
        return (sg_id, title);
    }
    let title = unquote(trimmed);
    let sg_id = if trimmed.starts_with('"') || trimmed.starts_with('\'') {
        title.clone()
    } else {
        trimmed
            .split_whitespace()
            .next()
            .unwrap_or(&title)
            .to_string()
    };
    (sg_id, title)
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

fn split_outside_delims(s: &str, delim: char) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0usize;
    let mut quote: Option<char> = None;
    let mut depth = 0i32;
    let mut prev_escape = false;

    for (idx, ch) in s.char_indices() {
        if let Some(q) = quote {
            if prev_escape {
                prev_escape = false;
            } else if ch == '\\' {
                prev_escape = true;
            } else if ch == q {
                quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' => quote = Some(ch),
            '[' | '(' | '{' => depth += 1,
            ']' | ')' | '}' => depth = (depth - 1).max(0),
            c if c == delim && depth == 0 => {
                parts.push(&s[start..idx]);
                start = idx + c.len_utf8();
            }
            _ => {}
        }
    }
    parts.push(&s[start..]);
    parts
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
        for stmt in split_outside_delims(raw_line, ';') {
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
                let (sg_id, title) = parse_subgraph_header(&line[9..]);
                let sg_idx = model.subgraphs.len();
                model.subgraph_ids.insert(sg_id.clone(), sg_idx);
                model.subgraphs.push(SubgraphBox {
                    title,
                    nodes: Vec::new(),
                    x: 0.0,
                    y: 0.0,
                    w: 0.0,
                    h: 0.0,
                });
                sg_stack.push(sg_idx);
                continue;
            }
            if lower.starts_with("direction ") {
                continue;
            }

            let cur_sg = sg_stack.last().copied();
            let mut cursor = line;
            let mut prev_group: Vec<EdgeEndpoint> = Vec::new();
            let mut pending_edge: Option<(String, EdgeStyle)> = None;

            loop {
                if let Some((a_start, a_end, lbl, style)) = find_next_flow_arrow(cursor) {
                    let left = cursor[..a_start].trim();
                    let mut cur_group = Vec::new();
                    for part in split_outside_delims(left, '&') {
                        let tok = part.trim();
                        if !tok.is_empty() {
                            let ep = model.resolve_endpoint(tok, cur_sg)?;
                            cur_group.push(ep);
                        }
                    }
                    if let Some((e_lbl, e_style)) = pending_edge.take() {
                        for &p in &prev_group {
                            for &c in &cur_group {
                                model.add_edge_ep(p, c, e_lbl.clone(), e_style)?;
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
                        for part in split_outside_delims(tail, '&') {
                            let tok = part.trim();
                            if !tok.is_empty() {
                                let ep = model.resolve_endpoint(tok, cur_sg)?;
                                cur_group.push(ep);
                            }
                        }
                        if let Some((e_lbl, e_style)) = pending_edge.take() {
                            for &p in &prev_group {
                                for &c in &cur_group {
                                    model.add_edge_ep(p, c, e_lbl.clone(), e_style)?;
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
                    model.subgraph_ids.insert(title.clone(), sg_idx);
                    model.subgraphs.push(SubgraphBox {
                        title,
                        nodes: Vec::new(),
                        x: 0.0,
                        y: 0.0,
                        w: 0.0,
                        h: 0.0,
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

/// Assigns Sugiyama longest-path ranks over a feedback-arc-removed DAG so
/// back-edges / cycles never push nodes onto the same collapsed rank.
fn compute_acyclic_ranks(n: usize, edges: &[(usize, usize)]) -> Vec<usize> {
    if n == 0 {
        return Vec::new();
    }
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut in_degree = vec![0usize; n];
    for &(u, v) in edges {
        if u < n && v < n && u != v {
            adj[u].push(v);
            in_degree[v] += 1;
        }
    }

    fn dfs(
        u: usize,
        adj: &[Vec<usize>],
        state: &mut [u8],
        dag_edges: &mut Vec<(usize, usize)>,
    ) {
        state[u] = 1;
        for &v in &adj[u] {
            if state[v] == 1 {
                // Cycle back-edge: omit from rank DAG
                continue;
            }
            dag_edges.push((u, v));
            if state[v] == 0 {
                dfs(v, adj, state, dag_edges);
            }
        }
        state[u] = 2;
    }

    let mut state = vec![0u8; n];
    let mut dag_edges = Vec::with_capacity(edges.len());
    for u in 0..n {
        if in_degree[u] == 0 && state[u] == 0 {
            dfs(u, &adj, &mut state, &mut dag_edges);
        }
    }
    for u in 0..n {
        if state[u] == 0 {
            dfs(u, &adj, &mut state, &mut dag_edges);
        }
    }

    let mut ranks = vec![0usize; n];
    for _ in 0..n {
        let mut changed = false;
        for &(u, v) in &dag_edges {
            if ranks[v] <= ranks[u] {
                ranks[v] = ranks[u] + 1;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    ranks
}

fn layout_subset(
    subset: &[usize],
    internal_edges: &[(usize, usize)],
    nodes: &mut [GraphNode],
    horizontal: bool,
    reversed: bool,
    layer_gap: f32,
    node_gap: f32,
) -> (f32, f32) {
    if subset.is_empty() {
        return (120.0, 40.0);
    }

    if internal_edges.is_empty() {
        let count = subset.len();
        let max_w = subset
            .iter()
            .map(|&nid| nodes[nid].w)
            .fold(0.0f32, f32::max);
        let cols = if horizontal {
            if count > 4 { 2 } else { 1 }
        } else if count <= 1 {
            1
        } else if count == 2 {
            let sum_w = nodes[subset[0]].w + nodes[subset[1]].w + node_gap;
            if sum_w <= 620.0 { 2 } else { 1 }
        } else if count <= 6 && max_w > 190.0 {
            2
        } else {
            3
        };
        let rows = (count + cols - 1) / cols;
        let col_gap = node_gap.min(26.0);
        let row_gap = 22.0f32;
        let mut col_widths = vec![0.0f32; cols];
        let mut row_heights = vec![0.0f32; rows];
        for (i, &nid) in subset.iter().enumerate() {
            let r = i / cols;
            let c = i % cols;
            col_widths[c] = col_widths[c].max(nodes[nid].w);
            row_heights[r] = row_heights[r].max(nodes[nid].h);
        }
        let mut col_x = vec![0.0f32; cols];
        let mut ax = 0.0f32;
        for c in 0..cols {
            col_x[c] = ax;
            ax += col_widths[c] + if c + 1 < cols { col_gap } else { 0.0 };
        }
        let mut row_y = vec![0.0f32; rows];
        let mut ay = 0.0f32;
        for r in 0..rows {
            row_y[r] = ay;
            ay += row_heights[r] + if r + 1 < rows { row_gap } else { 0.0 };
        }
        for (i, &nid) in subset.iter().enumerate() {
            let r = i / cols;
            let c = i % cols;
            nodes[nid].x = col_x[c] + (col_widths[c] - nodes[nid].w) * 0.5;
            nodes[nid].y = row_y[r] + (row_heights[r] - nodes[nid].h) * 0.5;
        }
        return (ax.max(1.0), ay.max(1.0));
    }

    let mut local_idx: HashMap<usize, usize> = HashMap::with_capacity(subset.len());
    for (li, &nid) in subset.iter().enumerate() {
        local_idx.insert(nid, li);
    }
    let m = subset.len();
    let local_edges: Vec<(usize, usize)> = internal_edges
        .iter()
        .filter_map(|&(from_nid, to_nid)| {
            match (local_idx.get(&from_nid), local_idx.get(&to_nid)) {
                (Some(&u), Some(&v)) if u != v => Some((u, v)),
                _ => None,
            }
        })
        .collect();
    let ranks = compute_acyclic_ranks(m, &local_edges);

    let max_rank = ranks.iter().copied().max().unwrap_or(0);
    let mut layers: Vec<Vec<usize>> = vec![Vec::new(); max_rank + 1];
    for (li, &r) in ranks.iter().enumerate() {
        let nid = subset[li];
        nodes[nid].rank = r;
        layers[r].push(nid);
    }

    for r in 1..layers.len() {
        let mut pos_in_prev: HashMap<usize, usize> = HashMap::new();
        for (pos, &nid) in layers[r - 1].iter().enumerate() {
            pos_in_prev.insert(nid, pos);
        }
        layers[r].sort_by(|&a, &b| {
            let avg = |nid: usize| -> f32 {
                let mut sum = 0.0;
                let mut cnt = 0.0;
                for &(from_nid, to_nid) in internal_edges {
                    if to_nid == nid
                        && let Some(&p) = pos_in_prev.get(&from_nid)
                    {
                        sum += p as f32;
                        cnt += 1.0;
                    }
                }
                if cnt > 0.0 { sum / cnt } else { nid as f32 }
            };
            avg(a).partial_cmp(&avg(b)).unwrap_or(std::cmp::Ordering::Equal)
        });
    }

    let mut layer_depths = Vec::with_capacity(layers.len());
    let mut layer_spans = Vec::with_capacity(layers.len());
    for layer in &layers {
        let mut max_d = 40.0f32;
        let mut total_s = 0.0f32;
        for (idx, &nid) in layer.iter().enumerate() {
            let (d, s) = if horizontal {
                (nodes[nid].w, nodes[nid].h)
            } else {
                (nodes[nid].h, nodes[nid].w)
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
    let total_depth = (acc - layer_gap).max(1.0);

    for (r, layer) in layers.iter().enumerate() {
        let mut cross = (max_span - layer_spans[r]) * 0.5;
        let depth_start = if reversed {
            total_depth - layer_offsets[r] - layer_depths[r]
        } else {
            layer_offsets[r]
        };
        for &nid in layer {
            let (nw, nh) = (nodes[nid].w, nodes[nid].h);
            if horizontal {
                nodes[nid].x = depth_start + (layer_depths[r] - nw) * 0.5;
                nodes[nid].y = cross;
                cross += nh + node_gap;
            } else {
                nodes[nid].x = cross;
                nodes[nid].y = depth_start + (layer_depths[r] - nh) * 0.5;
                cross += nw + node_gap;
            }
        }
    }

    if horizontal {
        (total_depth, max_span.max(1.0))
    } else {
        (max_span.max(1.0), total_depth)
    }
}

fn endpoint_rect(
    ep: EdgeEndpoint,
    nodes: &[GraphNode],
    subgraphs: &[SubgraphBox],
) -> (f32, f32, f32, f32) {
    match ep {
        EdgeEndpoint::Node(nid) => {
            let n = &nodes[nid];
            (n.x, n.y, n.w, n.h)
        }
        EdgeEndpoint::Subgraph(sg_idx) => {
            let sg = &subgraphs[sg_idx];
            (sg.x, sg.y, sg.w, sg.h)
        }
    }
}

fn layout_and_render_graph(model: &mut GraphModel, palette: &MermaidPalette) -> (String, u32, u32) {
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

    let horizontal = matches!(model.dir, FlowDir::Lr | FlowDir::Rl);
    let reversed = matches!(model.dir, FlowDir::Bt | FlowDir::Rl);
    let node_gap = 34.0f32;
    let max_edge_lbl_w = model
        .edges
        .iter()
        .filter(|e| !e.label.is_empty())
        .map(|e| {
            let lines = wrap_label(&e.label, 26);
            text_width_est(&lines, 11.0) + 24.0
        })
        .fold(0.0f32, f32::max);
    let max_edge_lbl_h = model
        .edges
        .iter()
        .filter(|e| !e.label.is_empty())
        .map(|e| (wrap_label(&e.label, 26).len() as f32) * 14.0 + 18.0)
        .fold(0.0f32, f32::max);
    let layer_gap = if horizontal {
        68.0f32.max(max_edge_lbl_w + 26.0)
    } else {
        64.0f32.max(max_edge_lbl_h + 24.0)
    };

    // 2. Hierarchical subgraph-aware layout
    let has_non_empty_sg = model.subgraphs.iter().any(|sg| !sg.nodes.is_empty());
    if !has_non_empty_sg {
        let all_nodes: Vec<usize> = (0..model.nodes.len()).collect();
        let node_edges: Vec<(usize, usize)> = model
            .edges
            .iter()
            .filter_map(|e| match (e.from, e.to) {
                (EdgeEndpoint::Node(u), EdgeEndpoint::Node(v)) => Some((u, v)),
                _ => None,
            })
            .collect();
        layout_subset(
            &all_nodes,
            &node_edges,
            &mut model.nodes,
            horizontal,
            reversed,
            layer_gap,
            node_gap,
        );
    } else {
        #[derive(Clone, Copy)]
        enum MacroKind {
            Subgraph(usize),
            Node(usize),
        }
        struct MacroBox {
            kind: MacroKind,
            w: f32,
            h: f32,
            x: f32,
            y: f32,
            inner_offset_x: f32,
        }

        let pad_x = 18.0f32;
        let pad_top = 36.0f32;
        let pad_bot = 16.0f32;

        let mut macros: Vec<MacroBox> = Vec::new();
        let mut sg_to_macro: HashMap<usize, usize> = HashMap::new();
        let mut node_to_macro: HashMap<usize, usize> = HashMap::new();

        for (sg_idx, sg) in model.subgraphs.iter().enumerate() {
            if sg.nodes.is_empty() {
                continue;
            }
            let sg_set: std::collections::HashSet<usize> = sg.nodes.iter().copied().collect();
            let internal_edges: Vec<(usize, usize)> = model
                .edges
                .iter()
                .filter_map(|e| match (e.from, e.to) {
                    (EdgeEndpoint::Node(u), EdgeEndpoint::Node(v))
                        if sg_set.contains(&u) && sg_set.contains(&v) =>
                    {
                        Some((u, v))
                    }
                    _ => None,
                })
                .collect();
            let (inner_w, inner_h) = layout_subset(
                &sg.nodes,
                &internal_edges,
                &mut model.nodes,
                horizontal,
                reversed,
                56.0,
                24.0,
            );
            let title_w = text_width_est(&[sg.title.clone()], 12.0) + 32.0;
            let outer_w = (inner_w + pad_x * 2.0).max(title_w);
            let outer_h = inner_h + pad_top + pad_bot;
            let inner_offset_x = (outer_w - inner_w) * 0.5;
            let mi = macros.len();
            sg_to_macro.insert(sg_idx, mi);
            for &nid in &sg.nodes {
                node_to_macro.insert(nid, mi);
            }
            macros.push(MacroBox {
                kind: MacroKind::Subgraph(sg_idx),
                w: outer_w,
                h: outer_h,
                x: 0.0,
                y: 0.0,
                inner_offset_x,
            });
        }

        for (nid, node) in model.nodes.iter().enumerate() {
            if node.subgraph.is_none() {
                let mi = macros.len();
                node_to_macro.insert(nid, mi);
                macros.push(MacroBox {
                    kind: MacroKind::Node(nid),
                    w: node.w,
                    h: node.h,
                    x: 0.0,
                    y: 0.0,
                    inner_offset_x: 0.0,
                });
            }
        }

        let ep_to_macro = |ep: EdgeEndpoint| -> Option<usize> {
            match ep {
                EdgeEndpoint::Subgraph(sg) => sg_to_macro.get(&sg).copied(),
                EdgeEndpoint::Node(nid) => node_to_macro.get(&nid).copied(),
            }
        };

        let mut macro_edges: Vec<(usize, usize)> = Vec::new();
        for e in &model.edges {
            if let (Some(u), Some(v)) = (ep_to_macro(e.from), ep_to_macro(e.to))
                && u != v
            {
                macro_edges.push((u, v));
            }
        }

        let m_count = macros.len();
        let m_ranks = compute_acyclic_ranks(m_count, &macro_edges);

        let max_m_rank = m_ranks.iter().copied().max().unwrap_or(0);
        let mut m_layers: Vec<Vec<usize>> = vec![Vec::new(); max_m_rank + 1];
        for (mi, &r) in m_ranks.iter().enumerate() {
            m_layers[r].push(mi);
        }

        for r in 1..m_layers.len() {
            let mut pos_in_prev: HashMap<usize, usize> = HashMap::new();
            for (pos, &mi) in m_layers[r - 1].iter().enumerate() {
                pos_in_prev.insert(mi, pos);
            }
            m_layers[r].sort_by(|&a, &b| {
                let avg = |mi: usize| -> f32 {
                    let mut sum = 0.0;
                    let mut cnt = 0.0;
                    for &(u, v) in &macro_edges {
                        if v == mi
                            && let Some(&p) = pos_in_prev.get(&u)
                        {
                            sum += p as f32;
                            cnt += 1.0;
                        }
                    }
                    if cnt > 0.0 { sum / cnt } else { mi as f32 }
                };
                avg(a).partial_cmp(&avg(b)).unwrap_or(std::cmp::Ordering::Equal)
            });
        }

        let m_node_gap = 28.0f32;
        let m_layer_gap = layer_gap.max(58.0);
        let mut m_depths = Vec::with_capacity(m_layers.len());
        let mut m_spans = Vec::with_capacity(m_layers.len());
        for layer in &m_layers {
            let mut max_d = 40.0f32;
            let mut total_s = 0.0f32;
            for (idx, &mi) in layer.iter().enumerate() {
                let (d, s) = if horizontal {
                    (macros[mi].w, macros[mi].h)
                } else {
                    (macros[mi].h, macros[mi].w)
                };
                max_d = max_d.max(d);
                total_s += s;
                if idx + 1 < layer.len() {
                    total_s += m_node_gap;
                }
            }
            m_depths.push(max_d);
            m_spans.push(total_s);
        }

        let max_m_span = m_spans.iter().copied().fold(0.0f32, f32::max);
        let mut m_offsets = Vec::with_capacity(m_layers.len());
        let mut acc = 0.0f32;
        for d in &m_depths {
            m_offsets.push(acc);
            acc += d + m_layer_gap;
        }
        let total_m_depth = (acc - m_layer_gap).max(1.0);

        for (r, layer) in m_layers.iter().enumerate() {
            let mut cross = (max_m_span - m_spans[r]) * 0.5;
            let depth_start = if reversed {
                total_m_depth - m_offsets[r] - m_depths[r]
            } else {
                m_offsets[r]
            };
            for &mi in layer {
                let (mw, mh) = (macros[mi].w, macros[mi].h);
                if horizontal {
                    macros[mi].x = depth_start + (m_depths[r] - mw) * 0.5;
                    macros[mi].y = cross;
                    cross += mh + m_node_gap;
                } else {
                    macros[mi].x = cross;
                    macros[mi].y = depth_start + (m_depths[r] - mh) * 0.5;
                    cross += mw + m_node_gap;
                }
            }
        }

        for mbox in &macros {
            match mbox.kind {
                MacroKind::Subgraph(sg_idx) => {
                    model.subgraphs[sg_idx].x = mbox.x;
                    model.subgraphs[sg_idx].y = mbox.y;
                    model.subgraphs[sg_idx].w = mbox.w;
                    model.subgraphs[sg_idx].h = mbox.h;
                    let dx = mbox.x + mbox.inner_offset_x;
                    let dy = mbox.y + pad_top;
                    for &nid in &model.subgraphs[sg_idx].nodes {
                        model.nodes[nid].x += dx;
                        model.nodes[nid].y += dy;
                    }
                }
                MacroKind::Node(nid) => {
                    model.nodes[nid].x = mbox.x;
                    model.nodes[nid].y = mbox.y;
                }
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
        svg.rect(
            sg.x,
            sg.y,
            sg.w,
            sg.h,
            8.0,
            &palette.subgraph_bg,
            &palette.border,
            1.2,
            true,
        );
        svg.text(
            sg.x + 12.0,
            sg.y + 22.0,
            &sg.title,
            12.0,
            &palette.text_muted,
            "start",
            true,
        );
    }

    // Pair counts for parallel / bidirectional edge separation
    let mut pair_totals: HashMap<(u8, usize, u8, usize), usize> = HashMap::new();
    let ep_key = |ep: EdgeEndpoint| -> (u8, usize) {
        match ep {
            EdgeEndpoint::Node(i) => (0, i),
            EdgeEndpoint::Subgraph(i) => (1, i),
        }
    };
    let ordered_pair = |a: EdgeEndpoint, b: EdgeEndpoint| -> ((u8, usize), (u8, usize)) {
        let ka = ep_key(a);
        let kb = ep_key(b);
        if ka <= kb { (ka, kb) } else { (kb, ka) }
    };
    for e in &model.edges {
        let (k1, k2) = ordered_pair(e.from, e.to);
        *pair_totals.entry((k1.0, k1.1, k2.0, k2.1)).or_insert(0) += 1;
    }
    let mut pair_seen: HashMap<(u8, usize, u8, usize), usize> = HashMap::new();
    let (mut bounds_min_x, mut bounds_min_y) = (f32::INFINITY, f32::INFINITY);
    let (mut bounds_max_x, mut bounds_max_y) = (f32::NEG_INFINITY, f32::NEG_INFINITY);
    for n in &model.nodes {
        bounds_min_x = bounds_min_x.min(n.x);
        bounds_min_y = bounds_min_y.min(n.y);
        bounds_max_x = bounds_max_x.max(n.x + n.w);
        bounds_max_y = bounds_max_y.max(n.y + n.h);
    }
    if !bounds_min_x.is_finite() {
        bounds_min_x = 0.0;
        bounds_min_y = 0.0;
        bounds_max_x = 100.0;
        bounds_max_y = 100.0;
    }

    struct DeferredEdgeLabel {
        x: f32,
        y: f32,
        label: String,
    }
    let mut deferred_labels: Vec<DeferredEdgeLabel> = Vec::new();
    let mut back_edge_idx = 0usize;

    // Edges
    for edge in &model.edges {
        let (ax0, ay0, aw, ah) = endpoint_rect(edge.from, &model.nodes, &model.subgraphs);
        let (bx0, by0, bw, bh) = endpoint_rect(edge.to, &model.nodes, &model.subgraphs);
        let (ax, ay) = (ax0 + aw * 0.5, ay0 + ah * 0.5);
        let (bx, by) = (bx0 + bw * 0.5, by0 + bh * 0.5);

        let (k1, k2) = ordered_pair(edge.from, edge.to);
        let pkey = (k1.0, k1.1, k2.0, k2.1);
        let total_for_pair = pair_totals.get(&pkey).copied().unwrap_or(1);
        let seen_idx = *pair_seen.entry(pkey).and_modify(|c| *c += 1).or_insert(0);
        let lane_offset = if total_for_pair > 1 {
            (seen_idx as f32 - (total_for_pair as f32 - 1.0) * 0.5) * 34.0
        } else {
            0.0
        };

        let is_back_edge = edge.from != edge.to
            && if horizontal {
                (!reversed && bx < ax - 2.0) || (reversed && bx > ax + 2.0)
            } else {
                (!reversed && by < ay - 2.0) || (reversed && by > ay + 2.0)
            };

        let (x1, y1, cx1, cy1, cx2, cy2, x2, y2) = if edge.from == edge.to {
            let sx = ax0 + aw;
            let sy = ay - 6.0;
            let ex = ax0 + aw;
            let ey = ay + 6.0;
            (sx, sy, sx + 48.0, sy - 26.0, ex + 48.0, ey + 26.0, ex, ey)
        } else if is_back_edge {
            let lane_tier = (back_edge_idx / 2) as f32;
            let use_second_side = back_edge_idx % 2 == 1;
            back_edge_idx += 1;
            if horizontal {
                let top_side = !use_second_side;
                let sx = ax;
                let ex = bx;
                let sy = if top_side { ay0 } else { ay0 + ah };
                let ey = if top_side { by0 } else { by0 + bh };
                let outer_y = if top_side {
                    bounds_min_y - 48.0 - lane_tier * 46.0
                } else {
                    bounds_max_y + 48.0 + lane_tier * 46.0
                };
                let avg_y = 0.5 * (sy + ey);
                let ctrl_y = outer_y + (outer_y - avg_y) * 0.35;
                (sx, sy, sx, ctrl_y, ex, ctrl_y, ex, ey)
            } else {
                let right_side = !use_second_side;
                let sx = if right_side { ax0 + aw } else { ax0 };
                let ex = if right_side { bx0 + bw } else { bx0 };
                let sy = ay;
                let ey = by;
                let outer_x = if right_side {
                    bounds_max_x + 56.0 + lane_tier * 46.0
                } else {
                    bounds_min_x - 56.0 - lane_tier * 46.0
                };
                let avg_x = 0.5 * (sx + ex);
                let ctrl_x = outer_x + (outer_x - avg_x) * 0.35;
                (sx, sy, ctrl_x, sy, ctrl_x, ey, ex, ey)
            }
        } else if horizontal {
            let forward = bx >= ax;
            let sx = if forward { ax0 + aw } else { ax0 };
            let ex = if forward { bx0 } else { bx0 + bw };
            let sy = (ay + lane_offset * 0.35).clamp(ay0 + 8.0, ay0 + ah - 8.0);
            let ey = (by + lane_offset * 0.35).clamp(by0 + 8.0, by0 + bh - 8.0);
            let mid_x = (sx + ex) * 0.5;
            (sx, sy, mid_x, sy + lane_offset, mid_x, ey + lane_offset, ex, ey)
        } else {
            let forward = by >= ay;
            let sy = if forward { ay0 + ah } else { ay0 };
            let ey = if forward { by0 } else { by0 + bh };
            let sx = (ax + lane_offset * 0.35).clamp(ax0 + 8.0, ax0 + aw - 8.0);
            let ex = (bx + lane_offset * 0.35).clamp(bx0 + 8.0, bx0 + bw - 8.0);
            let mid_y = (sy + ey) * 0.5;
            (sx, sy, sx + lane_offset, mid_y, ex + lane_offset, mid_y, ex, ey)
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
            // Cubic midpoint t = 0.5; drawn after nodes so labels are never occluded
            let lx = 0.125 * x1 + 0.375 * cx1 + 0.375 * cx2 + 0.125 * x2;
            let ly = 0.125 * y1 + 0.375 * cy1 + 0.375 * cy2 + 0.125 * y2;
            deferred_labels.push(DeferredEdgeLabel {
                x: lx,
                y: ly,
                label: edge.label.clone(),
            });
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

    // Edge labels above nodes so boxes never occlude edge text
    for lbl in deferred_labels {
        let lines = wrap_label(&lbl.label, 26);
        let lw = text_width_est(&lines, 11.0) + 14.0;
        let lh = (lines.len() as f32) * 14.0 + 8.0;
        svg.rect(
            lbl.x - lw * 0.5,
            lbl.y - lh * 0.5,
            lw,
            lh,
            4.0,
            &palette.label_bg,
            &palette.border,
            0.8,
            false,
        );
        svg.text_lines_centered(
            lbl.x,
            lbl.y,
            &lines,
            11.0,
            14.0,
            &palette.text_muted,
            false,
        );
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

    let p_lines: Vec<Vec<String>> = participants
        .iter()
        .map(|p| wrap_label(&p.label, 22))
        .collect();
    let max_p_lines = p_lines.iter().map(|l| l.len()).max().unwrap_or(1).max(1);
    let box_h = ((max_p_lines as f32) * 16.0 + 18.0).max(38.0);
    let p_widths: Vec<f32> = p_lines
        .iter()
        .map(|lines| (text_width_est(lines, 12.5) + 28.0).clamp(110.0, 260.0))
        .collect();

    let n_p = participants.len();
    let mut adj_gaps = vec![0.0f32; n_p.saturating_sub(1)];
    for i in 0..adj_gaps.len() {
        adj_gaps[i] = ((p_widths[i] + p_widths[i + 1]) * 0.5 + 40.0).max(180.0);
    }
    for item in &items {
        if let SeqItem::Message {
            from, to, label, ..
        } = item
            && from != to
            && !label.is_empty()
        {
            let lo = (*from).min(*to);
            let hi = (*from).max(*to);
            let lines = wrap_label(label, 34);
            let needed = text_width_est(&lines, 11.5) + 46.0;
            let span_count = (hi - lo) as f32;
            let cur_span: f32 = adj_gaps[lo..hi].iter().sum();
            if cur_span < needed {
                let extra_per = (needed - cur_span) / span_count;
                for g in &mut adj_gaps[lo..hi] {
                    *g += extra_per;
                }
            }
        }
    }

    let mut p_x = Vec::with_capacity(n_p);
    let mut cur_x = p_widths[0] * 0.5;
    for i in 0..n_p {
        p_x.push(cur_x);
        if i + 1 < n_p {
            cur_x += adj_gaps[i];
        }
    }

    let row_heights: Vec<f32> = items
        .iter()
        .map(|item| match item {
            SeqItem::Message { label, .. } if !label.is_empty() => {
                let lines = wrap_label(label, 34);
                44.0 + (lines.len().saturating_sub(1) as f32) * 14.0
            }
            SeqItem::Note { text, .. } => {
                let lines = wrap_label(text, 44);
                36.0 + (lines.len().saturating_sub(1) as f32) * 14.0
            }
            _ => 42.0,
        })
        .collect();
    let body_top = box_h + 28.0;
    let body_bottom = body_top + row_heights.iter().sum::<f32>().max(44.0) + 16.0;

    let mut svg = SvgBuilder::new();
    // Lifelines
    for &cx in &p_x {
        svg.line(cx, box_h, cx, body_bottom, &palette.border, 1.3, true, None);
    }

    // Participant top & bottom boxes
    for (i, lines) in p_lines.iter().enumerate() {
        let w = p_widths[i];
        let x = p_x[i] - w * 0.5;
        svg.rect(x, 0.0, w, box_h, 6.0, &palette.surface, &palette.border, 1.5, false);
        svg.text_lines_centered(p_x[i], box_h * 0.5, lines, 12.5, 16.0, &palette.text, true);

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
        svg.text_lines_centered(
            p_x[i],
            body_bottom + box_h * 0.5,
            lines,
            12.5,
            16.0,
            &palette.text,
            true,
        );
    }

    // Track loop/alt frames and draw items
    let mut block_stack: Vec<(String, String, f32)> = Vec::new();
    let frame_left = p_x.first().copied().unwrap_or(0.0) - p_widths.first().copied().unwrap_or(100.0) * 0.5 - 12.0;
    let frame_right = p_x.last().copied().unwrap_or(100.0) + p_widths.last().copied().unwrap_or(100.0) * 0.5 + 12.0;

    let mut cur_y = body_top;
    for (idx, item) in items.iter().enumerate() {
        let rh = row_heights[idx];
        let y = cur_y + rh * 0.55;
        cur_y += rh;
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
                let lines = wrap_label(text, 44);
                let nw = (text_width_est(&lines, 11.5) + 24.0).max(x_max - x_min + 40.0);
                let nh = (lines.len() as f32) * 14.0 + 14.0;
                let nx = (x_min + x_max) * 0.5 - nw * 0.5;
                svg.rect(
                    nx,
                    y - nh * 0.5,
                    nw,
                    nh,
                    4.0,
                    &palette.header_bg,
                    &palette.border,
                    1.1,
                    false,
                );
                svg.text_lines_centered(
                    nx + nw * 0.5,
                    y,
                    &lines,
                    11.5,
                    14.0,
                    &palette.text,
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
                        x1 + 44.0,
                        y - 8.0,
                        x1 + 44.0,
                        y + 12.0,
                        x1 + 2.0,
                        y + 12.0,
                        &palette.edge,
                        1.6,
                        *dashed,
                        Some("arrow"),
                    );
                    if !label.is_empty() {
                        let lines = wrap_label(label, 28);
                        svg.text_lines_centered(
                            x1 + 50.0 + text_width_est(&lines, 11.5) * 0.5,
                            y + 2.0,
                            &lines,
                            11.5,
                            14.0,
                            &palette.text,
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
                        let lines = wrap_label(label, 34);
                        let lw = text_width_est(&lines, 11.5) + 12.0;
                        let lh = (lines.len() as f32) * 14.0 + 4.0;
                        svg.rect(
                            mx - lw * 0.5,
                            y - lh - 4.0,
                            lw,
                            lh,
                            3.0,
                            &palette.bg,
                            "none",
                            0.0,
                            false,
                        );
                        svg.text_lines_centered(
                            mx,
                            y - lh * 0.5 - 4.0,
                            &lines,
                            11.5,
                            14.0,
                            &palette.text,
                            false,
                        );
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

pub fn parse_svg_tree(svg: &str) -> Result<Arc<resvg::usvg::Tree>, String> {
    let opts = resvg::usvg::Options {
        fontdb: shared_fontdb().clone(),
        ..Default::default()
    };
    let tree =
        resvg::usvg::Tree::from_str(svg, &opts).map_err(|e| format!("SVG parse failed: {e}"))?;
    Ok(Arc::new(tree))
}

fn pixmap_to_bgra_render_image(pixmap: resvg::tiny_skia::Pixmap) -> Result<Arc<RenderImage>, String> {
    let pw = pixmap.width();
    let ph = pixmap.height();
    let mut out = Vec::with_capacity((pw * ph * 4) as usize);
    for px in pixmap.pixels() {
        let a = px.alpha();
        if a == 0 {
            out.extend_from_slice(&[0, 0, 0, 0]);
        } else if a == 255 {
            // GPUI RenderImage expects BGRA pixel layout
            out.extend_from_slice(&[px.blue(), px.green(), px.red(), 255]);
        } else {
            let unpre = |c: u8| -> u8 {
                (((c as u16) * 255) / (a as u16)).min(255) as u8
            };
            out.extend_from_slice(&[unpre(px.blue()), unpre(px.green()), unpre(px.red()), a]);
        }
    }
    let img = image::RgbaImage::from_raw(pw, ph, out)
        .ok_or_else(|| "Failed to build RgbaImage from raster buffer".to_string())?;
    Ok(Arc::new(RenderImage::new(vec![image::Frame::new(img)])))
}

/// Renders a vector `usvg::Tree` viewport directly at Retina device pixel resolution
/// for crisp panning and zooming at any scale.
pub fn render_svg_viewport_to_render_image(
    tree: &resvg::usvg::Tree,
    viewport_w: u32,
    viewport_h: u32,
    scale_factor: f32,
    zoom: f32,
    pan_x: f32,
    pan_y: f32,
) -> Result<Arc<RenderImage>, String> {
    let s = scale_factor.clamp(1.0, 3.0);
    let vw = viewport_w.max(1) as f32;
    let vh = viewport_h.max(1) as f32;
    let pw = ((vw * s).ceil() as u32).clamp(1, 4096);
    let ph = ((vh * s).ceil() as u32).clamp(1, 4096);
    let mut pixmap = resvg::tiny_skia::Pixmap::new(pw, ph)
        .ok_or_else(|| "Failed to allocate vector viewport pixmap".to_string())?;
    let sx = pw as f32 / vw;
    let sy = ph as f32 / vh;
    let z = zoom.clamp(0.1, 20.0);
    let transform = resvg::tiny_skia::Transform::from_scale(z * sx, z * sy)
        .post_translate(pan_x * sx, pan_y * sy);
    resvg::render(tree, transform, &mut pixmap.as_mut());
    pixmap_to_bgra_render_image(pixmap)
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
    _scale: f32,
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
            Ok(svg) => match parse_svg_tree(&svg) {
                Ok(tree) => {
                    let size = tree.size();
                    MermaidRenderResult::Ready {
                        tree,
                        svg,
                        width: size.width().ceil().max(1.0) as u32,
                        height: size.height().ceil().max(1.0) as u32,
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
        Ok((_kind, svg, logical_w, logical_h)) => match parse_svg_tree(&svg) {
            Ok(tree) => MermaidRenderResult::Ready {
                tree,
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

    #[test]
    fn tul_studio_readme_diagrams_layout_without_phantom_subgraphs_and_render_scalable_vector() {
        let pal = test_palette();
        let readme = include_str!("../../README.md");
        let blocks = extract_mermaid_blocks(readme);
        assert_eq!(blocks.len(), 3, "expected 3 mermaid diagrams in tul-studio README");

        // Diagram 1: flowchart TB with subgraphs and subgraph-to-subgraph edges
        let lines1 = strip_mermaid_preamble(&blocks[0].1);
        let mut model1 = parse_flowchart(&lines1).expect("diagram 1 should parse");
        assert_eq!(model1.subgraphs.len(), 6);
        // Subgraph IDs like "UI", "State", "CoreIDE" must NOT become phantom standalone nodes
        for sg_id in ["UI", "State", "CoreIDE", "Debug", "Plugins", "DevTools"] {
            assert!(
                !model1.node_index.contains_key(sg_id),
                "subgraph ID {sg_id} should not become a phantom node"
            );
        }
        let (_svg1, w1, h1) = layout_and_render_graph(&mut model1, &pal);
        assert!(w1 > 200 && h1 > 200);
        // Subgraph bounding boxes must not overlap each other
        for i in 0..model1.subgraphs.len() {
            for j in (i + 1)..model1.subgraphs.len() {
                let a = &model1.subgraphs[i];
                let b = &model1.subgraphs[j];
                let overlap_x = a.x < b.x + b.w && b.x < a.x + a.w;
                let overlap_y = a.y < b.y + b.h && b.y < a.y + a.h;
                assert!(
                    !(overlap_x && overlap_y),
                    "subgraphs '{}' and '{}' overlap!",
                    a.title,
                    b.title
                );
            }
        }

        // Diagram 2: flowchart LR with `&` inside labels and cycle `Editor -> LspMgr -> Servers -> Editor`
        let lines2 = strip_mermaid_preamble(&blocks[1].1);
        let mut model2 = parse_flowchart(&lines2).expect("diagram 2 should parse");
        assert!(
            model2
                .nodes
                .iter()
                .all(|n| !n.label.contains("Diff[\"") && !n.label.contains("\"]")),
            "diagram 2 must not split '&' inside quoted node labels"
        );
        assert!(
            model2
                .nodes
                .iter()
                .any(|n| n.label == "DiffEngine (Unified & Split + Syntax Highlighting)"),
            "expected intact DiffEngine label"
        );
        let (_svg2, _w2, _h2) = layout_and_render_graph(&mut model2, &pal);
        let editor_x = model2.nodes[model2.node_index["Editor"]].x;
        let lsp_x = model2.nodes[model2.node_index["LspMgr"]].x;
        let servers_x = model2.nodes[model2.node_index["Servers"]].x;
        assert!(
            editor_x < lsp_x && lsp_x < servers_x,
            "cyclic LR chain must advance left-to-right: Editor={editor_x}, LspMgr={lsp_x}, Servers={servers_x}"
        );
        for i in 0..model2.nodes.len() {
            for j in (i + 1)..model2.nodes.len() {
                let a = &model2.nodes[i];
                let b = &model2.nodes[j];
                let overlap_x = a.x < b.x + b.w && b.x < a.x + a.w;
                let overlap_y = a.y < b.y + b.h && b.y < a.y + a.h;
                assert!(
                    !(overlap_x && overlap_y),
                    "nodes '{}' and '{}' overlap in diagram 2!",
                    a.id,
                    b.id
                );
            }
        }

        // All 3 diagrams render to vector trees and crisp high-zoom viewports
        for (_hash, src) in blocks {
            match render_mermaid_block(&src, &pal, 2.0, None) {
                MermaidRenderResult::Ready { tree, .. } => {
                    let img1 = render_svg_viewport_to_render_image(&tree, 640, 360, 2.0, 1.0, 0.0, 0.0)
                        .expect("1x viewport render");
                    let img4 = render_svg_viewport_to_render_image(&tree, 640, 360, 2.0, 4.0, -100.0, -50.0)
                        .expect("4x zoomed viewport render");
                    assert_eq!(img1.size(0).width.0 as u32, 1280);
                    assert_eq!(img4.size(0).width.0 as u32, 1280);
                }
                MermaidRenderResult::Error { message } => panic!("README diagram error: {message}"),
                MermaidRenderResult::Unsupported { kind } => panic!("README diagram unsupported: {kind}"),
            }
        }
    }
}
