use std::f32::consts::FRAC_PI_4;
use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::{Context, Hsla};
use serde::{Deserialize, Serialize};

use super::color::RgbaColor;
use super::tool::{DrawCommand, ToolKind, ToolSettings};
use super::{MAX_ZOOM, MIN_ZOOM, ZOOM_STEPS};

const MAX_HISTORY_ENTRIES: usize = 100;
const FREEHAND_MIN_DIST_SQ: f32 = 1.5 * 1.5;

fn default_layer_opacity() -> f32 {
    1.0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryKey {
    None,
    LayerOpacity(usize),
    Background,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryKind {
    Stroke,
    Shape,
    Fill,
    Layer,
    Paper,
    Document,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PaintLayer {
    pub id: usize,
    pub name: String,
    pub visible: bool,
    #[serde(default = "default_layer_opacity")]
    pub opacity: f32,
    pub commands: Arc<Vec<DrawCommand>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProjectSnapshot {
    pub canvas_width: f32,
    pub canvas_height: f32,
    pub background: RgbaColor,
    pub layers: Vec<PaintLayer>,
    pub active_layer_idx: usize,
    pub next_layer_id: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HistoryEntry {
    pub id: u64,
    pub label: String,
    pub kind: HistoryKind,
    pub key: HistoryKey,
    pub snapshot: ProjectSnapshot,
}

pub struct PaintDocument {
    pub title: String,
    pub file_path: Option<PathBuf>,
    pub canvas_width: f32,
    pub canvas_height: f32,
    pub background: RgbaColor,
    pub layers: Vec<PaintLayer>,
    pub active_layer_idx: usize,
    pub next_layer_id: usize,
    pub draft: Option<DrawCommand>,
    pub show_grid: bool,
    pub zoom: f32,
    pub pan: (f32, f32),
    pub needs_auto_fit: bool,
    pub history: Vec<HistoryEntry>,
    pub history_cursor: usize,
    next_history_id: u64,
    pub saved_history_id: Option<u64>,
}

impl Default for PaintDocument {
    fn default() -> Self {
        Self::new_with_size("Untitled 1", 960.0, 640.0)
    }
}

impl PaintDocument {
    pub fn new_with_size(title: impl Into<String>, width: f32, height: f32) -> Self {
        Self::new_with_options(title, width, height, RgbaColor::WHITE)
    }

    pub fn new_with_options(
        title: impl Into<String>,
        width: f32,
        height: f32,
        background: RgbaColor,
    ) -> Self {
        let w = width.max(64.0);
        let h = height.max(64.0);
        let initial_layers = vec![PaintLayer {
            id: 1,
            name: "Layer 1".into(),
            visible: true,
            opacity: 1.0,
            commands: Arc::new(Vec::new()),
        }];
        let initial_snap = ProjectSnapshot {
            canvas_width: w,
            canvas_height: h,
            background,
            layers: initial_layers.clone(),
            active_layer_idx: 0,
            next_layer_id: 2,
        };
        Self {
            title: title.into(),
            file_path: None,
            canvas_width: w,
            canvas_height: h,
            background,
            layers: initial_layers,
            active_layer_idx: 0,
            next_layer_id: 2,
            draft: None,
            show_grid: false,
            zoom: 1.0,
            pan: (0.0, 0.0),
            needs_auto_fit: true,
            history: vec![HistoryEntry {
                id: 1,
                label: format!("New Canvas ({:.0} × {:.0})", w, h),
                kind: HistoryKind::Document,
                key: HistoryKey::None,
                snapshot: initial_snap,
            }],
            history_cursor: 0,
            next_history_id: 2,
            saved_history_id: Some(1),
        }
    }

    pub fn from_project_json(raw: &str, path: PathBuf) -> serde_json::Result<Self> {
        let snap: ProjectSnapshot = serde_json::from_str(raw)?;
        let title = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Project.json")
            .to_string();
        let mut doc = Self::new_with_size(title.clone(), snap.canvas_width, snap.canvas_height);
        doc.file_path = Some(path);
        doc.apply_snapshot(snap);
        doc.history = vec![HistoryEntry {
            id: 1,
            label: format!("Opened {}", title),
            kind: HistoryKind::Document,
            key: HistoryKey::None,
            snapshot: doc.snapshot(),
        }];
        doc.history_cursor = 0;
        doc.next_history_id = 2;
        doc.saved_history_id = Some(1);
        doc.needs_auto_fit = true;
        Ok(doc)
    }

    pub fn suggested_stem(&self) -> String {
        if let Some(stem) = self
            .file_path
            .as_ref()
            .and_then(|p| p.file_stem())
            .and_then(|s| s.to_str())
            && !stem.is_empty()
        {
            return stem.to_string();
        }
        let stem: String = self
            .title
            .trim()
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                    c.to_ascii_lowercase()
                } else {
                    '_'
                }
            })
            .collect();
        if stem.is_empty() {
            "untitled".to_string()
        } else {
            stem
        }
    }

    pub fn snapshot(&self) -> ProjectSnapshot {
        ProjectSnapshot {
            canvas_width: self.canvas_width,
            canvas_height: self.canvas_height,
            background: self.background,
            layers: self.layers.clone(),
            active_layer_idx: self.active_layer_idx,
            next_layer_id: self.next_layer_id,
        }
    }

    fn apply_snapshot(&mut self, snap: ProjectSnapshot) {
        self.canvas_width = snap.canvas_width.max(64.0);
        self.canvas_height = snap.canvas_height.max(64.0);
        self.background = snap.background;
        self.layers = if snap.layers.is_empty() {
            vec![PaintLayer {
                id: 1,
                name: "Layer 1".into(),
                visible: true,
                opacity: 1.0,
                commands: Arc::new(Vec::new()),
            }]
        } else {
            snap.layers
        };
        for layer in &mut self.layers {
            layer.opacity = layer.opacity.clamp(0.1, 1.0);
        }
        self.active_layer_idx = snap.active_layer_idx.min(self.layers.len() - 1);
        self.next_layer_id = snap.next_layer_id.max(self.layers.len() + 1);
        self.draft = None;
    }

    pub fn is_dirty(&self) -> bool {
        self.history
            .get(self.history_cursor)
            .is_some_and(|e| Some(e.id) != self.saved_history_id)
    }

    pub fn mark_saved(&mut self) {
        self.saved_history_id = self.history.get(self.history_cursor).map(|e| e.id);
    }

    pub fn record_history_with(
        &mut self,
        label: impl Into<String>,
        kind: HistoryKind,
        key: HistoryKey,
    ) {
        let label = label.into();
        if key != HistoryKey::None
            && self.history_cursor + 1 == self.history.len()
            && self
                .history
                .last()
                .is_some_and(|e| e.key == key && Some(e.id) != self.saved_history_id)
        {
            let snap = self.snapshot();
            if let Some(last) = self.history.last_mut() {
                last.label = label;
                last.kind = kind;
                last.snapshot = snap;
            }
            return;
        }

        if self.history_cursor + 1 < self.history.len() {
            self.history.truncate(self.history_cursor + 1);
        }
        let id = self.next_history_id;
        self.next_history_id += 1;
        self.history.push(HistoryEntry {
            id,
            label,
            kind,
            key,
            snapshot: self.snapshot(),
        });
        if self.history.len() > MAX_HISTORY_ENTRIES {
            let drain = self.history.len() - MAX_HISTORY_ENTRIES;
            self.history.drain(..drain);
        }
        self.history_cursor = self.history.len().saturating_sub(1);
    }

    pub fn has_draft(&self) -> bool {
        self.draft.is_some()
    }

    pub fn can_undo(&self) -> bool {
        self.history_cursor > 0
    }

    pub fn can_redo(&self) -> bool {
        self.history_cursor + 1 < self.history.len()
    }

    #[cfg(test)]
    pub fn redo_len(&self) -> usize {
        self.history.len().saturating_sub(self.history_cursor + 1)
    }

    pub fn active_layer(&self) -> Option<&PaintLayer> {
        self.layers.get(self.active_layer_idx)
    }

    fn active_layer_visible(&self) -> bool {
        self.active_layer().is_some_and(|l| l.visible)
    }

    /// Starts a drawing operation using `tools`. Returns `Some(color)` when `ToolKind::Eyedropper` samples.
    pub fn begin_stroke(&mut self, pt: (f32, f32), tools: &ToolSettings) -> Option<Hsla> {
        let pt = self.clamp_point(pt);
        if tools.tool == ToolKind::Eyedropper {
            let sampled = self.sample_color_at(pt);
            self.draft = None;
            return Some(sampled);
        }
        if !self.active_layer_visible() {
            return None;
        }
        let color = RgbaColor::from(tools.primary_color);
        let width = tools.effective_width();
        let opacity = if tools.tool == ToolKind::Eraser {
            1.0
        } else {
            tools.opacity
        };

        match tools.tool {
            ToolKind::Eyedropper => unreachable!(),
            ToolKind::FillBucket => {
                if let Some(layer) = self.layers.get_mut(self.active_layer_idx) {
                    Arc::make_mut(&mut layer.commands)
                        .push(DrawCommand::FillCanvas { color, opacity });
                }
                self.record_history_with("Fill layer", HistoryKind::Fill, HistoryKey::None);
                self.draft = None;
            }
            ToolKind::Brush | ToolKind::Pencil | ToolKind::Eraser => {
                self.draft = Some(DrawCommand::Freehand {
                    points: vec![pt],
                    color,
                    width,
                    opacity,
                    is_eraser: tools.tool == ToolKind::Eraser,
                });
            }
            ToolKind::Line => {
                self.draft = Some(DrawCommand::Line {
                    start: pt,
                    end: pt,
                    color,
                    width,
                    opacity,
                });
            }
            ToolKind::Rect => {
                self.draft = Some(DrawCommand::Rect {
                    start: pt,
                    end: pt,
                    color,
                    width,
                    opacity,
                    filled: tools.filled_shapes,
                });
            }
            ToolKind::Ellipse => {
                self.draft = Some(DrawCommand::Ellipse {
                    start: pt,
                    end: pt,
                    color,
                    width,
                    opacity,
                    filled: tools.filled_shapes,
                });
            }
        }
        None
    }

    pub fn update_stroke(&mut self, pt: (f32, f32), constrain: bool) {
        let pt = self.clamp_point(pt);
        let canvas_w = self.canvas_width;
        let canvas_h = self.canvas_height;
        let Some(draft) = self.draft.as_mut() else {
            return;
        };
        match draft {
            DrawCommand::Freehand { points, .. } => {
                if let Some(&(lx, ly)) = points.last() {
                    let dx = pt.0 - lx;
                    let dy = pt.1 - ly;
                    if dx * dx + dy * dy >= FREEHAND_MIN_DIST_SQ {
                        points.push(pt);
                    }
                } else {
                    points.push(pt);
                }
            }
            DrawCommand::Line { start, end, .. } => {
                if constrain {
                    let dx = pt.0 - start.0;
                    let dy = pt.1 - start.1;
                    let len = dx.hypot(dy);
                    if len > 0.5 {
                        let angle = (dy.atan2(dx) / FRAC_PI_4).round() * FRAC_PI_4;
                        let snapped = (start.0 + len * angle.cos(), start.1 + len * angle.sin());
                        *end = (snapped.0.clamp(0.0, canvas_w), snapped.1.clamp(0.0, canvas_h));
                    } else {
                        *end = pt;
                    }
                } else {
                    *end = pt;
                }
            }
            DrawCommand::Rect { start, end, .. } | DrawCommand::Ellipse { start, end, .. } => {
                if constrain {
                    let dx = pt.0 - start.0;
                    let dy = pt.1 - start.1;
                    let side = dx.abs().max(dy.abs());
                    let sx = if dx < 0.0 { -1.0 } else { 1.0 };
                    let sy = if dy < 0.0 { -1.0 } else { 1.0 };
                    let snapped = (start.0 + side * sx, start.1 + side * sy);
                    *end = (snapped.0.clamp(0.0, canvas_w), snapped.1.clamp(0.0, canvas_h));
                } else {
                    *end = pt;
                }
            }
            DrawCommand::FillCanvas { .. } => {}
        }
    }

    pub fn finish_stroke(&mut self) {
        let Some(cmd) = self.draft.take() else {
            return;
        };
        if !self.active_layer_visible() {
            return;
        }
        let action_label = cmd.action_name();
        let kind = cmd.history_kind();
        if let Some(layer) = self.layers.get_mut(self.active_layer_idx) {
            Arc::make_mut(&mut layer.commands).push(cmd);
        }
        self.record_history_with(action_label, kind, HistoryKey::None);
    }

    pub fn undo(&mut self) -> bool {
        if self.history_cursor == 0 {
            return false;
        }
        self.jump_to_history(self.history_cursor - 1)
    }

    pub fn redo(&mut self) -> bool {
        if self.history_cursor + 1 >= self.history.len() {
            return false;
        }
        self.jump_to_history(self.history_cursor + 1)
    }

    pub fn jump_to_history(&mut self, target_idx: usize) -> bool {
        let Some(entry) = self.history.get(target_idx) else {
            return false;
        };
        if target_idx == self.history_cursor {
            return false;
        }
        let snap = entry.snapshot.clone();
        self.history_cursor = target_idx;
        self.apply_snapshot(snap);
        true
    }

    pub fn add_layer(&mut self) -> usize {
        let id = self.next_layer_id;
        self.next_layer_id += 1;
        let name = format!("Layer {}", id);
        self.layers.push(PaintLayer {
            id,
            name: name.clone(),
            visible: true,
            opacity: 1.0,
            commands: Arc::new(Vec::new()),
        });
        self.active_layer_idx = self.layers.len() - 1;
        self.record_history_with(format!("Add {}", name), HistoryKind::Layer, HistoryKey::None);
        self.active_layer_idx
    }

    pub fn duplicate_layer(&mut self, idx: usize) -> Option<usize> {
        let src = self.layers.get(idx)?.clone();
        let id = self.next_layer_id;
        self.next_layer_id += 1;
        let insert_idx = idx + 1;
        self.layers.insert(
            insert_idx,
            PaintLayer {
                id,
                name: format!("{} Copy", src.name),
                visible: src.visible,
                opacity: src.opacity,
                commands: src.commands,
            },
        );
        self.active_layer_idx = insert_idx;
        self.record_history_with(
            format!("Duplicate {}", src.name),
            HistoryKind::Layer,
            HistoryKey::None,
        );
        Some(insert_idx)
    }

    pub fn rename_layer(&mut self, idx: usize, name: String) -> bool {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return false;
        }
        let Some(layer) = self.layers.get_mut(idx) else {
            return false;
        };
        if layer.name == trimmed {
            return false;
        }
        layer.name = trimmed.to_string();
        let label = format!("Rename {}", trimmed);
        self.record_history_with(label, HistoryKind::Layer, HistoryKey::None);
        true
    }

    pub fn set_layer_opacity(&mut self, idx: usize, opacity: f32) {
        let clamped = opacity.clamp(0.1, 1.0);
        let Some(layer) = self.layers.get_mut(idx) else {
            return;
        };
        if (layer.opacity - clamped).abs() < 0.005 {
            return;
        }
        layer.opacity = clamped;
        let layer_id = layer.id;
        let name = layer.name.clone();
        self.record_history_with(
            format!("Opacity {} ({:.0}%)", name, clamped * 100.0),
            HistoryKind::Layer,
            HistoryKey::LayerOpacity(layer_id),
        );
    }

    pub fn delete_layer(&mut self, idx: usize) -> bool {
        if self.layers.len() <= 1 || idx >= self.layers.len() {
            return false;
        }
        let removed = self.layers.remove(idx);
        if self.active_layer_idx >= self.layers.len() {
            self.active_layer_idx = self.layers.len() - 1;
        } else if idx < self.active_layer_idx {
            self.active_layer_idx = self.active_layer_idx.saturating_sub(1);
        }
        self.record_history_with(
            format!("Delete {}", removed.name),
            HistoryKind::Layer,
            HistoryKey::None,
        );
        true
    }

    pub fn select_layer(&mut self, idx: usize) {
        if idx < self.layers.len() {
            self.active_layer_idx = idx;
        }
    }

    pub fn toggle_layer_visibility(&mut self, idx: usize) {
        if idx < self.layers.len() {
            let layer = &mut self.layers[idx];
            layer.visible = !layer.visible;
            let state = if layer.visible { "Show" } else { "Hide" };
            let name = layer.name.clone();
            self.record_history_with(
                format!("{} {}", state, name),
                HistoryKind::Layer,
                HistoryKey::None,
            );
        }
    }

    pub fn move_layer_up(&mut self, idx: usize) -> bool {
        if idx + 1 >= self.layers.len() {
            return false;
        }
        self.layers.swap(idx, idx + 1);
        if self.active_layer_idx == idx {
            self.active_layer_idx = idx + 1;
        } else if self.active_layer_idx == idx + 1 {
            self.active_layer_idx = idx;
        }
        self.record_history_with("Reorder layer up", HistoryKind::Layer, HistoryKey::None);
        true
    }

    pub fn move_layer_down(&mut self, idx: usize) -> bool {
        if idx == 0 || idx >= self.layers.len() {
            return false;
        }
        self.layers.swap(idx, idx - 1);
        if self.active_layer_idx == idx {
            self.active_layer_idx = idx - 1;
        } else if self.active_layer_idx == idx - 1 {
            self.active_layer_idx = idx;
        }
        self.record_history_with("Reorder layer down", HistoryKind::Layer, HistoryKey::None);
        true
    }

    pub fn clear_active_layer(&mut self) {
        let Some(layer) = self.layers.get(self.active_layer_idx) else {
            return;
        };
        if layer.commands.is_empty() {
            return;
        }
        let name = self.layers[self.active_layer_idx].name.clone();
        Arc::make_mut(&mut self.layers[self.active_layer_idx].commands).clear();
        self.draft = None;
        self.record_history_with(format!("Clear {}", name), HistoryKind::Layer, HistoryKey::None);
    }

    pub fn set_background(&mut self, bg: RgbaColor) {
        if self.background == bg {
            return;
        }
        self.background = bg;
        self.record_history_with(
            format!("Paper {}", bg.to_hex()),
            HistoryKind::Paper,
            HistoryKey::Background,
        );
    }

    pub fn fit_to_viewport(&mut self, vp_w: f32, vp_h: f32) {
        let avail_w = (vp_w - 64.0).max(64.0);
        let avail_h = (vp_h - 64.0).max(64.0);
        let fit_zoom = (avail_w / self.canvas_width)
            .min(avail_h / self.canvas_height)
            .clamp(MIN_ZOOM, MAX_ZOOM);
        self.zoom = fit_zoom;
        self.pan = (0.0, 0.0);
        self.needs_auto_fit = false;
    }

    pub fn set_zoom(&mut self, zoom: f32) {
        self.zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        self.needs_auto_fit = false;
    }

    pub fn zoom_step(&self, dir: i32) -> f32 {
        if dir > 0 {
            ZOOM_STEPS
                .iter()
                .copied()
                .find(|&z| z > self.zoom + 0.005)
                .unwrap_or(MAX_ZOOM)
        } else if dir < 0 {
            ZOOM_STEPS
                .iter()
                .rev()
                .copied()
                .find(|&z| z < self.zoom - 0.005)
                .unwrap_or(MIN_ZOOM)
        } else {
            self.zoom
        }
    }

    pub fn zoom_at(&mut self, new_zoom: f32, anchor_vp: (f32, f32), viewport_size: (f32, f32)) {
        let old_z = self.zoom.max(MIN_ZOOM);
        let new_z = new_zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        let (vp_w, vp_h) = viewport_size;
        if vp_w > 1.0 && vp_h > 1.0 {
            let old_left = (vp_w - self.canvas_width * old_z) * 0.5 + self.pan.0;
            let old_top = (vp_h - self.canvas_height * old_z) * 0.5 + self.pan.1;
            let cx = (anchor_vp.0 - old_left) / old_z;
            let cy = (anchor_vp.1 - old_top) / old_z;
            let new_base_left = (vp_w - self.canvas_width * new_z) * 0.5;
            let new_base_top = (vp_h - self.canvas_height * new_z) * 0.5;
            self.pan = (
                anchor_vp.0 - cx * new_z - new_base_left,
                anchor_vp.1 - cy * new_z - new_base_top,
            );
        }
        self.zoom = new_z;
        self.needs_auto_fit = false;
        self.clamp_pan(viewport_size);
    }

    pub fn clamp_pan(&mut self, viewport_size: (f32, f32)) {
        let (vp_w, vp_h) = viewport_size;
        if vp_w <= 1.0 || vp_h <= 1.0 {
            return;
        }
        let z = self.zoom.max(MIN_ZOOM);
        let art_w = self.canvas_width * z;
        let art_h = self.canvas_height * z;
        let min_vis_x = 48.0_f32.min(art_w).min(vp_w * 0.5);
        let min_vis_y = 48.0_f32.min(art_h).min(vp_h * 0.5);
        let base_left = (vp_w - art_w) * 0.5;
        let base_top = (vp_h - art_h) * 0.5;
        let min_pan_x = (min_vis_x - art_w) - base_left;
        let max_pan_x = (vp_w - min_vis_x) - base_left;
        let min_pan_y = (min_vis_y - art_h) - base_top;
        let max_pan_y = (vp_h - min_vis_y) - base_top;
        self.pan = (
            self.pan.0.clamp(min_pan_x, max_pan_x),
            self.pan.1.clamp(min_pan_y, max_pan_y),
        );
    }

    pub fn sample_color_at(&self, pt: (f32, f32)) -> Hsla {
        let bg = self.background.to_hsla();
        for layer in self.layers.iter().rev() {
            if !layer.visible {
                continue;
            }
            for cmd in layer.commands.iter().rev() {
                if let Some(sampled) = command_hit_color(cmd, pt, bg) {
                    return sampled;
                }
            }
        }
        bg
    }

    pub fn to_project_json(&self) -> serde_json::Result<String> {
        serde_json::to_string_pretty(&self.snapshot())
    }

    pub fn undo_and_notify(&mut self, cx: &mut Context<Self>) -> bool {
        let changed = self.undo();
        if changed {
            cx.notify();
        }
        changed
    }

    pub fn redo_and_notify(&mut self, cx: &mut Context<Self>) -> bool {
        let changed = self.redo();
        if changed {
            cx.notify();
        }
        changed
    }

    fn clamp_point(&self, pt: (f32, f32)) -> (f32, f32) {
        (
            pt.0.clamp(0.0, self.canvas_width),
            pt.1.clamp(0.0, self.canvas_height),
        )
    }
}

fn dist_to_segment_sq(pt: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let abx = b.0 - a.0;
    let aby = b.1 - a.1;
    let len_sq = abx * abx + aby * aby;
    if len_sq <= f32::EPSILON {
        let dx = pt.0 - a.0;
        let dy = pt.1 - a.1;
        return dx * dx + dy * dy;
    }
    let t = (((pt.0 - a.0) * abx + (pt.1 - a.1) * aby) / len_sq).clamp(0.0, 1.0);
    let proj_x = a.0 + t * abx;
    let proj_y = a.1 + t * aby;
    let dx = pt.0 - proj_x;
    let dy = pt.1 - proj_y;
    dx * dx + dy * dy
}

fn command_hit_color(cmd: &DrawCommand, pt: (f32, f32), bg: Hsla) -> Option<Hsla> {
    match cmd {
        DrawCommand::FillCanvas { color, opacity } => Some(color.with_alpha(*opacity)),
        DrawCommand::Freehand {
            points,
            color,
            width,
            opacity,
            is_eraser,
        } => {
            if points.is_empty() {
                return None;
            }
            let tol = width * 0.5 + 2.0;
            let tol_sq = tol * tol;
            let hit = if points.len() == 1 {
                dist_to_segment_sq(pt, points[0], points[0]) <= tol_sq
            } else {
                points
                    .windows(2)
                    .any(|seg| dist_to_segment_sq(pt, seg[0], seg[1]) <= tol_sq)
            };
            hit.then(|| if *is_eraser { bg } else { color.with_alpha(*opacity) })
        }
        DrawCommand::Line {
            start,
            end,
            color,
            width,
            opacity,
        } => {
            let tol = width * 0.5 + 2.0;
            (dist_to_segment_sq(pt, *start, *end) <= tol * tol).then(|| color.with_alpha(*opacity))
        }
        DrawCommand::Rect {
            start,
            end,
            color,
            width,
            opacity,
            filled,
        } => {
            let x0 = start.0.min(end.0);
            let y0 = start.1.min(end.1);
            let x1 = start.0.max(end.0);
            let y1 = start.1.max(end.1);
            let tol = width * 0.5 + 2.0;
            let inside = pt.0 >= x0 && pt.0 <= x1 && pt.1 >= y0 && pt.1 <= y1;
            let on_edge = pt.0 >= x0 - tol
                && pt.0 <= x1 + tol
                && pt.1 >= y0 - tol
                && pt.1 <= y1 + tol
                && (pt.0 <= x0 + tol || pt.0 >= x1 - tol || pt.1 <= y0 + tol || pt.1 >= y1 - tol);
            let hit = if *filled { inside } else { on_edge };
            hit.then(|| color.with_alpha(*opacity))
        }
        DrawCommand::Ellipse {
            start,
            end,
            color,
            width,
            opacity,
            filled,
        } => {
            let x0 = start.0.min(end.0);
            let y0 = start.1.min(end.1);
            let x1 = start.0.max(end.0);
            let y1 = start.1.max(end.1);
            let rx = (x1 - x0) * 0.5;
            let ry = (y1 - y0) * 0.5;
            if rx < 0.5 || ry < 0.5 {
                return None;
            }
            let cx = x0 + rx;
            let cy = y0 + ry;
            let nx = (pt.0 - cx) / rx;
            let ny = (pt.1 - cy) / ry;
            let norm_dist = nx.hypot(ny);
            let hit = if *filled {
                norm_dist <= 1.0
            } else {
                let avg_r = (rx + ry) * 0.5;
                let band = (width * 0.5 + 2.0) / avg_r.max(1.0);
                (norm_dist - 1.0).abs() <= band
            };
            hit.then(|| color.with_alpha(*opacity))
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use gpui_kit::rgb;

    use super::super::color::push_recent_color_to_deque;
    use super::*;

    #[test]
    fn default_document_starts_with_one_visible_layer_and_initial_history() {
        let doc = PaintDocument::default();
        assert_eq!(doc.title, "Untitled 1");
        assert!(doc.file_path.is_none());
        assert_eq!(doc.layers.len(), 1);
        assert_eq!(doc.layers[0].name, "Layer 1");
        assert!(doc.layers[0].visible);
        assert_eq!(doc.layers[0].opacity, 1.0);
        assert_eq!(doc.history.len(), 1);
        assert_eq!(doc.history_cursor, 0);
        assert!(!doc.can_undo());
        assert!(!doc.can_redo());
    }

    #[test]
    fn freehand_stroke_deduplicates_close_points_and_commits() {
        let mut doc = PaintDocument::default();
        let tools = ToolSettings::default();
        doc.begin_stroke((10.0, 10.0), &tools);
        doc.update_stroke((10.5, 10.5), false); // < 1.5px distance -> skipped
        doc.update_stroke((20.0, 20.0), false);
        assert!(doc.has_draft());
        doc.finish_stroke();
        assert!(!doc.has_draft());
        assert_eq!(doc.layers[0].commands.len(), 1);
        match &doc.layers[0].commands[0] {
            DrawCommand::Freehand { points, .. } => {
                assert_eq!(points, &vec![(10.0, 10.0), (20.0, 20.0)]);
            }
            other => panic!("unexpected command: {:?}", other),
        }
    }

    #[test]
    fn unified_history_supports_undo_redo_jump_and_truncates_future() {
        let mut doc = PaintDocument::default();
        let mut tools = ToolSettings {
            tool: ToolKind::Line,
            ..Default::default()
        };
        doc.begin_stroke((0.0, 0.0), &tools);
        doc.update_stroke((50.0, 50.0), false);
        doc.finish_stroke();

        tools.tool = ToolKind::Rect;
        doc.begin_stroke((10.0, 10.0), &tools);
        doc.update_stroke((40.0, 40.0), false);
        doc.finish_stroke();

        assert_eq!(doc.history.len(), 3);
        assert_eq!(doc.history_cursor, 2);
        assert!(doc.can_undo());

        assert!(doc.jump_to_history(0));
        assert_eq!(doc.layers[0].commands.len(), 0);
        assert!(doc.can_redo());
        assert_eq!(doc.redo_len(), 2);

        assert!(doc.redo());
        assert_eq!(doc.layers[0].commands.len(), 1);
        assert_eq!(doc.history_cursor, 1);

        tools.tool = ToolKind::FillBucket;
        doc.begin_stroke((10.0, 10.0), &tools);
        assert!(!doc.can_redo());
        assert_eq!(doc.history.len(), 3);
    }

    #[test]
    fn shift_constrain_snaps_lines_and_squares_rects() {
        let mut doc = PaintDocument::default();
        let mut tools = ToolSettings {
            tool: ToolKind::Rect,
            ..Default::default()
        };
        doc.begin_stroke((20.0, 20.0), &tools);
        doc.update_stroke((80.0, 50.0), true);
        match doc.draft {
            Some(DrawCommand::Rect { start, end, .. }) => {
                assert_eq!(start, (20.0, 20.0));
                assert_eq!(end, (80.0, 80.0));
            }
            ref other => panic!("unexpected draft: {:?}", other),
        }

        tools.tool = ToolKind::Line;
        doc.begin_stroke((100.0, 100.0), &tools);
        doc.update_stroke((150.0, 108.0), true);
        match doc.draft {
            Some(DrawCommand::Line { end, .. }) => {
                assert!((end.1 - 100.0).abs() < 0.01);
            }
            ref other => panic!("unexpected draft: {:?}", other),
        }
    }

    #[test]
    fn eyedropper_samples_hit_shape_and_falls_back_to_background() {
        let mut doc = PaintDocument::default();
        let mut tools = ToolSettings {
            tool: ToolKind::Rect,
            filled_shapes: true,
            primary_color: rgb(0x22c55e).into(),
            ..Default::default()
        };
        doc.begin_stroke((100.0, 100.0), &tools);
        doc.update_stroke((200.0, 200.0), false);
        doc.finish_stroke();

        tools.primary_color = rgb(0x000000).into();
        tools.tool = ToolKind::Eyedropper;
        let hit = doc.begin_stroke((150.0, 150.0), &tools).expect("sampled");
        assert_eq!(RgbaColor::from(hit).to_hex(), "#22C55E");

        let miss = doc.begin_stroke((10.0, 10.0), &tools).expect("sampled");
        assert_eq!(RgbaColor::from(miss).to_hex(), "#FFFFFF");
    }

    #[test]
    fn layer_operations_tool_swap_and_from_project_json_work() {
        let mut doc = PaintDocument::new_with_size("Poster", 1080.0, 1080.0);
        assert!(!doc.delete_layer(0));

        let second = doc.add_layer();
        assert_eq!(second, 1);
        assert!(doc.rename_layer(1, "Sketch".into()));
        doc.set_layer_opacity(1, 0.5);
        assert!((doc.layers[1].opacity - 0.5).abs() < 0.001);

        let dup = doc.duplicate_layer(1).expect("duplicate succeeds");
        assert_eq!(dup, 2);
        assert_eq!(doc.layers[2].name, "Sketch Copy");

        let mut tools = ToolSettings::default();
        tools.swap_colors();
        assert_eq!(RgbaColor::from(tools.primary_color).to_hex(), "#FFFFFF");
        tools.step_brush_size(4.0);
        assert_eq!(tools.brush_size, 10.0);

        doc.fit_to_viewport(600.0, 400.0);
        assert!(!doc.needs_auto_fit);
        assert!(doc.zoom > 0.25 && doc.zoom < 1.0);

        let json = doc.to_project_json().expect("serialize");
        let loaded =
            PaintDocument::from_project_json(&json, PathBuf::from("/tmp/artwork.json")).unwrap();
        assert_eq!(loaded.title, "artwork.json");
        assert_eq!(loaded.suggested_stem(), "artwork");
        assert_eq!(loaded.layers.len(), 3);
    }

    #[test]
    fn zoom_ladder_steps_up_and_down_and_clamps() {
        let mut doc = PaintDocument::default();
        assert!((doc.zoom - 1.0).abs() < 1e-4);
        assert!((doc.zoom_step(1) - 1.5).abs() < 1e-4);
        assert!((doc.zoom_step(-1) - 0.667).abs() < 1e-4);

        doc.set_zoom(100.0);
        assert!((doc.zoom - MAX_ZOOM).abs() < 1e-4);
        assert!((doc.zoom_step(1) - MAX_ZOOM).abs() < 1e-4);

        doc.set_zoom(0.01);
        assert!((doc.zoom - MIN_ZOOM).abs() < 1e-4);
        assert!((doc.zoom_step(-1) - MIN_ZOOM).abs() < 1e-4);
    }

    #[test]
    fn zoom_at_keeps_anchor_point_fixed() {
        let mut doc = PaintDocument::new_with_size("Test", 800.0, 600.0);
        let vp = (1000.0, 800.0);
        let anchor = (350.0, 275.0);
        let old_left = (vp.0 - doc.canvas_width * doc.zoom) * 0.5 + doc.pan.0;
        let old_top = (vp.1 - doc.canvas_height * doc.zoom) * 0.5 + doc.pan.1;
        let canvas_pt_before = ((anchor.0 - old_left) / doc.zoom, (anchor.1 - old_top) / doc.zoom);

        doc.zoom_at(2.5, anchor, vp);

        let new_left = (vp.0 - doc.canvas_width * doc.zoom) * 0.5 + doc.pan.0;
        let new_top = (vp.1 - doc.canvas_height * doc.zoom) * 0.5 + doc.pan.1;
        let canvas_pt_after = ((anchor.0 - new_left) / doc.zoom, (anchor.1 - new_top) / doc.zoom);

        assert!((canvas_pt_before.0 - canvas_pt_after.0).abs() < 1e-3);
        assert!((canvas_pt_before.1 - canvas_pt_after.1).abs() < 1e-3);
    }

    #[test]
    fn coalesced_history_merges_consecutive_opacity_changes() {
        let mut doc = PaintDocument::default();
        assert_eq!(doc.history.len(), 1);
        doc.set_layer_opacity(0, 0.8);
        doc.set_layer_opacity(0, 0.6);
        doc.set_layer_opacity(0, 0.4);
        assert_eq!(doc.history.len(), 2);
        assert!((doc.layers[0].opacity - 0.4).abs() < 1e-4);

        assert!(doc.undo());
        assert!((doc.layers[0].opacity - 1.0).abs() < 1e-4);
    }

    #[test]
    fn dirty_tracking_clears_on_save_and_on_undo_to_saved_point() {
        let mut doc = PaintDocument::default();
        assert!(!doc.is_dirty());

        let tools = ToolSettings {
            tool: ToolKind::Line,
            ..Default::default()
        };
        doc.begin_stroke((0.0, 0.0), &tools);
        doc.update_stroke((20.0, 20.0), false);
        doc.finish_stroke();
        assert!(doc.is_dirty());

        doc.mark_saved();
        assert!(!doc.is_dirty());

        doc.begin_stroke((10.0, 10.0), &tools);
        doc.update_stroke((30.0, 30.0), false);
        doc.finish_stroke();
        assert!(doc.is_dirty());

        assert!(doc.undo());
        assert!(!doc.is_dirty());

        assert!(doc.undo());
        assert!(doc.is_dirty());
    }

    #[test]
    fn layer_commands_are_shared_between_snapshots_until_mutated() {
        let mut doc = PaintDocument::default();
        let tools = ToolSettings {
            tool: ToolKind::Line,
            ..Default::default()
        };
        doc.begin_stroke((0.0, 0.0), &tools);
        doc.update_stroke((10.0, 10.0), false);
        doc.finish_stroke();

        let snap1 = doc.history[1].snapshot.clone();
        assert!(Arc::ptr_eq(&doc.layers[0].commands, &snap1.layers[0].commands));

        doc.begin_stroke((20.0, 20.0), &tools);
        doc.update_stroke((30.0, 30.0), false);
        doc.finish_stroke();

        assert!(!Arc::ptr_eq(&doc.layers[0].commands, &snap1.layers[0].commands));
    }

    #[test]
    fn recent_colors_dedupes_and_caps_at_ten() {
        let mut recent = VecDeque::new();
        for i in 0..15u32 {
            let color: Hsla = rgb(0x101010 + i * 0x050505).into();
            push_recent_color_to_deque(&mut recent, color);
        }
        assert_eq!(recent.len(), 10);

        let dup = *recent.back().unwrap();
        push_recent_color_to_deque(&mut recent, dup);
        assert_eq!(recent.len(), 10);
        assert_eq!(
            RgbaColor::from(recent[0]).to_hex(),
            RgbaColor::from(dup).to_hex()
        );
    }

    #[test]
    fn hex_parsing_accepts_short_and_long_forms_and_rejects_garbage() {
        assert_eq!(RgbaColor::from_hex("#f0a").map(|c| c.to_hex()), Some("#FF00AA".into()));
        assert_eq!(RgbaColor::from_hex("12ab34").map(|c| c.to_hex()), Some("#12AB34".into()));
        assert_eq!(RgbaColor::from_hex("  #FFFFFF ").map(|c| c.to_hex()), Some("#FFFFFF".into()));
        assert!(RgbaColor::from_hex("").is_none());
        assert!(RgbaColor::from_hex("#12345").is_none());
        assert!(RgbaColor::from_hex("#GGGGGG").is_none());
    }
}
