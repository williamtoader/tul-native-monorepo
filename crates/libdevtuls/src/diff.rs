use std::collections::{BTreeMap, HashMap};
use std::io::Cursor;

use image::codecs::png::PngEncoder;
use image::{ColorType, ImageEncoder as _, ImageFormat, Rgba, RgbaImage};
use serde::{Deserialize, Serialize};

use crate::protocol::{ElementInfo, RectDto, UiSnapshot};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScreenshotDiffReport {
    pub width: u32,
    pub height: u32,
    pub baseline_size: (u32, u32),
    pub current_size: (u32, u32),
    pub dimension_mismatch: bool,
    pub total_pixels: u64,
    pub diff_pixels: u64,
    pub diff_ratio: f32,
    pub max_channel_delta: u8,
    #[serde(skip)]
    pub diff_png: Vec<u8>,
}

/// Compare two PNG screenshots pixel-by-pixel and render a crimson diff mask over dimmed baseline pixels.
pub fn diff_screenshots_png(
    baseline_png: &[u8],
    current_png: &[u8],
    channel_threshold: u8,
) -> Result<ScreenshotDiffReport, String> {
    let base_img = image::load_from_memory_with_format(baseline_png, ImageFormat::Png)
        .map_err(|e| format!("Failed to decode baseline PNG: {e}"))?
        .to_rgba8();
    let curr_img = image::load_from_memory_with_format(current_png, ImageFormat::Png)
        .map_err(|e| format!("Failed to decode current PNG: {e}"))?
        .to_rgba8();

    let (bw, bh) = base_img.dimensions();
    let (cw, ch) = curr_img.dimensions();
    let width = bw.max(cw);
    let height = bh.max(ch);
    let dimension_mismatch = bw != cw || bh != ch;

    let mut out = RgbaImage::new(width, height);
    let mut diff_pixels: u64 = 0;
    let mut max_channel_delta: u8 = 0;

    for y in 0..height {
        for x in 0..width {
            let in_base = x < bw && y < bh;
            let in_curr = x < cw && y < ch;
            if in_base && in_curr {
                let bp = base_img.get_pixel(x, y).0;
                let cp = curr_img.get_pixel(x, y).0;
                let delta = bp[0]
                    .abs_diff(cp[0])
                    .max(bp[1].abs_diff(cp[1]))
                    .max(bp[2].abs_diff(cp[2]))
                    .max(bp[3].abs_diff(cp[3]));
                max_channel_delta = max_channel_delta.max(delta);
                if delta > channel_threshold {
                    diff_pixels += 1;
                    out.put_pixel(x, y, Rgba([239, 68, 68, 255]));
                } else {
                    let luma = ((bp[0] as u16 * 30 + bp[1] as u16 * 59 + bp[2] as u16 * 11) / 400)
                        as u8;
                    out.put_pixel(x, y, Rgba([luma, luma, luma, 255]));
                }
            } else {
                diff_pixels += 1;
                max_channel_delta = 255;
                out.put_pixel(x, y, Rgba([239, 68, 68, 255]));
            }
        }
    }

    let total_pixels = u64::from(width) * u64::from(height);
    let diff_ratio = if total_pixels > 0 {
        diff_pixels as f32 / total_pixels as f32
    } else {
        0.0
    };

    let mut diff_png = Vec::new();
    PngEncoder::new(Cursor::new(&mut diff_png))
        .write_image(out.as_raw(), width, height, ColorType::Rgba8.into())
        .map_err(|e| format!("Failed to encode diff PNG: {e}"))?;

    Ok(ScreenshotDiffReport {
        width,
        height,
        baseline_size: (bw, bh),
        current_size: (cw, ch),
        dimension_mismatch,
        total_pixels,
        diff_pixels,
        diff_ratio,
        max_channel_delta,
        diff_png,
    })
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ElementDelta {
    pub key: String,
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before_bounds: Option<RectDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_bounds: Option<RectDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_text: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LayoutDiffReport {
    pub baseline_count: usize,
    pub current_count: usize,
    pub added: Vec<ElementDelta>,
    pub removed: Vec<ElementDelta>,
    pub moved: Vec<ElementDelta>,
    pub text_changed: Vec<ElementDelta>,
    pub has_changes: bool,
}

fn index_snapshot_elements(snap: &UiSnapshot) -> BTreeMap<String, &ElementInfo> {
    let mut counts: HashMap<String, usize> = HashMap::new();
    let mut map = BTreeMap::new();
    for el in &snap.elements {
        let base = if el.path.is_empty() {
            el.id.clone()
        } else {
            el.path.join("/")
        };
        let seq = counts.entry(base.clone()).or_insert(0);
        let key = if *seq == 0 {
            base
        } else {
            format!("{base}#{seq}")
        };
        *seq += 1;
        map.insert(key, el);
    }
    map
}

fn bounds_differ(a: RectDto, b: RectDto, tol: f32) -> bool {
    (a.x - b.x).abs() > tol
        || (a.y - b.y).abs() > tol
        || (a.width - b.width).abs() > tol
        || (a.height - b.height).abs() > tol
}

fn element_display_text(el: &ElementInfo) -> Option<String> {
    el.text
        .as_ref()
        .or(el.label.as_ref())
        .or(el.value.as_ref())
        .cloned()
}

/// Compare two UI layout snapshots structurally (added, removed, moved/resized, text/state changes).
pub fn diff_layouts(
    baseline: &UiSnapshot,
    current: &UiSnapshot,
    bounds_tolerance_px: f32,
) -> LayoutDiffReport {
    let base_map = index_snapshot_elements(baseline);
    let curr_map = index_snapshot_elements(current);

    let mut added = Vec::new();
    let mut removed = Vec::new();
    let mut moved = Vec::new();
    let mut text_changed = Vec::new();

    for (key, b_el) in &base_map {
        match curr_map.get(key) {
            None => {
                removed.push(ElementDelta {
                    key: key.clone(),
                    id: b_el.id.clone(),
                    before_bounds: Some(b_el.bounds),
                    after_bounds: None,
                    before_text: element_display_text(b_el),
                    after_text: None,
                });
            }
            Some(c_el) => {
                if bounds_differ(b_el.bounds, c_el.bounds, bounds_tolerance_px) {
                    moved.push(ElementDelta {
                        key: key.clone(),
                        id: c_el.id.clone(),
                        before_bounds: Some(b_el.bounds),
                        after_bounds: Some(c_el.bounds),
                        before_text: None,
                        after_text: None,
                    });
                }
                let b_txt = element_display_text(b_el);
                let c_txt = element_display_text(c_el);
                if b_txt != c_txt || b_el.disabled != c_el.disabled {
                    text_changed.push(ElementDelta {
                        key: key.clone(),
                        id: c_el.id.clone(),
                        before_bounds: None,
                        after_bounds: None,
                        before_text: b_txt,
                        after_text: c_txt,
                    });
                }
            }
        }
    }

    for (key, c_el) in &curr_map {
        if !base_map.contains_key(key) {
            added.push(ElementDelta {
                key: key.clone(),
                id: c_el.id.clone(),
                before_bounds: None,
                after_bounds: Some(c_el.bounds),
                before_text: None,
                after_text: element_display_text(c_el),
            });
        }
    }

    let has_changes = !added.is_empty()
        || !removed.is_empty()
        || !moved.is_empty()
        || !text_changed.is_empty();

    LayoutDiffReport {
        baseline_count: baseline.elements.len(),
        current_count: current.elements.len(),
        added,
        removed,
        moved,
        text_changed,
        has_changes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::WindowInfo;

    fn encode_img(img: &RgbaImage) -> Vec<u8> {
        let mut out = Vec::new();
        PngEncoder::new(&mut out)
            .write_image(
                img.as_raw(),
                img.width(),
                img.height(),
                ColorType::Rgba8.into(),
            )
            .unwrap();
        out
    }

    fn mk_el(id: &str, path: &[&str], bounds: RectDto, text: Option<&str>) -> ElementInfo {
        ElementInfo {
            path: path.iter().map(|s| (*s).to_string()).collect(),
            id: id.to_string(),
            role: None,
            label: None,
            description: None,
            placeholder: None,
            value: None,
            text: text.map(ToString::to_string),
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
    fn screenshot_diff_detects_identical_and_changed_pixels() {
        let img1 = RgbaImage::from_pixel(10, 10, Rgba([100, 100, 100, 255]));
        let mut img2 = img1.clone();
        img2.put_pixel(3, 4, Rgba([200, 100, 100, 255]));

        let b1 = encode_img(&img1);
        let b2 = encode_img(&img2);

        let same = diff_screenshots_png(&b1, &b1, 0).unwrap();
        assert_eq!(same.diff_pixels, 0);
        assert_eq!(same.max_channel_delta, 0);

        let changed = diff_screenshots_png(&b1, &b2, 4).unwrap();
        assert_eq!(changed.diff_pixels, 1);
        assert_eq!(changed.max_channel_delta, 100);
        assert!(!changed.diff_png.is_empty());
    }

    #[test]
    fn layout_diff_tracks_added_removed_moved_and_text_changes() {
        let win = WindowInfo {
            window_id: 1,
            index: 0,
            width: 800.0,
            height: 600.0,
            origin_x: 0.0,
            origin_y: 0.0,
            is_active: true,
        };
        let base = UiSnapshot {
            window: win.clone(),
            elements: vec![
                mk_el("keep", &["root", "keep"], RectDto::new(0.0, 0.0, 50.0, 20.0), Some("Old")),
                mk_el("gone", &["root", "gone"], RectDto::new(0.0, 30.0, 50.0, 20.0), None),
            ],
            texts: vec![],
            timestamp_ms: 0,
        };
        let curr = UiSnapshot {
            window: win,
            elements: vec![
                mk_el("keep", &["root", "keep"], RectDto::new(10.0, 0.0, 50.0, 20.0), Some("New")),
                mk_el("fresh", &["root", "fresh"], RectDto::new(0.0, 60.0, 50.0, 20.0), None),
            ],
            texts: vec![],
            timestamp_ms: 1,
        };

        let rep = diff_layouts(&base, &curr, 1.0);
        assert!(rep.has_changes);
        assert_eq!(rep.added.len(), 1);
        assert_eq!(rep.added[0].id, "fresh");
        assert_eq!(rep.removed.len(), 1);
        assert_eq!(rep.removed[0].id, "gone");
        assert_eq!(rep.moved.len(), 1);
        assert_eq!(rep.text_changed.len(), 1);
    }
}

