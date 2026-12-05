use std::collections::HashMap;
use std::io::Cursor;

use image::codecs::png::PngEncoder;
use image::{ColorType, ImageEncoder as _, ImageFormat, Rgba, RgbaImage};
use serde::{Deserialize, Serialize};

use crate::protocol::{ElementInfo, RectDto, UiSnapshot, WindowInfo};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct InsetsDto {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LayoutTreeNode {
    pub id: String,
    pub path: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    pub bounds: RectDto,
    pub visible: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub insets_from_parent: Option<InsetsDto>,
    pub overflows_parent: bool,
    pub children: Vec<LayoutTreeNode>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuditSeverity {
    Error,
    Warning,
    Info,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AuditIssue {
    pub severity: AuditSeverity,
    pub kind: String,
    pub message: String,
    pub element_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bounds: Option<RectDto>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LayoutAuditReport {
    pub window: WindowInfo,
    pub total_elements: usize,
    pub visible_elements: usize,
    pub issue_count: usize,
    pub overlap_count: usize,
    pub out_of_bounds_count: usize,
    pub tiny_target_count: usize,
    pub overflow_count: usize,
    #[serde(default)]
    pub missing_label_count: usize,
    pub issues: Vec<AuditIssue>,
}

fn display_id(el: &ElementInfo) -> String {
    if el.id.is_empty() {
        el.path.last().cloned().unwrap_or_else(|| "(anon)".to_string())
    } else {
        el.id.clone()
    }
}

fn rect_insets(child: RectDto, parent: RectDto) -> (InsetsDto, bool) {
    let insets = InsetsDto {
        top: child.y - parent.y,
        right: (parent.x + parent.width) - (child.x + child.width),
        bottom: (parent.y + parent.height) - (child.y + child.height),
        left: child.x - parent.x,
    };
    let overflows = insets.top < -2.0
        || insets.right < -2.0
        || insets.bottom < -2.0
        || insets.left < -2.0;
    (insets, overflows)
}

fn rect_encloses(outer: RectDto, inner: RectDto, tol: f32) -> bool {
    inner.x >= outer.x - tol
        && inner.y >= outer.y - tol
        && inner.x + inner.width <= outer.x + outer.width + tol
        && inner.y + inner.height <= outer.y + outer.height + tol
}

fn rect_intersection_size(a: RectDto, b: RectDto) -> (f32, f32) {
    let left = a.x.max(b.x);
    let top = a.y.max(b.y);
    let right = (a.x + a.width).min(b.x + b.width);
    let bottom = (a.y + a.height).min(b.y + b.height);
    ((right - left).max(0.0), (bottom - top).max(0.0))
}

/// Reconstruct a nested layout tree from flat `ElementInfo.path` vectors.
pub fn build_layout_tree(snap: &UiSnapshot) -> Vec<LayoutTreeNode> {
    let mut indices: Vec<usize> = (0..snap.elements.len()).collect();
    indices.sort_by_key(|&i| snap.elements[i].path.len());

    let mut path_to_idx: HashMap<Vec<String>, usize> = HashMap::new();
    let mut nodes: Vec<LayoutTreeNode> = Vec::with_capacity(snap.elements.len());
    let mut parent_of: Vec<Option<usize>> = vec![None; snap.elements.len()];

    for (pos, &orig_idx) in indices.iter().enumerate() {
        let el = &snap.elements[orig_idx];
        let mut found_parent = None;
        for len in (1..el.path.len()).rev() {
            if let Some(&p_pos) = path_to_idx.get(&el.path[..len]) {
                found_parent = Some(p_pos);
                break;
            }
        }
        parent_of[pos] = found_parent;

        let (insets_from_parent, overflows_parent) = if let Some(p_pos) = found_parent {
            let (ins, ov) = rect_insets(el.bounds, nodes[p_pos].bounds);
            (Some(ins), ov)
        } else {
            (None, false)
        };

        let text = el
            .text
            .clone()
            .or_else(|| el.label.clone())
            .or_else(|| el.value.clone());

        path_to_idx.insert(el.path.clone(), pos);
        nodes.push(LayoutTreeNode {
            id: display_id(el),
            path: el.path.clone(),
            role: el.role.clone(),
            text,
            bounds: el.bounds,
            visible: el.visible,
            disabled: el.disabled,
            insets_from_parent,
            overflows_parent,
            children: Vec::new(),
        });
    }

    // Assemble bottom-up from deepest to shallowest
    let mut slots: Vec<Option<LayoutTreeNode>> = nodes.into_iter().map(Some).collect();
    for pos in (0..slots.len()).rev() {
        if let Some(p_pos) = parent_of[pos]
            && let Some(node) = slots[pos].take()
            && let Some(ref mut parent) = slots[p_pos]
        {
            parent.children.push(node);
        }
    }

    slots
        .into_iter()
        .flatten()
        .map(|mut n| {
            sort_children_recursive(&mut n);
            n
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RenderNodeKind {
    View,
    Component,
    Element,
    Text,
    Source,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RenderTreeNode {
    pub key: String,
    pub label: String,
    pub kind: RenderNodeKind,
    pub path: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bounds: Option<RectDto>,
    pub visible: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub element: Option<ElementInfo>,
    pub children: Vec<RenderTreeNode>,
}

fn classify_segment(seg: &str) -> (RenderNodeKind, String) {
    if let Some(rest) = seg.strip_prefix("view:") {
        return (RenderNodeKind::View, rest.to_string());
    }
    if seg.starts_with("CodeLocation(") {
        if let Some(file_start) = seg.find("file: \"") {
            let after_file = &seg[file_start + 7..];
            if let Some(file_end) = after_file.find('"') {
                let file_path = &after_file[..file_end];
                let short_file = file_path.rsplit('/').next().unwrap_or(file_path);
                let line_part = seg
                    .find("line: ")
                    .and_then(|idx| {
                        let rest = &seg[idx + 6..];
                        let end = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
                        (!rest[..end].is_empty()).then(|| &rest[..end])
                    })
                    .unwrap_or("?");
                return (RenderNodeKind::Source, format!("{short_file}:{line_part}"));
            }
        }
        return (RenderNodeKind::Source, "CodeLocation".to_string());
    }
    if seg.contains("::") {
        let short = seg.rsplit("::").next().unwrap_or(seg);
        return (RenderNodeKind::Component, short.to_string());
    }
    let label = if seg.is_empty() {
        "(anon)".to_string()
    } else {
        format!("#{seg}")
    };
    (RenderNodeKind::Element, label)
}

fn union_rect(a: Option<RectDto>, b: RectDto) -> RectDto {
    match a {
        None => b,
        Some(prev) => {
            let min_x = prev.x.min(b.x);
            let min_y = prev.y.min(b.y);
            let max_x = (prev.x + prev.width).max(b.x + b.width);
            let max_y = (prev.y + prev.height).max(b.y + b.height);
            RectDto::new(min_x, min_y, (max_x - min_x).max(0.0), (max_y - min_y).max(0.0))
        }
    }
}

fn finalize_render_node(node: &mut RenderTreeNode) -> Option<RectDto> {
    let mut agg = node.bounds;
    for child in &mut node.children {
        if let Some(cb) = finalize_render_node(child) {
            agg = Some(union_rect(agg, cb));
        }
    }
    if node.bounds.is_none() {
        node.bounds = agg;
    }
    node.children.sort_by(|a, b| {
        match (a.bounds, b.bounds) {
            (Some(ab), Some(bb)) => ab.y.total_cmp(&bb.y).then_with(|| ab.x.total_cmp(&bb.x)),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => a.label.cmp(&b.label),
        }
    });
    node.bounds
}

/// Reconstruct the full GPUI render tree from every `ElementInfo` and `TextInfo` path trie,
/// materializing intermediate `View`, `Component`, `Element`, `Source`, and `Text` nodes.
pub fn build_render_tree(snap: &UiSnapshot) -> Vec<RenderTreeNode> {
    let mut arena: Vec<RenderTreeNode> = Vec::new();
    let mut path_to_idx: HashMap<Vec<String>, usize> = HashMap::new();
    let mut child_links: Vec<Vec<usize>> = Vec::new();
    let mut roots: Vec<usize> = Vec::new();

    let ensure_path = |path: &[String],
                       arena: &mut Vec<RenderTreeNode>,
                       path_to_idx: &mut HashMap<Vec<String>, usize>,
                       child_links: &mut Vec<Vec<usize>>,
                       roots: &mut Vec<usize>|
     -> Option<usize> {
        if path.is_empty() {
            return None;
        }
        let mut parent_idx: Option<usize> = None;
        for depth in 0..path.len() {
            let prefix = path[..=depth].to_vec();
            let idx = if let Some(&existing) = path_to_idx.get(&prefix) {
                existing
            } else {
                let seg = &path[depth];
                let (kind, label) = classify_segment(seg);
                let new_idx = arena.len();
                arena.push(RenderTreeNode {
                    key: prefix.join("/"),
                    label,
                    kind,
                    path: prefix.clone(),
                    role: None,
                    text: None,
                    bounds: None,
                    visible: true,
                    element: None,
                    children: Vec::new(),
                });
                child_links.push(Vec::new());
                path_to_idx.insert(prefix, new_idx);
                if let Some(p) = parent_idx {
                    child_links[p].push(new_idx);
                } else {
                    roots.push(new_idx);
                }
                new_idx
            };
            parent_idx = Some(idx);
        }
        parent_idx
    };

    for el in &snap.elements {
        if let Some(idx) = ensure_path(
            &el.path,
            &mut arena,
            &mut path_to_idx,
            &mut child_links,
            &mut roots,
        ) {
            let node = &mut arena[idx];
            node.role = el.role.clone();
            node.text = el.text.clone().or_else(|| el.label.clone());
            node.bounds = Some(el.bounds);
            node.visible = el.visible;
            node.element = Some(el.clone());
        }
    }

    for (t_idx, txt) in snap
        .texts
        .iter()
        .enumerate()
        .filter(|(_, t)| t.visible && !t.text.trim().is_empty())
    {
        let parent_idx = ensure_path(
            &txt.path,
            &mut arena,
            &mut path_to_idx,
            &mut child_links,
            &mut roots,
        );
        let snippet: String = txt.text.trim().chars().take(40).collect();
        let parent_key = parent_idx
            .map(|p| arena[p].key.clone())
            .unwrap_or_else(|| "root".to_string());
        let leaf_idx = arena.len();
        arena.push(RenderTreeNode {
            key: format!("{parent_key}/__text#{t_idx}"),
            label: format!("{snippet:?}"),
            kind: RenderNodeKind::Text,
            path: txt.path.clone(),
            role: Some("Text".to_string()),
            text: Some(txt.text.clone()),
            bounds: Some(txt.bounds),
            visible: txt.visible,
            element: None,
            children: Vec::new(),
        });
        child_links.push(Vec::new());
        if let Some(p) = parent_idx {
            child_links[p].push(leaf_idx);
        } else {
            roots.push(leaf_idx);
        }
    }

    fn take_subtree(
        idx: usize,
        slots: &mut [Option<RenderTreeNode>],
        child_links: &[Vec<usize>],
    ) -> Option<RenderTreeNode> {
        let mut node = slots[idx].take()?;
        for &c_idx in &child_links[idx] {
            if let Some(child) = take_subtree(c_idx, slots, child_links) {
                node.children.push(child);
            }
        }
        Some(node)
    }

    let mut slots: Vec<Option<RenderTreeNode>> = arena.into_iter().map(Some).collect();
    let mut out = Vec::with_capacity(roots.len());
    for r_idx in roots {
        if let Some(mut root_node) = take_subtree(r_idx, &mut slots, &child_links) {
            finalize_render_node(&mut root_node);
            out.push(root_node);
        }
    }
    out
}

fn sort_children_recursive(node: &mut LayoutTreeNode) {
    node.children.sort_by(|a, b| {
        a.bounds
            .y
            .total_cmp(&b.bounds.y)
            .then_with(|| a.bounds.x.total_cmp(&b.bounds.x))
    });
    for child in &mut node.children {
        sort_children_recursive(child);
    }
}

fn is_interactive_element(el: &ElementInfo) -> bool {
    if let Some(ref role) = el.role {
        let r = role.to_ascii_lowercase();
        if matches!(
            r.as_str(),
            "button" | "checkbox" | "input" | "switch" | "tab" | "radio" | "slider"
        ) {
            return true;
        }
    }
    let id = el.id.as_str();
    id.contains("-btn") || id.contains("-mode-") || id.contains("-preset-") || id.contains("-vp-")
}

/// Run deterministic box-model and UI/UX layout heuristics on a snapshot.
pub fn audit_snapshot(snap: &UiSnapshot) -> LayoutAuditReport {
    let mut issues = Vec::new();
    let mut overlap_count = 0usize;
    let mut out_of_bounds_count = 0usize;
    let mut tiny_target_count = 0usize;
    let mut overflow_count = 0usize;
    let mut missing_label_count = 0usize;

    let visible: Vec<&ElementInfo> = snap.elements.iter().filter(|e| e.visible).collect();
    let win_w = snap.window.width;
    let win_h = snap.window.height;

    // 1. Finite/positive bounds, window containment, and minimum hit target size
    for &el in &visible {
        let b = el.bounds;
        let name = display_id(el);
        if !b.x.is_finite() || !b.y.is_finite() || !b.width.is_finite() || !b.height.is_finite() {
            issues.push(AuditIssue {
                severity: AuditSeverity::Error,
                kind: "non_finite_bounds".to_string(),
                message: format!("Element #{name} has non-finite bounds: {b:?}"),
                element_ids: vec![name],
                bounds: Some(b),
            });
            continue;
        }

        if b.width <= 0.0 || b.height <= 0.0 {
            issues.push(AuditIssue {
                severity: AuditSeverity::Warning,
                kind: "zero_size_element".to_string(),
                message: format!("Visible element #{name} has non-positive size ({:.1}×{:.1})", b.width, b.height),
                element_ids: vec![name],
                bounds: Some(b),
            });
            continue;
        }

        if b.x < -2.0 || b.y < -2.0 || b.x + b.width > win_w + 2.0 || b.y + b.height > win_h + 2.0 {
            out_of_bounds_count += 1;
            issues.push(AuditIssue {
                severity: AuditSeverity::Warning,
                kind: "out_of_window".to_string(),
                message: format!(
                    "Element #{name} ({:.1},{:.1} {:.1}×{:.1}) extends outside window ({win_w:.0}×{win_h:.0})",
                    b.x, b.y, b.width, b.height
                ),
                element_ids: vec![name.clone()],
                bounds: Some(b),
            });
        }

        if is_interactive_element(el) {
            if b.width < 18.0 || b.height < 18.0 {
                tiny_target_count += 1;
                issues.push(AuditIssue {
                    severity: AuditSeverity::Warning,
                    kind: "tiny_hit_target".to_string(),
                    message: format!(
                        "Interactive element #{name} is smaller than 18×18px ({:.1}×{:.1})",
                        b.width, b.height
                    ),
                    element_ids: vec![name.clone()],
                    bounds: Some(b),
                });
            }

            let has_label = el.label.as_deref().is_some_and(|s| !s.trim().is_empty())
                || el.text.as_deref().is_some_and(|s| !s.trim().is_empty())
                || el
                    .placeholder
                    .as_deref()
                    .is_some_and(|s| !s.trim().is_empty());
            if !has_label {
                missing_label_count += 1;
                issues.push(AuditIssue {
                    severity: AuditSeverity::Warning,
                    kind: "missing_accessible_label".to_string(),
                    message: format!(
                        "Interactive element #{name} has no accessible label, text, or placeholder"
                    ),
                    element_ids: vec![name],
                    bounds: Some(b),
                });
            }
        }
    }

    // 2. Sibling overlap detection (same immediate parent prefix, neither enclosing the other)
    let mut by_parent: HashMap<Vec<String>, Vec<&ElementInfo>> = HashMap::new();
    for &el in &visible {
        if el.bounds.width <= 0.0 || el.bounds.height <= 0.0 {
            continue;
        }
        let parent_key = if el.path.len() > 1 {
            el.path[..el.path.len() - 1].to_vec()
        } else {
            Vec::new()
        };
        by_parent.entry(parent_key).or_default().push(el);
    }

    for siblings in by_parent.values() {
        for i in 0..siblings.len() {
            for j in (i + 1)..siblings.len() {
                let a = siblings[i];
                let b = siblings[j];
                if rect_encloses(a.bounds, b.bounds, 1.0) || rect_encloses(b.bounds, a.bounds, 1.0)
                {
                    continue;
                }
                let (iw, ih) = rect_intersection_size(a.bounds, b.bounds);
                if iw > 2.0 && ih > 2.0 {
                    overlap_count += 1;
                    let a_id = display_id(a);
                    let b_id = display_id(b);
                    issues.push(AuditIssue {
                        severity: AuditSeverity::Error,
                        kind: "sibling_overlap".to_string(),
                        message: format!(
                            "Siblings #{a_id} and #{b_id} overlap by {iw:.1}×{ih:.1}px"
                        ),
                        element_ids: vec![a_id, b_id],
                        bounds: Some(RectDto::new(
                            a.bounds.x.max(b.bounds.x),
                            a.bounds.y.max(b.bounds.y),
                            iw,
                            ih,
                        )),
                    });
                }
            }
        }
    }

    // 3. Parent overflow / truncation check via reconstructed tree
    let tree = build_layout_tree(snap);
    collect_tree_overflows(&tree, &mut overflow_count, &mut issues);

    // 4. Text overflow check against enclosing element
    for txt in snap.texts.iter().filter(|t| t.visible && !t.text.trim().is_empty()) {
        if let Some(parent_el) = find_enclosing_path_element(&visible, &txt.path) {
            let pb = parent_el.bounds;
            if txt.bounds.x + txt.bounds.width > pb.x + pb.width + 4.0
                || txt.bounds.x < pb.x - 4.0
            {
                overflow_count += 1;
                let p_id = display_id(parent_el);
                issues.push(AuditIssue {
                    severity: AuditSeverity::Info,
                    kind: "text_overflow".to_string(),
                    message: format!(
                        "Text {:?} ({:.1}px wide) overflows container #{p_id} ({:.1}px wide)",
                        txt.text, txt.bounds.width, pb.width
                    ),
                    element_ids: vec![p_id],
                    bounds: Some(txt.bounds),
                });
            }
        }
    }

    LayoutAuditReport {
        window: snap.window.clone(),
        total_elements: snap.elements.len(),
        visible_elements: visible.len(),
        issue_count: issues.len(),
        overlap_count,
        out_of_bounds_count,
        tiny_target_count,
        overflow_count,
        missing_label_count,
        issues,
    }
}

fn srgb_channel_to_linear(c: u8) -> f32 {
    let v = f32::from(c) / 255.0;
    if v <= 0.03928 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn relative_luminance(px: Rgba<u8>) -> f32 {
    let r = srgb_channel_to_linear(px.0[0]);
    let g = srgb_channel_to_linear(px.0[1]);
    let b = srgb_channel_to_linear(px.0[2]);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// Measure approximate WCAG contrast ratios for visible text regions in a rendered PNG screenshot.
pub fn audit_contrast_from_png(
    png_bytes: &[u8],
    snap: &UiSnapshot,
) -> Result<Vec<AuditIssue>, String> {
    let img = image::load_from_memory_with_format(png_bytes, ImageFormat::Png)
        .map_err(|e| format!("Failed to decode PNG for contrast audit: {e}"))?
        .to_rgba8();
    let (img_w, img_h) = img.dimensions();
    let scale_x = if snap.window.width > 0.0 {
        img_w as f32 / snap.window.width
    } else {
        1.0
    };
    let scale_y = if snap.window.height > 0.0 {
        img_h as f32 / snap.window.height
    } else {
        1.0
    };

    let mut issues = Vec::new();
    for txt in snap.texts.iter().filter(|t| t.visible && !t.text.trim().is_empty()) {
        if txt.bounds.width < 4.0 || txt.bounds.height < 4.0 {
            continue;
        }
        let x0 = ((txt.bounds.x * scale_x).floor().max(0.0) as u32).min(img_w);
        let y0 = ((txt.bounds.y * scale_y).floor().max(0.0) as u32).min(img_h);
        let x1 = (((txt.bounds.x + txt.bounds.width) * scale_x).ceil().max(0.0) as u32).min(img_w);
        let y1 =
            (((txt.bounds.y + txt.bounds.height) * scale_y).ceil().max(0.0) as u32).min(img_h);
        if x1 <= x0 || y1 <= y0 {
            continue;
        }

        let mut lums = Vec::new();
        for y in y0..y1 {
            for x in x0..x1 {
                lums.push(relative_luminance(*img.get_pixel(x, y)));
            }
        }
        if lums.len() < 4 {
            continue;
        }
        lums.sort_by(f32::total_cmp);
        let dark = lums[lums.len() / 10];
        let light = lums[lums.len().saturating_sub(1 + lums.len() / 10)];
        if (light - dark).abs() < 0.005 {
            continue;
        }
        let ratio = (light + 0.05) / (dark + 0.05);
        if ratio < 4.5 {
            let id_hint = txt
                .path
                .last()
                .cloned()
                .unwrap_or_else(|| "text".to_string());
            issues.push(AuditIssue {
                severity: AuditSeverity::Warning,
                kind: "low_contrast".to_string(),
                message: format!(
                    "Text {:?} contrast ratio {ratio:.2}:1 is below WCAG AA (4.5:1)",
                    txt.text
                ),
                element_ids: vec![id_hint],
                bounds: Some(txt.bounds),
            });
        }
    }
    Ok(issues)
}

fn collect_tree_overflows(
    nodes: &[LayoutTreeNode],
    overflow_count: &mut usize,
    issues: &mut Vec<AuditIssue>,
) {
    for node in nodes {
        if node.visible && node.overflows_parent
            && let Some(ins) = node.insets_from_parent
        {
            *overflow_count += 1;
            issues.push(AuditIssue {
                severity: AuditSeverity::Info,
                kind: "child_overflows_parent".to_string(),
                message: format!(
                    "Element #{} overflows parent bounds (insets top={:.1}, right={:.1}, bottom={:.1}, left={:.1})",
                    node.id, ins.top, ins.right, ins.bottom, ins.left
                ),
                element_ids: vec![node.id.clone()],
                bounds: Some(node.bounds),
            });
        }
        collect_tree_overflows(&node.children, overflow_count, issues);
    }
}

fn find_enclosing_path_element<'a>(
    elements: &[&'a ElementInfo],
    text_path: &[String],
) -> Option<&'a ElementInfo> {
    elements
        .iter()
        .copied()
        .filter(|el| !el.path.is_empty() && text_path.starts_with(&el.path))
        .max_by_key(|el| el.path.len())
}

/// Crop a full-window PNG screenshot around `target` (logical window coords),
/// applying HiDPI scaling derived from `window` and optional padding/annotation outlines.
pub fn crop_node_screenshot(
    png_bytes: &[u8],
    window: &WindowInfo,
    target: RectDto,
    pad_px: f32,
    annotate_target: bool,
    extra_annotations: &[RectDto],
) -> Result<(Vec<u8>, u32, u32), String> {
    let img = image::load_from_memory_with_format(png_bytes, ImageFormat::Png)
        .map_err(|e| format!("Failed to decode PNG screenshot: {e}"))?
        .to_rgba8();

    let img_w = img.width();
    let img_h = img.height();
    if img_w == 0 || img_h == 0 {
        return Err("Screenshot image is empty (0×0)".to_string());
    }

    let scale_x = img_w as f32 / window.width.max(1.0);
    let scale_y = img_h as f32 / window.height.max(1.0);
    let pad = pad_px.max(0.0);

    let x0 = (((target.x - pad) * scale_x).floor() as i64).clamp(0, (img_w - 1) as i64) as u32;
    let y0 = (((target.y - pad) * scale_y).floor() as i64).clamp(0, (img_h - 1) as i64) as u32;
    let x1 = (((target.x + target.width + pad) * scale_x).ceil() as i64)
        .clamp((x0 + 1) as i64, img_w as i64) as u32;
    let y1 = (((target.y + target.height + pad) * scale_y).ceil() as i64)
        .clamp((y0 + 1) as i64, img_h as i64) as u32;

    let crop_w = (x1 - x0).max(1);
    let crop_h = (y1 - y0).max(1);
    let mut cropped: RgbaImage = image::imageops::crop_imm(&img, x0, y0, crop_w, crop_h).to_image();

    if annotate_target {
        draw_rect_outline(
            &mut cropped,
            target,
            x0,
            y0,
            scale_x,
            scale_y,
            Rgba([56, 189, 248, 255]),
            2,
        );
    }
    for &extra in extra_annotations {
        draw_rect_outline(
            &mut cropped,
            extra,
            x0,
            y0,
            scale_x,
            scale_y,
            Rgba([239, 68, 68, 255]),
            2,
        );
    }

    let mut out = Vec::new();
    let mut cursor = Cursor::new(&mut out);
    let encoder = PngEncoder::new(&mut cursor);
    encoder
        .write_image(cropped.as_raw(), crop_w, crop_h, ColorType::Rgba8.into())
        .map_err(|e| format!("Failed to encode cropped PNG: {e}"))?;

    Ok((out, crop_w, crop_h))
}

#[allow(clippy::too_many_arguments)]
fn draw_rect_outline(
    img: &mut RgbaImage,
    rect: RectDto,
    crop_x0: u32,
    crop_y0: u32,
    scale_x: f32,
    scale_y: f32,
    color: Rgba<u8>,
    thickness: u32,
) {
    let w = img.width() as i64;
    let h = img.height() as i64;
    let rx0 = (rect.x * scale_x).round() as i64 - crop_x0 as i64;
    let ry0 = (rect.y * scale_y).round() as i64 - crop_y0 as i64;
    let rx1 = ((rect.x + rect.width) * scale_x).round() as i64 - crop_x0 as i64 - 1;
    let ry1 = ((rect.y + rect.height) * scale_y).round() as i64 - crop_y0 as i64 - 1;

    let t = thickness as i64;
    for dy in 0..t {
        for x in rx0.max(0)..=rx1.min(w - 1) {
            if ry0 + dy >= 0 && ry0 + dy < h {
                img.put_pixel(x as u32, (ry0 + dy) as u32, color);
            }
            if ry1 - dy >= 0 && ry1 - dy < h {
                img.put_pixel(x as u32, (ry1 - dy) as u32, color);
            }
        }
    }
    for dx in 0..t {
        for y in ry0.max(0)..=ry1.min(h - 1) {
            if rx0 + dx >= 0 && rx0 + dx < w {
                img.put_pixel((rx0 + dx) as u32, y as u32, color);
            }
            if rx1 - dx >= 0 && rx1 - dx < w {
                img.put_pixel((rx1 - dx) as u32, y as u32, color);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_el(id: &str, path: &[&str], bounds: RectDto, role: Option<&str>) -> ElementInfo {
        ElementInfo {
            path: path.iter().map(|s| (*s).to_string()).collect(),
            id: id.to_string(),
            role: role.map(ToString::to_string),
            label: None,
            description: None,
            placeholder: None,
            value: None,
            text: None,
            bounds,
            visible: true,
            focused: None,
            disabled: None,
            checked: None,
            indeterminate: None,
            selected: None,
            expanded: None,
        }
    }

    #[test]
    fn build_layout_tree_and_audit_detect_overlaps_and_tiny_targets() {
        let snap = UiSnapshot {
            window: WindowInfo {
                window_id: 1,
                index: 0,
                width: 800.0,
                height: 600.0,
                origin_x: 0.0,
                origin_y: 0.0,
                is_active: true,
            },
            elements: vec![
                mk_el("root", &["root"], RectDto::new(0.0, 0.0, 800.0, 600.0), None),
                mk_el("btn-a", &["root", "a"], RectDto::new(10.0, 10.0, 80.0, 28.0), Some("button")),
                mk_el("btn-b", &["root", "b"], RectDto::new(80.0, 10.0, 80.0, 28.0), Some("button")),
                mk_el("tiny-btn", &["root", "c"], RectDto::new(200.0, 10.0, 12.0, 12.0), Some("button")),
            ],
            texts: vec![],
            timestamp_ms: 0,
        };

        let tree = build_layout_tree(&snap);
        assert_eq!(tree.len(), 1);
        assert_eq!(tree[0].children.len(), 3);
        assert_eq!(
            tree[0].children[0].insets_from_parent,
            Some(InsetsDto {
                top: 10.0,
                right: 710.0,
                bottom: 562.0,
                left: 10.0,
            })
        );

        let report = audit_snapshot(&snap);
        assert_eq!(report.overlap_count, 1);
        assert_eq!(report.tiny_target_count, 1);
        assert_eq!(report.missing_label_count, 3);
        assert!(report.issues.iter().any(|i| i.kind == "sibling_overlap"));
        assert!(report.issues.iter().any(|i| i.kind == "tiny_hit_target"));
        assert!(report
            .issues
            .iter()
            .any(|i| i.kind == "missing_accessible_label"));
    }

    #[test]
    fn audit_contrast_flags_low_contrast_text() {
        let mut img = RgbaImage::from_pixel(100, 40, Rgba([60, 60, 60, 255]));
        for x in 10..60 {
            for y in 12..18 {
                img.put_pixel(x, y, Rgba([95, 95, 95, 255]));
            }
        }
        let mut png = Vec::new();
        PngEncoder::new(&mut png)
            .write_image(img.as_raw(), 100, 40, ColorType::Rgba8.into())
            .unwrap();

        let snap = UiSnapshot {
            window: WindowInfo {
                window_id: 1,
                index: 0,
                width: 100.0,
                height: 40.0,
                origin_x: 0.0,
                origin_y: 0.0,
                is_active: true,
            },
            elements: vec![],
            texts: vec![crate::protocol::TextInfo {
                path: vec!["root".into(), "muted-label".into()],
                text: "Muted".into(),
                bounds: RectDto::new(5.0, 5.0, 70.0, 24.0),
                visible: true,
                is_alternative: false,
            }],
            timestamp_ms: 0,
        };

        let issues = audit_contrast_from_png(&png, &snap).unwrap();
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].kind, "low_contrast");
    }

    #[test]
    fn crop_node_screenshot_scales_hidpi_and_draws_border() {
        let img = RgbaImage::from_pixel(200, 100, Rgba([20, 30, 40, 255]));
        let mut png = Vec::new();
        PngEncoder::new(&mut png)
            .write_image(img.as_raw(), 200, 100, ColorType::Rgba8.into())
            .unwrap();

        let win = WindowInfo {
            window_id: 1,
            index: 0,
            width: 100.0,
            height: 50.0,
            origin_x: 0.0,
            origin_y: 0.0,
            is_active: true,
        };
        let (out_png, cw, ch) =
            crop_node_screenshot(&png, &win, RectDto::new(10.0, 10.0, 20.0, 10.0), 5.0, true, &[])
                .unwrap();

        // scale=2.0 -> target=40x20, pad=10px each side -> 60x40
        assert_eq!((cw, ch), (60, 40));
        let decoded = image::load_from_memory_with_format(&out_png, ImageFormat::Png)
            .unwrap()
            .to_rgba8();
        // Annotated border pixel at (10, 10) inside cropped image
        assert_eq!(decoded.get_pixel(10, 10).0, [56, 189, 248, 255]);
    }

    #[test]
    fn build_render_tree_materializes_views_components_elements_sources_and_texts() {
        let snap = UiSnapshot {
            window: WindowInfo {
                window_id: 1,
                index: 0,
                width: 800.0,
                height: 600.0,
                origin_x: 0.0,
                origin_y: 0.0,
                is_active: true,
            },
            elements: vec![mk_el(
                "btn-save",
                &[
                    "view:EntityId(3v1)",
                    "gpui_component::button::Button",
                    "btn-save",
                ],
                RectDto::new(20.0, 40.0, 90.0, 28.0),
                Some("button"),
            )],
            texts: vec![crate::protocol::TextInfo {
                path: vec![
                    "view:EntityId(3v1)".into(),
                    "gpui_component::button::Button".into(),
                    "btn-save".into(),
                    "CodeLocation(Location { file: \"crates/tul-demo/src/main.rs\", line: 42, column: 8 })".into(),
                ],
                text: "Save".into(),
                bounds: RectDto::new(30.0, 46.0, 40.0, 16.0),
                visible: true,
                is_alternative: false,
            }],
            timestamp_ms: 0,
        };

        let tree = build_render_tree(&snap);
        assert_eq!(tree.len(), 1);
        assert_eq!(tree[0].kind, RenderNodeKind::View);
        assert_eq!(tree[0].bounds, Some(RectDto::new(20.0, 40.0, 90.0, 28.0)));
        assert_eq!(tree[0].children[0].kind, RenderNodeKind::Component);
        assert_eq!(tree[0].children[0].label, "Button");
        let btn = &tree[0].children[0].children[0];
        assert_eq!(btn.kind, RenderNodeKind::Element);
        assert_eq!(btn.label, "#btn-save");
        assert_eq!(btn.children[0].kind, RenderNodeKind::Source);
        assert_eq!(btn.children[0].label, "main.rs:42");
        assert_eq!(btn.children[0].children[0].kind, RenderNodeKind::Text);
    }
}

