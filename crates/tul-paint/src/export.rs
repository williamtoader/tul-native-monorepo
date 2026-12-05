use std::fmt::Write as _;

use gpui_kit::App;

use crate::model::{DrawCommand, PaintDocument, RgbaColor};

pub fn export_svg(doc: &PaintDocument) -> String {
    let w = doc.canvas_width;
    let h = doc.canvas_height;
    let bg_hex = doc.background.to_hex();
    let mut out = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}">"#
    );
    let _ = write!(
        out,
        r#"<rect x="0" y="0" width="{w}" height="{h}" fill="{bg_hex}"/>"#
    );

    for layer in &doc.layers {
        if !layer.visible {
            continue;
        }
        let _ = write!(out, r#"<g opacity="{:.3}">"#, layer.opacity);
        for cmd in layer.commands.iter() {
            append_command_svg(&mut out, cmd, w, h, &doc.background);
        }
        out.push_str("</g>");
    }

    out.push_str("</svg>");
    out
}

pub fn export_png(doc: &PaintDocument, path: &str, cx: &App) -> Result<(), String> {
    let svg = export_svg(doc);
    let rendered = cx
        .svg_renderer()
        .render_single_frame(svg.as_bytes(), 1.0)
        .map_err(|e| format!("SVG rasterize failed: {e}"))?;

    let size = rendered.size(0);
    let width = u32::try_from(size.width.0).map_err(|_| "Invalid output width".to_string())?;
    let height = u32::try_from(size.height.0).map_err(|_| "Invalid output height".to_string())?;
    let bgra = rendered
        .as_bytes(0)
        .ok_or_else(|| "Missing rendered frame buffer".to_string())?;

    let mut rgba = Vec::with_capacity(bgra.len());
    for px in bgra.as_chunks::<4>().0 {
        let a = px[3];
        if a == 0 {
            rgba.extend_from_slice(&[0, 0, 0, 0]);
        } else if a == 255 {
            rgba.extend_from_slice(&[px[2], px[1], px[0], 255]);
        } else {
            let af = a as f32 / 255.0;
            let r = ((px[2] as f32) / af).round().clamp(0.0, 255.0) as u8;
            let g = ((px[1] as f32) / af).round().clamp(0.0, 255.0) as u8;
            let b = ((px[0] as f32) / af).round().clamp(0.0, 255.0) as u8;
            rgba.extend_from_slice(&[r, g, b, a]);
        }
    }

    image::save_buffer_with_format(
        path,
        &rgba,
        width,
        height,
        image::ColorType::Rgba8,
        image::ImageFormat::Png,
    )
    .map_err(|e| format!("PNG save failed: {e}"))
}

fn append_command_svg(
    out: &mut String,
    cmd: &DrawCommand,
    canvas_w: f32,
    canvas_h: f32,
    background: &RgbaColor,
) {
    match cmd {
        DrawCommand::FillCanvas { color, opacity } => {
            let hex = color.to_hex();
            let alpha = (color.a * opacity).clamp(0.0, 1.0);
            let _ = write!(
                out,
                r#"<rect x="0" y="0" width="{canvas_w}" height="{canvas_h}" fill="{hex}" fill-opacity="{alpha:.3}"/>"#
            );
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
            let effective_color = if *is_eraser { background } else { color };
            let hex = effective_color.to_hex();
            let alpha = (effective_color.a * opacity).clamp(0.0, 1.0);
            if points.len() == 1 {
                let r = (*width * 0.5).max(1.0);
                let _ = write!(
                    out,
                    r#"<circle cx="{:.2}" cy="{:.2}" r="{r:.2}" fill="{hex}" fill-opacity="{alpha:.3}"/>"#,
                    points[0].0, points[0].1
                );
                return;
            }
            if points.len() == 2 {
                let _ = write!(
                    out,
                    r#"<line x1="{:.2}" y1="{:.2}" x2="{:.2}" y2="{:.2}" stroke="{hex}" stroke-width="{width:.2}" stroke-linecap="round" stroke-linejoin="round" stroke-opacity="{alpha:.3}"/>"#,
                    points[0].0, points[0].1, points[1].0, points[1].1
                );
                return;
            }
            let mut d = format!("M {:.2} {:.2}", points[0].0, points[0].1);
            for i in 1..points.len() - 1 {
                let ctrl = points[i];
                let next = points[i + 1];
                let mid_x = (ctrl.0 + next.0) * 0.5;
                let mid_y = (ctrl.1 + next.1) * 0.5;
                let _ = write!(d, " Q {:.2} {:.2} {:.2} {:.2}", ctrl.0, ctrl.1, mid_x, mid_y);
            }
            let last = points[points.len() - 1];
            let _ = write!(d, " L {:.2} {:.2}", last.0, last.1);
            let _ = write!(
                out,
                r#"<path d="{d}" fill="none" stroke="{hex}" stroke-width="{width:.2}" stroke-linecap="round" stroke-linejoin="round" stroke-opacity="{alpha:.3}"/>"#
            );
        }
        DrawCommand::Line {
            start,
            end,
            color,
            width,
            opacity,
        } => {
            let hex = color.to_hex();
            let alpha = (color.a * opacity).clamp(0.0, 1.0);
            let _ = write!(
                out,
                r#"<line x1="{:.2}" y1="{:.2}" x2="{:.2}" y2="{:.2}" stroke="{hex}" stroke-width="{width:.2}" stroke-linecap="round" stroke-opacity="{alpha:.3}"/>"#,
                start.0, start.1, end.0, end.1
            );
        }
        DrawCommand::Rect {
            start,
            end,
            color,
            width,
            opacity,
            filled,
        } => {
            let x = start.0.min(end.0);
            let y = start.1.min(end.1);
            let w = (start.0 - end.0).abs();
            let h = (start.1 - end.1).abs();
            if w < 0.5 || h < 0.5 {
                return;
            }
            let hex = color.to_hex();
            let alpha = (color.a * opacity).clamp(0.0, 1.0);
            if *filled {
                let _ = write!(
                    out,
                    r#"<rect x="{x:.2}" y="{y:.2}" width="{w:.2}" height="{h:.2}" fill="{hex}" fill-opacity="{alpha:.3}"/>"#
                );
            } else {
                let _ = write!(
                    out,
                    r#"<rect x="{x:.2}" y="{y:.2}" width="{w:.2}" height="{h:.2}" fill="none" stroke="{hex}" stroke-width="{width:.2}" stroke-linejoin="round" stroke-opacity="{alpha:.3}"/>"#
                );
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
            let rx = (start.0 - end.0).abs() * 0.5;
            let ry = (start.1 - end.1).abs() * 0.5;
            if rx < 0.5 || ry < 0.5 {
                return;
            }
            let cx = x0 + rx;
            let cy = y0 + ry;
            let hex = color.to_hex();
            let alpha = (color.a * opacity).clamp(0.0, 1.0);
            if *filled {
                let _ = write!(
                    out,
                    r#"<ellipse cx="{cx:.2}" cy="{cy:.2}" rx="{rx:.2}" ry="{ry:.2}" fill="{hex}" fill-opacity="{alpha:.3}"/>"#
                );
            } else {
                let _ = write!(
                    out,
                    r#"<ellipse cx="{cx:.2}" cy="{cy:.2}" rx="{rx:.2}" ry="{ry:.2}" fill="none" stroke="{hex}" stroke-width="{width:.2}" stroke-opacity="{alpha:.3}"/>"#
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ToolKind, ToolSettings};

    #[test]
    fn export_svg_renders_smooth_curves_shapes_and_layer_opacity() {
        let mut doc = PaintDocument::default();
        let mut tools = ToolSettings::default();
        doc.set_layer_opacity(0, 0.75);
        doc.begin_stroke((0.0, 0.0), &tools);
        doc.update_stroke((20.0, 10.0), false);
        doc.update_stroke((40.0, 30.0), false);
        doc.finish_stroke();

        tools.tool = ToolKind::Rect;
        doc.begin_stroke((10.0, 10.0), &tools);
        doc.update_stroke((50.0, 40.0), false);
        doc.finish_stroke();

        tools.tool = ToolKind::Ellipse;
        tools.filled_shapes = true;
        doc.begin_stroke((60.0, 60.0), &tools);
        doc.update_stroke((120.0, 100.0), false);
        doc.finish_stroke();

        let svg = export_svg(&doc);
        assert!(svg.starts_with("<svg "));
        assert!(svg.contains(r#"<g opacity="0.750">"#));
        assert!(svg.contains(" Q "));
        assert!(svg.contains("<rect "));
        assert!(svg.contains("<ellipse "));
        assert!(svg.ends_with("</svg>"));
    }
}
