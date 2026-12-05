use std::cell::RefCell;
use std::collections::HashMap;
use std::f32::consts::TAU;
use std::sync::Arc;

use gpui_kit::{
    fill, point, px, quad, size, transparent_black, BorderStyle, Bounds, Corners, Edges, Hsla,
    LineCap, LineJoin, Path, PathBuilder, PathStyle, Pixels, Point, StrokeOptions, Window,
};

use crate::model::DrawCommand;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct LayerCacheKey {
    cmds_ptr: usize,
    cmds_len: usize,
    origin_x_bits: u32,
    origin_y_bits: u32,
    width_bits: u32,
    height_bits: u32,
    zoom_bits: u32,
    opacity_bits: u32,
    bg_bits: [u32; 4],
}

impl LayerCacheKey {
    fn new(
        commands: &Arc<Vec<DrawCommand>>,
        layer_opacity: f32,
        bounds: Bounds<Pixels>,
        zoom: f32,
        bg_hsla: Hsla,
    ) -> Self {
        let ox: f32 = bounds.origin.x.into();
        let oy: f32 = bounds.origin.y.into();
        let w: f32 = bounds.size.width.into();
        let h: f32 = bounds.size.height.into();
        Self {
            cmds_ptr: Arc::as_ptr(commands) as usize,
            cmds_len: commands.len(),
            origin_x_bits: ox.to_bits(),
            origin_y_bits: oy.to_bits(),
            width_bits: w.to_bits(),
            height_bits: h.to_bits(),
            zoom_bits: zoom.to_bits(),
            opacity_bits: layer_opacity.to_bits(),
            bg_bits: [
                bg_hsla.h.to_bits(),
                bg_hsla.s.to_bits(),
                bg_hsla.l.to_bits(),
                bg_hsla.a.to_bits(),
            ],
        }
    }
}

#[derive(Clone)]
enum CachedDrawOp {
    Quad {
        bounds: Bounds<Pixels>,
        color: Hsla,
        corner_radius: Option<Pixels>,
    },
    Path {
        path: Path,
        color: Hsla,
    },
}

const MAX_LAYER_CACHE_ENTRIES: usize = 64;

thread_local! {
    static LAYER_GEOMETRY_CACHE: RefCell<HashMap<LayerCacheKey, Arc<Vec<CachedDrawOp>>>> =
        RefCell::new(HashMap::new());
}

pub fn paint_layer_commands(
    commands: &Arc<Vec<DrawCommand>>,
    layer_opacity: f32,
    draft: Option<&DrawCommand>,
    bounds: Bounds<Pixels>,
    zoom: f32,
    bg_hsla: Hsla,
    window: &mut Window,
) {
    let layer_opacity = layer_opacity.clamp(0.1, 1.0);

    if !commands.is_empty() {
        let key = LayerCacheKey::new(commands, layer_opacity, bounds, zoom, bg_hsla);
        let ops = LAYER_GEOMETRY_CACHE.with(|cache| {
            let mut map = cache.borrow_mut();
            if let Some(existing) = map.get(&key) {
                return Arc::clone(existing);
            }
            let mut built = Vec::with_capacity(commands.len());
            for cmd in commands.iter() {
                build_command_op(cmd, layer_opacity, bounds, zoom, bg_hsla, &mut built);
            }
            let arc = Arc::new(built);
            if map.len() >= MAX_LAYER_CACHE_ENTRIES {
                map.clear();
            }
            map.insert(key, Arc::clone(&arc));
            arc
        });

        for op in ops.iter() {
            match op {
                CachedDrawOp::Quad {
                    bounds,
                    color,
                    corner_radius,
                } => {
                    let mut q = fill(*bounds, *color);
                    if let Some(r) = corner_radius {
                        q = q.corner_radii(*r);
                    }
                    window.paint_quad(q);
                }
                CachedDrawOp::Path { path, color } => {
                    window.paint_path(path.clone(), *color);
                }
            }
        }
    }

    if let Some(draft_cmd) = draft {
        let mut draft_ops = Vec::with_capacity(1);
        build_command_op(draft_cmd, layer_opacity, bounds, zoom, bg_hsla, &mut draft_ops);
        for op in draft_ops {
            match op {
                CachedDrawOp::Quad {
                    bounds,
                    color,
                    corner_radius,
                } => {
                    let mut q = fill(bounds, color);
                    if let Some(r) = corner_radius {
                        q = q.corner_radii(r);
                    }
                    window.paint_quad(q);
                }
                CachedDrawOp::Path { path, color } => {
                    window.paint_path(path, color);
                }
            }
        }
    }
}

fn to_screen(pt: (f32, f32), bounds: Bounds<Pixels>, zoom: f32) -> Point<Pixels> {
    point(
        bounds.origin.x + px(pt.0 * zoom),
        bounds.origin.y + px(pt.1 * zoom),
    )
}

fn round_stroke_builder(width: f32, zoom: f32) -> PathBuilder {
    let line_width = (width * zoom).max(1.0);
    PathBuilder::stroke(px(line_width)).with_style(PathStyle::Stroke(StrokeOptions {
        line_width,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        miter_limit: 4.0,
    }))
}

fn build_command_op(
    cmd: &DrawCommand,
    layer_opacity: f32,
    bounds: Bounds<Pixels>,
    zoom: f32,
    bg_hsla: Hsla,
    out: &mut Vec<CachedDrawOp>,
) {
    match cmd {
        DrawCommand::FillCanvas { color, opacity } => {
            out.push(CachedDrawOp::Quad {
                bounds,
                color: color.with_alpha(*opacity * layer_opacity),
                corner_radius: None,
            });
        }
        DrawCommand::Freehand {
            points,
            color,
            width,
            opacity,
            is_eraser,
        } => {
            if points.is_empty() {
                return;
            }
            let paint_color = if *is_eraser {
                bg_hsla
            } else {
                color.with_alpha(*opacity * layer_opacity)
            };
            if points.len() == 1 {
                let center = to_screen(points[0], bounds, zoom);
                let radius = px((*width * zoom * 0.5).max(1.0));
                let dot_bounds = Bounds::new(
                    point(center.x - radius, center.y - radius),
                    size(radius * 2.0, radius * 2.0),
                );
                out.push(CachedDrawOp::Quad {
                    bounds: dot_bounds,
                    color: paint_color,
                    corner_radius: Some(radius),
                });
                return;
            }
            let mut builder = round_stroke_builder(*width, zoom);
            builder.move_to(to_screen(points[0], bounds, zoom));
            if points.len() == 2 {
                builder.line_to(to_screen(points[1], bounds, zoom));
            } else {
                for i in 1..points.len() - 1 {
                    let ctrl = points[i];
                    let next = points[i + 1];
                    let mid = ((ctrl.0 + next.0) * 0.5, (ctrl.1 + next.1) * 0.5);
                    builder.curve_to(to_screen(mid, bounds, zoom), to_screen(ctrl, bounds, zoom));
                }
                if let Some(&last) = points.last() {
                    builder.line_to(to_screen(last, bounds, zoom));
                }
            }
            if let Ok(path) = builder.build() {
                out.push(CachedDrawOp::Path {
                    path,
                    color: paint_color,
                });
            }
        }
        DrawCommand::Line {
            start,
            end,
            color,
            width,
            opacity,
        } => {
            let mut builder = round_stroke_builder(*width, zoom);
            builder.move_to(to_screen(*start, bounds, zoom));
            builder.line_to(to_screen(*end, bounds, zoom));
            if let Ok(path) = builder.build() {
                out.push(CachedDrawOp::Path {
                    path,
                    color: color.with_alpha(*opacity * layer_opacity),
                });
            }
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
            if (x1 - x0).abs() < 0.5 || (y1 - y0).abs() < 0.5 {
                return;
            }
            let paint_color = color.with_alpha(*opacity * layer_opacity);
            if *filled {
                let rect_bounds = Bounds::new(
                    to_screen((x0, y0), bounds, zoom),
                    size(px((x1 - x0) * zoom), px((y1 - y0) * zoom)),
                );
                out.push(CachedDrawOp::Quad {
                    bounds: rect_bounds,
                    color: paint_color,
                    corner_radius: None,
                });
            } else {
                let pts = [
                    to_screen((x0, y0), bounds, zoom),
                    to_screen((x1, y0), bounds, zoom),
                    to_screen((x1, y1), bounds, zoom),
                    to_screen((x0, y1), bounds, zoom),
                ];
                let mut builder = round_stroke_builder(*width, zoom);
                builder.add_polygon(&pts, true);
                if let Ok(path) = builder.build() {
                    out.push(CachedDrawOp::Path {
                        path,
                        color: paint_color,
                    });
                }
            }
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
                return;
            }
            let cx = x0 + rx;
            let cy = y0 + ry;
            let segments = 48usize;
            let pts: Vec<Point<Pixels>> = (0..segments)
                .map(|i| {
                    let theta = (i as f32 / segments as f32) * TAU;
                    to_screen((cx + rx * theta.cos(), cy + ry * theta.sin()), bounds, zoom)
                })
                .collect();
            let paint_color = color.with_alpha(*opacity * layer_opacity);
            let mut builder = if *filled {
                PathBuilder::fill()
            } else {
                round_stroke_builder(*width, zoom)
            };
            builder.add_polygon(&pts, true);
            if let Ok(path) = builder.build() {
                out.push(CachedDrawOp::Path {
                    path,
                    color: paint_color,
                });
            }
        }
    }
}

/// Renders the canvas pixel grid using GPU quads instead of CPU path tessellation.
pub fn paint_grid(
    bounds: Bounds<Pixels>,
    canvas_w: f32,
    canvas_h: f32,
    zoom: f32,
    window: &mut Window,
) {
    let step = 32.0;
    let grid_color = gpui_kit::hsla(0.0, 0.0, 0.5, 0.18);
    let full_h = px(canvas_h * zoom);
    let full_w = px(canvas_w * zoom);

    let mut x = step;
    while x < canvas_w {
        let origin = to_screen((x, 0.0), bounds, zoom);
        window.paint_quad(fill(Bounds::new(origin, size(px(1.0), full_h)), grid_color));
        x += step;
    }

    let mut y = step;
    while y < canvas_h {
        let origin = to_screen((0.0, y), bounds, zoom);
        window.paint_quad(fill(Bounds::new(origin, size(full_w, px(1.0))), grid_color));
        y += step;
    }
}

/// Renders the brush cursor ring using GPU rounded-border quads instead of CPU polygons.
pub fn paint_brush_ring(
    pt: (f32, f32),
    width: f32,
    zoom: f32,
    bounds: Bounds<Pixels>,
    window: &mut Window,
) {
    let r = (width * zoom * 0.5).max(3.0);
    let center = to_screen(pt, bounds, zoom);
    let outer_bounds = Bounds::new(
        point(center.x - px(r), center.y - px(r)),
        size(px(r * 2.0), px(r * 2.0)),
    );
    window.paint_quad(quad(
        outer_bounds,
        Corners::all(px(r)),
        transparent_black(),
        Edges::all(px(2.0)),
        gpui_kit::hsla(0.0, 0.0, 0.0, 0.55),
        BorderStyle::Solid,
    ));
    window.paint_quad(quad(
        outer_bounds,
        Corners::all(px(r)),
        transparent_black(),
        Edges::all(px(1.0)),
        gpui_kit::hsla(0.0, 0.0, 1.0, 0.9),
        BorderStyle::Solid,
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::RgbaColor;

    #[test]
    fn layer_cache_key_changes_on_arc_mutation_or_zoom() {
        let mut cmds = Arc::new(vec![DrawCommand::FillCanvas {
            color: RgbaColor::WHITE,
            opacity: 1.0,
        }]);
        let bounds = Bounds::new(point(px(0.0), px(0.0)), size(px(960.0), px(640.0)));
        let bg = gpui_kit::hsla(0.0, 0.0, 1.0, 1.0);

        let k1 = LayerCacheKey::new(&cmds, 1.0, bounds, 1.0, bg);
        let k2 = LayerCacheKey::new(&cmds, 1.0, bounds, 1.0, bg);
        assert_eq!(k1, k2);

        let k_zoom = LayerCacheKey::new(&cmds, 1.0, bounds, 1.5, bg);
        assert_ne!(k1, k_zoom);

        Arc::make_mut(&mut cmds).push(DrawCommand::Line {
            start: (0.0, 0.0),
            end: (10.0, 10.0),
            color: RgbaColor::WHITE,
            width: 2.0,
            opacity: 1.0,
        });
        let k_mut = LayerCacheKey::new(&cmds, 1.0, bounds, 1.0, bg);
        assert_ne!(k1, k_mut);
    }
}
