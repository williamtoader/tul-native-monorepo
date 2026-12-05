use std::time::Duration;

use image::RgbaImage;
use libdevtuls::{expect, LaunchConfig, Page, RectDto, SandboxSession};

fn launch_tul_paint() -> Result<SandboxSession, String> {
    let bin = env!("CARGO_BIN_EXE_tul-paint");
    SandboxSession::launch(
        LaunchConfig::binary(bin)
            .with_viewport(1440.0, 920.0)
            .with_startup_timeout(Duration::from_secs(20))
            .with_default_timeout(Duration::from_secs(6)),
    )
}

fn bounds_of(page: &Page<'_>, id: &str) -> Result<RectDto, String> {
    let el = expect(page.get_by_id(id)).to_be_visible()?;
    Ok(el.bounds)
}

fn assert_approx(actual: f32, expected: f32, tol: f32, label: &str) {
    assert!(
        (actual - expected).abs() <= tol,
        "{label}: expected {expected:.2} ± {tol:.2}, got {actual:.2}"
    );
}

fn assert_between(actual: f32, min: f32, max: f32, label: &str) {
    assert!(
        actual >= min && actual <= max,
        "{label}: expected in [{min:.2}, {max:.2}], got {actual:.2}"
    );
}

fn assert_no_overlap(a: RectDto, b: RectDto, label: &str) {
    let sep_x = a.x + a.width <= b.x + 0.5 || b.x + b.width <= a.x + 0.5;
    let sep_y = a.y + a.height <= b.y + 0.5 || b.y + b.height <= a.y + 0.5;
    assert!(
        sep_x || sep_y,
        "{label}: rects overlap A={a:?} B={b:?}"
    );
}

fn assert_inside(child: RectDto, parent: RectDto, tol: f32, label: &str) {
    assert!(
        child.x >= parent.x - tol
            && child.y >= parent.y - tol
            && child.x + child.width <= parent.x + parent.width + tol
            && child.y + child.height <= parent.y + parent.height + tol,
        "{label}: child {child:?} escapes parent {parent:?}"
    );
}

fn decode_screenshot(page: &Page<'_>) -> Result<RgbaImage, String> {
    let png = page.screenshot_png()?;
    image::load_from_memory_with_format(&png, image::ImageFormat::Png)
        .map(|img| img.to_rgba8())
        .map_err(|e| format!("Failed to decode PNG screenshot: {e}"))
}

fn color_distance(a: [u8; 4], b: [u8; 4]) -> u32 {
    a[0].abs_diff(b[0]) as u32 + a[1].abs_diff(b[1]) as u32 + a[2].abs_diff(b[2]) as u32
}

fn sample_pixel(img: &RgbaImage, logical_x: f32, logical_y: f32, scale_x: f32, scale_y: f32) -> [u8; 4] {
    let px = (logical_x * scale_x).round().clamp(0.0, (img.width() - 1) as f32) as u32;
    let py = (logical_y * scale_y).round().clamp(0.0, (img.height() - 1) as f32) as u32;
    img.get_pixel(px, py).0
}

#[test]
fn paint_bounding_boxes_and_viewport_containment() -> Result<(), String> {
    let session = launch_tul_paint()?;
    let page = session.page();

    for &(w, h) in &[(1440.0_f32, 920.0_f32), (1120.0_f32, 720.0_f32)] {
        page.resize(w, h)?;
        if w < 1200.0 {
            page.get_by_id("paint-zoom-fit").click()?;
        }
        let snap = page.snapshot()?;
        let win_rect = RectDto::new(0.0, 0.0, snap.window.width, snap.window.height);

        // Every visible element in the snapshot must have finite, positive dimensions
        for el in snap.elements.iter().filter(|e| e.visible) {
            assert!(
                el.bounds.x.is_finite()
                    && el.bounds.y.is_finite()
                    && el.bounds.width.is_finite()
                    && el.bounds.height.is_finite(),
                "non-finite bounds on #{} ({:?})",
                el.id,
                el.path
            );
            assert!(
                el.bounds.width > 0.0 && el.bounds.height > 0.0,
                "non-positive bounds on visible #{} ({:?}): {:?}",
                el.id,
                el.path,
                el.bounds
            );
        }

        let toolstrip = bounds_of(&page, "tul-paint-toolstrip")?;
        let options_bar = bounds_of(&page, "paint-options-bar")?;
        let viewport = bounds_of(&page, "paint-canvas-viewport")?;
        let artboard = bounds_of(&page, "paint-artboard")?;
        let status_bar = bounds_of(&page, "paint-status-bar")?;
        let colors = bounds_of(&page, "tul-paint-colors-scroll")?;
        let layers = bounds_of(&page, "tul-paint-layers-scroll")?;

        for (name, rect) in [
            ("toolstrip", toolstrip),
            ("options_bar", options_bar),
            ("viewport", viewport),
            ("artboard", artboard),
            ("status_bar", status_bar),
            ("colors", colors),
            ("layers", layers),
        ] {
            assert_inside(rect, win_rect, 1.0, &format!("{name} inside {w}x{h} window"));
        }

        assert_approx(toolstrip.width, 56.0, 4.0, "toolstrip width");
        assert_between(colors.width, 240.0, 320.0, "right dock colors width");
        assert_approx(colors.width, layers.width, 2.0, "colors vs layers width");
        assert_inside(artboard, viewport, 1.0, "artboard inside viewport");

        assert_no_overlap(toolstrip, options_bar, "toolstrip vs options_bar");
        assert_no_overlap(toolstrip, viewport, "toolstrip vs viewport");
        assert_no_overlap(toolstrip, status_bar, "toolstrip vs status_bar");
        assert_no_overlap(options_bar, colors, "options_bar vs colors");
        assert_no_overlap(viewport, colors, "viewport vs colors");
        assert_no_overlap(viewport, layers, "viewport vs layers");
        assert_no_overlap(colors, layers, "colors vs layers");

        // Column ordering: toolstrip | center canvas | right dock
        assert!(toolstrip.x + toolstrip.width <= viewport.x + 1.0);
        assert!(viewport.x + viewport.width <= colors.x + 1.0);
        assert!(colors.y + colors.height <= layers.y + 1.0);
    }

    session.shutdown();
    Ok(())
}

#[test]
fn paint_container_padding_insets() -> Result<(), String> {
    let session = launch_tul_paint()?;
    let page = session.page();

    // Toolstrip: py(8), px(6) with centered items inside 56px column
    let toolstrip = bounds_of(&page, "tul-paint-toolstrip")?;
    let brush = bounds_of(&page, "strip-tool-Brush")?;
    assert_inside(brush, toolstrip, 0.5, "Brush inside toolstrip");
    assert_approx(brush.y - toolstrip.y, 8.0, 2.0, "toolstrip top padding");
    let left_pad = brush.x - toolstrip.x;
    let right_pad = (toolstrip.x + toolstrip.width) - (brush.x + brush.width);
    assert_between(left_pad, 5.0, 20.0, "toolstrip horizontal padding");
    assert_approx(left_pad, right_pad, 2.0, "toolstrip horizontal symmetry");

    // Options Bar: px(10), py(5)
    let options_bar = bounds_of(&page, "paint-options-bar")?;
    let active_tool = bounds_of(&page, "paint-active-tool")?;
    let redo_btn = bounds_of(&page, "paint-opt-redo")?;
    assert_inside(active_tool, options_bar, 0.5, "active_tool inside options_bar");
    assert_inside(redo_btn, options_bar, 0.5, "redo_btn inside options_bar");
    assert_approx(active_tool.x - options_bar.x, 10.0, 2.0, "options_bar left padding");
    assert_approx(
        (options_bar.x + options_bar.width) - (redo_btn.x + redo_btn.width),
        10.0,
        2.0,
        "options_bar right padding",
    );
    assert_between(active_tool.y - options_bar.y, 2.0, 12.0, "options_bar top padding");
    assert_between(
        (options_bar.y + options_bar.height) - (active_tool.y + active_tool.height),
        2.0,
        12.0,
        "options_bar bottom padding",
    );

    // Status Bar: px(10), py(3)
    let status_bar = bounds_of(&page, "paint-status-bar")?;
    let zoom_fit = bounds_of(&page, "paint-zoom-fit")?;
    let canvas_size = bounds_of(&page, "paint-canvas-size")?;
    assert_inside(zoom_fit, status_bar, 0.5, "zoom_fit inside status_bar");
    assert_inside(canvas_size, status_bar, 0.5, "canvas_size inside status_bar");
    assert_approx(
        (status_bar.x + status_bar.width) - (zoom_fit.x + zoom_fit.width),
        10.0,
        2.0,
        "status_bar right padding",
    );
    assert_between(zoom_fit.y - status_bar.y, 1.0, 10.0, "status_bar top padding");

    // Colors Panel: p(PAD = 10)
    let colors = bounds_of(&page, "tul-paint-colors-scroll")?;
    let swatch0 = bounds_of(&page, "paint-swatch-0")?;
    let swatch3 = bounds_of(&page, "paint-swatch-3")?;
    assert_inside(swatch0, colors, 0.5, "swatch0 inside colors");
    assert_inside(swatch3, colors, 0.5, "swatch3 inside colors");
    assert_approx(swatch0.x - colors.x, 10.0, 2.0, "colors left padding");
    assert_approx(
        (colors.x + colors.width) - (swatch3.x + swatch3.width),
        10.0,
        2.0,
        "colors right padding",
    );

    // Layers Panel: p(8)
    let layers = bounds_of(&page, "tul-paint-layers-scroll")?;
    let row1 = bounds_of(&page, "paint-layer-row-1")?;
    assert_inside(row1, layers, 0.5, "row1 inside layers scroll");
    assert_approx(row1.x - layers.x, 8.0, 2.0, "layers left padding");
    assert_approx(
        (layers.x + layers.width) - (row1.x + row1.width),
        8.0,
        2.0,
        "layers right padding",
    );
    assert_approx(row1.y - layers.y, 8.0, 2.0, "layers top padding");

    session.shutdown();
    Ok(())
}

#[test]
fn paint_sibling_margins_and_grid_gaps() -> Result<(), String> {
    let session = launch_tul_paint()?;
    let page = session.page();

    // Toolstrip intra-group (GAP_XS = 4) vs inter-group with h_divider (GAP_S*2 + 1 = 13)
    let brush = bounds_of(&page, "strip-tool-Brush")?;
    let pencil = bounds_of(&page, "strip-tool-Pencil")?;
    let eraser = bounds_of(&page, "strip-tool-Eraser")?;
    let line = bounds_of(&page, "strip-tool-Line")?;
    let ellipse = bounds_of(&page, "strip-tool-Ellipse")?;
    let fill = bounds_of(&page, "strip-tool-Fill Layer")?;

    let g1 = pencil.y - (brush.y + brush.height);
    let g2 = eraser.y - (pencil.y + pencil.height);
    let div_g1 = line.y - (eraser.y + eraser.height);
    let div_g2 = fill.y - (ellipse.y + ellipse.height);
    assert_approx(g1, 4.0, 2.0, "toolstrip Brush->Pencil gap");
    assert_approx(g2, 4.0, 2.0, "toolstrip Pencil->Eraser gap");
    assert_approx(div_g1, 13.0, 3.0, "toolstrip Eraser->Line divider gap");
    assert_approx(div_g2, 13.0, 3.0, "toolstrip Ellipse->Fill divider gap");
    assert!(div_g1 > g1 + 4.0, "divider gap must exceed intra-group gap");

    // Swatch 4x4 grid: gap(px(5.0)) horizontal and vertical
    let mut grid: Vec<Vec<RectDto>> = Vec::with_capacity(4);
    for r in 0..4 {
        let mut row = Vec::with_capacity(4);
        for c in 0..4 {
            row.push(bounds_of(&page, &format!("paint-swatch-{}", r * 4 + c))?);
        }
        grid.push(row);
    }
    for r in 0..4 {
        for c in 0..4 {
            assert_approx(
                grid[r][c].height,
                24.0,
                1.5,
                &format!("swatch[{r},{c}] height"),
            );
            if c > 0 {
                assert_approx(
                    grid[r][c].x - (grid[r][c - 1].x + grid[r][c - 1].width),
                    5.0,
                    2.0,
                    &format!("swatch[{r},{c}] horizontal gap"),
                );
            }
            if r > 0 {
                assert_approx(
                    grid[r][c].y - (grid[r - 1][c].y + grid[r - 1][c].height),
                    5.0,
                    2.0,
                    &format!("swatch[{r},{c}] vertical gap"),
                );
            }
        }
    }

    // Paper dots: 20x20, gap(6)
    let dots = [
        bounds_of(&page, "paper-dot-0")?,
        bounds_of(&page, "paper-dot-1")?,
        bounds_of(&page, "paper-dot-2")?,
        bounds_of(&page, "paper-dot-3")?,
    ];
    for i in 0..dots.len() {
        assert_approx(dots[i].width, 20.0, 1.5, &format!("paper-dot-{i} width"));
        assert_approx(dots[i].height, 20.0, 1.5, &format!("paper-dot-{i} height"));
        if i > 0 {
            assert_approx(
                dots[i].x - (dots[i - 1].x + dots[i - 1].width),
                6.0,
                2.0,
                &format!("paper-dot gap {i}"),
            );
            assert_approx(dots[i].y, dots[0].y, 1.5, &format!("paper-dot-{i} y alignment"));
        }
    }

    // Status bar zoom controls: gap(4), vertically centered
    let zoom_out = bounds_of(&page, "paint-zoom-out")?;
    let zoom_readout = bounds_of(&page, "paint-zoom-readout")?;
    let zoom_in = bounds_of(&page, "paint-zoom-in")?;
    let zoom_fit = bounds_of(&page, "paint-zoom-fit")?;
    assert_approx(zoom_readout.x - (zoom_out.x + zoom_out.width), 4.0, 2.0, "zoom-out->readout gap");
    assert_approx(zoom_in.x - (zoom_readout.x + zoom_readout.width), 4.0, 2.0, "readout->zoom-in gap");
    assert_approx(zoom_fit.x - (zoom_in.x + zoom_in.width), 4.0, 2.0, "zoom-in->zoom-fit gap");
    assert_approx(zoom_out.center().1, zoom_in.center().1, 2.0, "zoom buttons vertical centerline");

    // Options bar & Layers sliders: thumb overhang clearance + gap to value readout
    let size_wrap = bounds_of(&page, "paint-size-slider-wrap")?;
    let size_val = bounds_of(&page, "paint-tool-size")?;
    assert_no_overlap(size_wrap, size_val, "size slider wrap vs size readout");
    assert_approx(size_wrap.width, 116.0, 1.5, "size slider wrap width (100 + 2*8 thumb pad)");
    assert_approx(size_val.x - (size_wrap.x + size_wrap.width), 6.0, 2.0, "size slider wrap->value gap");

    let op_wrap = bounds_of(&page, "paint-opacity-slider-wrap")?;
    let op_val = bounds_of(&page, "paint-tool-opacity")?;
    assert_no_overlap(op_wrap, op_val, "opacity slider wrap vs opacity readout");
    assert_approx(op_wrap.width, 104.0, 1.5, "opacity slider wrap width (88 + 2*8 thumb pad)");
    assert_approx(op_val.x - (op_wrap.x + op_wrap.width), 6.0, 2.0, "opacity slider wrap->value gap");

    page.get_by_text("Layers").first().click()?;
    let layer_op_wrap = bounds_of(&page, "layer-opacity-slider-wrap")?;
    let layer_op_val = bounds_of(&page, "layer-opacity-value")?;
    assert_no_overlap(layer_op_wrap, layer_op_val, "layer opacity slider wrap vs readout");
    assert_approx(
        layer_op_val.x - (layer_op_wrap.x + layer_op_wrap.width),
        8.0,
        2.0,
        "layer opacity slider wrap->value gap",
    );

    // Layer rows: add a second layer and verify gap(4) & aligned width
    page.get_by_id("layer-add").click()?;
    let top_row = bounds_of(&page, "paint-layer-row-2")?;
    let bot_row = bounds_of(&page, "paint-layer-row-1")?;
    assert_approx(bot_row.y - (top_row.y + top_row.height), 4.0, 2.0, "layer rows vertical gap");
    assert_approx(top_row.x, bot_row.x, 1.0, "layer rows x match");
    assert_approx(top_row.width, bot_row.width, 1.0, "layer rows width match");
    page.get_by_id("layer-delete").click()?;

    // Dock gutters between toolstrip / viewport / colors / layers
    let toolstrip = bounds_of(&page, "tul-paint-toolstrip")?;
    let viewport = bounds_of(&page, "paint-canvas-viewport")?;
    let colors = bounds_of(&page, "tul-paint-colors-scroll")?;
    let layers = bounds_of(&page, "tul-paint-layers-scroll")?;
    assert_between(viewport.x - (toolstrip.x + toolstrip.width), 2.0, 24.0, "left dock gutter");
    assert_between(colors.x - (viewport.x + viewport.width), 2.0, 24.0, "right dock gutter");
    assert_between(
        layers.y - (colors.y + colors.height),
        50.0,
        120.0,
        "right stack splitter + tab header + layers toolbar",
    );

    session.shutdown();
    Ok(())
}

#[test]
fn paint_borders_geometry_and_rendered_pixels() -> Result<(), String> {
    let session = launch_tul_paint()?;
    let page = session.page();

    let options_bar = bounds_of(&page, "paint-options-bar")?;
    let viewport = bounds_of(&page, "paint-canvas-viewport")?;
    let status_bar = bounds_of(&page, "paint-status-bar")?;
    let artboard = bounds_of(&page, "paint-artboard")?;

    // 1. Flush border seams between options bar, canvas viewport, and status bar
    assert_approx(
        options_bar.y + options_bar.height,
        viewport.y,
        1.5,
        "options_bar bottom flush with viewport top",
    );
    assert_approx(
        viewport.y + viewport.height,
        status_bar.y,
        1.5,
        "viewport bottom flush with status_bar top",
    );

    // 2. Border box-sizing stability when toggling selected border_2() accent on swatches & paper dots
    page.get_by_id("paint-swatch-0").click()?;
    let s11_before = bounds_of(&page, "paint-swatch-11")?;
    let s12_before = bounds_of(&page, "paint-swatch-12")?;
    page.get_by_id("paint-swatch-11").click()?;
    let s11_after = bounds_of(&page, "paint-swatch-11")?;
    let s12_after = bounds_of(&page, "paint-swatch-12")?;
    assert_approx(s11_after.width, s11_before.width, 0.5, "swatch width stable on border change");
    assert_approx(s11_after.height, s11_before.height, 0.5, "swatch height stable on border change");
    assert_approx(s12_after.x, s12_before.x, 0.5, "neighbor swatch x stable on border change");

    page.get_by_id("paper-dot-0").click()?;
    let dot3_before = bounds_of(&page, "paper-dot-3")?;
    page.get_by_id("paper-dot-3").click()?;
    let dot3_after = bounds_of(&page, "paper-dot-3")?;
    assert_approx(dot3_after.width, dot3_before.width, 0.5, "paper dot width stable on border change");
    assert_approx(dot3_after.height, dot3_before.height, 0.5, "paper dot height stable on border change");

    // Reset paper to crisp white (#FFFFFF) for clear artboard-vs-viewport border contrast
    page.get_by_id("paper-dot-0").click()?;

    // 3. Rendered pixel verification of borders
    let snap = page.snapshot()?;
    let img = decode_screenshot(&page)?;
    let scale_x = img.width() as f32 / snap.window.width.max(1.0);
    let scale_y = img.height() as f32 / snap.window.height.max(1.0);

    // 3a. Artboard 4-edge boundary contrast against dark viewport background
    let (acx, acy) = artboard.center();
    let art_edges = [
        ("top", (acx, artboard.y + 4.0), (acx, artboard.y - 4.0)),
        ("bottom", (acx, artboard.y + artboard.height - 4.0), (acx, artboard.y + artboard.height + 4.0)),
        ("left", (artboard.x + 4.0, acy), (artboard.x - 4.0, acy)),
        ("right", (artboard.x + artboard.width - 4.0, acy), (artboard.x + artboard.width + 4.0, acy)),
    ];
    for (edge, (ix, iy), (ox, oy)) in art_edges {
        let inside_px = sample_pixel(&img, ix, iy, scale_x, scale_y);
        let outside_px = sample_pixel(&img, ox, oy, scale_x, scale_y);
        let dist = color_distance(inside_px, outside_px);
        assert!(
            dist > 80,
            "artboard {edge} border contrast too low: inside={inside_px:?} outside={outside_px:?} dist={dist}"
        );
    }

    // 3b. Selected swatch (#3B82F6 blue) has distinct perimeter border ring vs interior fill
    let s11_center = s11_after.center();
    let s11_interior = sample_pixel(&img, s11_center.0, s11_center.1, scale_x, scale_y);
    let s11_top_border = sample_pixel(&img, s11_center.0, s11_after.y + 1.0, scale_x, scale_y);
    let s11_left_border = sample_pixel(&img, s11_after.x + 1.0, s11_center.1, scale_x, scale_y);
    assert!(
        color_distance(s11_interior, s11_top_border) > 30
            && color_distance(s11_interior, s11_left_border) > 30,
        "selected swatch border ring not distinct: interior={s11_interior:?} top={s11_top_border:?} left={s11_left_border:?}"
    );

    // 3c. Selected paper-dot-0 (white paper with accent border_2) has distinct border vs interior
    let dot0 = bounds_of(&page, "paper-dot-0")?;
    let d0_center = dot0.center();
    let d0_interior = sample_pixel(&img, d0_center.0, d0_center.1, scale_x, scale_y);
    let d0_top_border = sample_pixel(&img, d0_center.0, dot0.y + 1.0, scale_x, scale_y);
    assert!(
        color_distance(d0_interior, d0_top_border) > 30,
        "selected paper dot border not distinct: interior={d0_interior:?} border={d0_top_border:?}"
    );

    session.shutdown();
    Ok(())
}

