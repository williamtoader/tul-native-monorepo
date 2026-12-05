use std::time::Duration;

use libdevtuls::{
    expect, AssertionKind, LaunchConfig, LocatorQuery, Page, SandboxSession, TestScript, TestStep,
};

fn launch_tul_paint() -> Result<SandboxSession, String> {
    let bin = env!("CARGO_BIN_EXE_tul-paint");
    SandboxSession::launch(
        LaunchConfig::binary(bin)
            .with_viewport(1440.0, 920.0)
            .with_startup_timeout(Duration::from_secs(20))
            .with_default_timeout(Duration::from_secs(6)),
    )
}

fn drag_on_artboard(
    page: &Page<'_>,
    x0_frac: f32,
    y0_frac: f32,
    x1_frac: f32,
    y1_frac: f32,
) -> Result<(), String> {
    let artboard = expect(page.get_by_id("paint-artboard")).to_be_visible()?;
    let b = artboard.bounds;
    let from = (b.x + b.width * x0_frac, b.y + b.height * y0_frac);
    let to = (b.x + b.width * x1_frac, b.y + b.height * y1_frac);
    page.drag_points(from, to, 10)?;
    Ok(())
}

#[test]
fn paint_startup_layout_tool_switching_and_shortcuts() -> Result<(), String> {
    let session = launch_tul_paint()?;
    let page = session.page();

    // Verify initial studio state
    expect(page.get_by_id("paint-artboard")).to_be_visible()?;
    expect(page.get_by_id("paint-active-tool")).to_contain_text("Brush")?;
    expect(page.get_by_id("paint-tool-size")).to_contain_text("6 px")?;
    expect(page.get_by_id("paint-tool-opacity")).to_contain_text("100%")?;
    expect(page.get_by_id("paint-canvas-size")).to_contain_text("960 × 640 px")?;
    expect(page.get_by_id("paint-active-layer")).to_contain_text("Layer 1")?;
    expect(page.get_by_id("layers-count")).to_contain_text("1")?;
    expect(page.get_by_id("paint-unsaved-tag")).to_be_hidden()?;
    expect(page.get_by_id("paint-opt-undo")).to_be_disabled()?;
    expect(page.get_by_id("paint-opt-redo")).to_be_disabled()?;

    // Verify toolstrip buttons switch active tool and contextual options
    page.get_by_id("strip-tool-Rectangle").click()?;
    expect(page.get_by_id("paint-active-tool")).to_contain_text("Rectangle")?;
    expect(page.get_by_id("paint-opt-filled")).to_be_visible()?;

    page.get_by_id("strip-tool-Ellipse").click()?;
    expect(page.get_by_id("paint-active-tool")).to_contain_text("Ellipse")?;
    expect(page.get_by_id("paint-opt-filled")).to_be_visible()?;

    page.get_by_id("strip-tool-Line").click()?;
    expect(page.get_by_id("paint-active-tool")).to_contain_text("Line")?;
    expect(page.get_by_id("paint-opt-filled")).to_be_hidden()?;

    page.get_by_id("strip-tool-Fill Layer").click()?;
    expect(page.get_by_id("paint-active-tool")).to_contain_text("Fill Layer")?;

    page.get_by_id("strip-tool-Eyedropper").click()?;
    expect(page.get_by_id("paint-active-tool")).to_contain_text("Eyedropper")?;
    expect(page.get_by_id("paint-opt-auto-ret")).to_be_visible()?;

    page.get_by_id("strip-tool-Pencil").click()?;
    expect(page.get_by_id("paint-active-tool")).to_contain_text("Pencil")?;

    page.get_by_id("strip-tool-Eraser").click()?;
    expect(page.get_by_id("paint-active-tool")).to_contain_text("Eraser")?;

    // Focus the canvas cleanly (using Eyedropper click on blank canvas without creating dirty stroke)
    page.get_by_id("strip-tool-Eyedropper").click()?;
    let artboard = expect(page.get_by_id("paint-artboard")).to_be_visible()?;
    let (cx, cy) = artboard.bounds.center();
    page.click_point(cx, cy)?;

    // Test keyboard tool & brush size shortcuts (R, O, B, ], [)
    page.press("r")?;
    expect(page.get_by_id("paint-active-tool")).to_contain_text("Rectangle")?;

    page.press("o")?;
    expect(page.get_by_id("paint-active-tool")).to_contain_text("Ellipse")?;

    page.press("b")?;
    expect(page.get_by_id("paint-active-tool")).to_contain_text("Brush")?;

    page.press("]")?;
    expect(page.get_by_id("paint-tool-size")).to_contain_text("8 px")?;

    page.press("[")?;
    expect(page.get_by_id("paint-tool-size")).to_contain_text("6 px")?;

    session.shutdown();
    assert!(!session.is_child_alive());
    Ok(())
}

#[test]
fn paint_drawing_strokes_shapes_fill_undo_redo_and_history_jump() -> Result<(), String> {
    let session = launch_tul_paint()?;
    let page = session.page();

    expect(page.get_by_id("paint-artboard")).to_be_visible()?;
    expect(page.get_by_id("layer-clear")).to_be_disabled()?;

    let before_png = page.screenshot_png()?;
    assert!(before_png.starts_with(b"\x89PNG\r\n\x1a\n"));

    // 1. Draw a freehand brush stroke across the artboard
    drag_on_artboard(&page, 0.2, 0.25, 0.75, 0.35)?;
    expect(page.get_by_id("paint-unsaved-tag")).to_contain_text("Unsaved")?;
    expect(page.get_by_id("paint-opt-undo")).to_be_enabled()?;
    expect(page.get_by_id("paint-opt-redo")).to_be_disabled()?;
    expect(page.get_by_id("layer-clear")).to_be_enabled()?;

    let after_stroke_png = page.screenshot_png()?;
    assert_ne!(
        before_png, after_stroke_png,
        "Drawing a brush stroke should change rendered canvas pixels"
    );

    // 2. Switch to Rectangle, enable Fill, and drag a filled rectangle
    page.get_by_id("strip-tool-Rectangle").click()?;
    page.get_by_id("paint-opt-filled").click()?;
    expect(page.get_by_id("paint-opt-filled")).to_be_checked()?;
    drag_on_artboard(&page, 0.25, 0.45, 0.65, 0.75)?;

    // 3. Switch to Fill Layer and click inside the artboard
    page.get_by_id("strip-tool-Fill Layer").click()?;
    let artboard = expect(page.get_by_id("paint-artboard")).to_be_visible()?;
    let (cx, cy) = artboard.bounds.center();
    page.click_point(cx, cy)?;

    // 4. Open History tab and verify all 4 history entries (New Canvas + 3 edits)
    page.get_by_text_exact("History").first().click()?;
    expect(page.get_by_id("history-count")).to_contain_text("4")?;
    expect(page.get_by_id("history-step-1")).to_contain_text("Brush stroke")?;
    expect(page.get_by_id("history-step-2")).to_contain_text("Rectangle")?;
    expect(page.get_by_id("history-step-3")).to_contain_text("Fill layer")?;

    // 5. Undo and Redo via History panel buttons
    page.get_by_id("history-undo-btn").click()?;
    expect(page.get_by_id("history-redo-btn")).to_be_enabled()?;
    expect(page.get_by_id("paint-opt-redo")).to_be_enabled()?;

    page.get_by_id("history-redo-btn").click()?;
    expect(page.get_by_id("history-redo-btn")).to_be_disabled()?;

    // 6. Jump directly back to initial clean state (#0 New Canvas)
    page.get_by_id("history-step-0").click()?;
    expect(page.get_by_id("paint-unsaved-tag")).to_be_hidden()?;
    expect(page.get_by_id("paint-opt-undo")).to_be_disabled()?;
    expect(page.get_by_id("paint-opt-redo")).to_be_enabled()?;

    session.shutdown();
    Ok(())
}

#[test]
fn paint_layers_add_duplicate_reorder_visibility_rename_clear_and_delete() -> Result<(), String> {
    let session = launch_tul_paint()?;
    let page = session.page();

    // Initial layer state
    expect(page.get_by_id("layers-count")).to_contain_text("1")?;
    expect(page.get_by_id("paint-active-layer")).to_contain_text("Layer 1")?;
    expect(page.get_by_id("layer-delete")).to_be_disabled()?;
    expect(page.get_by_id("layer-up")).to_be_disabled()?;
    expect(page.get_by_id("layer-down")).to_be_disabled()?;

    // Add Layer 2
    page.get_by_id("layer-add").click()?;
    expect(page.get_by_id("layers-count")).to_contain_text("2")?;
    expect(page.get_by_id("paint-active-layer")).to_contain_text("Layer 2")?;
    expect(page.get_by_id("layer-delete")).to_be_enabled()?;
    expect(page.get_by_id("layer-down")).to_be_enabled()?;
    expect(page.get_by_id("layer-up")).to_be_disabled()?;

    // Toggle Layer 2 visibility -> Hidden badge appears, toggle back -> disappears
    page.get_by_id("layer-vis-2").click()?;
    expect(page.get_by_id("paint-layer-hidden-tag")).to_contain_text("Hidden")?;
    page.get_by_id("layer-vis-2").click()?;
    expect(page.get_by_id("paint-layer-hidden-tag")).to_be_hidden()?;

    // Reorder Layer 2 down and back up
    page.get_by_id("layer-down").click()?;
    expect(page.get_by_id("layer-up")).to_be_enabled()?;
    expect(page.get_by_id("layer-down")).to_be_disabled()?;
    page.get_by_id("layer-up").click()?;
    expect(page.get_by_id("layer-up")).to_be_disabled()?;
    expect(page.get_by_id("layer-down")).to_be_enabled()?;

    // Duplicate Layer 2 -> creates Layer 2 copy (id 3)
    page.get_by_id("layer-dup").click()?;
    expect(page.get_by_id("layers-count")).to_contain_text("3")?;
    expect(page.get_by_id("paint-active-layer")).to_contain_text("Layer 2 copy")?;

    // Double-click Layer 3 row to rename inline
    page.get_by_id("paint-layer-row-3").double_click()?;
    expect(page.get_by_id("layer-rename-input")).to_be_visible()?;
    page.get_by_id("layer-rename-input").fill("Highlights")?;
    page.press("enter")?;
    expect(page.get_by_id("paint-active-layer")).to_contain_text("Highlights")?;

    // Draw on Highlights layer, then clear it
    drag_on_artboard(&page, 0.3, 0.3, 0.7, 0.7)?;
    expect(page.get_by_id("layer-clear")).to_be_enabled()?;
    page.get_by_id("layer-clear").click()?;
    expect(page.get_by_id("layer-clear")).to_be_disabled()?;

    // Delete layers back down to 1
    page.get_by_id("layer-delete").click()?;
    expect(page.get_by_id("layers-count")).to_contain_text("2")?;
    page.get_by_id("layer-delete").click()?;
    expect(page.get_by_id("layers-count")).to_contain_text("1")?;
    expect(page.get_by_id("layer-delete")).to_be_disabled()?;

    session.shutdown();
    Ok(())
}

#[test]
fn paint_colors_swatches_hex_swap_reset_paper_and_zoom_resize() -> Result<(), String> {
    let session = launch_tul_paint()?;
    let page = session.page();

    // Initial primary color is #EF4444
    expect(page.get_by_id("colors-hex-input")).to_contain_text("#EF4444")?;

    // Click blue quick swatch (index 11 = 0x3b82f6)
    page.get_by_id("paint-swatch-11").click()?;
    expect(page.get_by_id("colors-hex-input")).to_contain_text("#3B82F6")?;

    // Enter custom hex color and press Enter
    page.get_by_id("colors-hex-input").fill("#22c55e")?;
    page.press("enter")?;
    expect(page.get_by_id("colors-hex-input")).to_contain_text("#22C55E")?;

    // Swap FG/BG -> swaps to white #FFFFFF, then swap back -> #22C55E
    page.get_by_id("colors-swap-btn").click()?;
    expect(page.get_by_id("colors-hex-input")).to_contain_text("#FFFFFF")?;
    page.get_by_id("colors-swap-btn").click()?;
    expect(page.get_by_id("colors-hex-input")).to_contain_text("#22C55E")?;

    // Reset default colors -> #111827
    page.get_by_id("colors-reset-btn").click()?;
    expect(page.get_by_id("colors-hex-input")).to_contain_text("#111827")?;

    // Change canvas paper background to Black (index 3) -> marks document dirty
    page.get_by_id("paper-dot-3").click()?;
    expect(page.get_by_id("paint-unsaved-tag")).to_contain_text("Unsaved")?;

    // Test zoom controls & grid toggle
    page.get_by_id("paint-zoom-reset").click()?;
    expect(page.get_by_id("paint-zoom-readout")).to_contain_text("100%")?;

    page.get_by_id("paint-zoom-in").click()?;
    expect(page.get_by_id("paint-zoom-readout")).to_contain_text("150%")?;

    page.get_by_id("paint-zoom-out").click()?;
    expect(page.get_by_id("paint-zoom-readout")).to_contain_text("100%")?;

    page.get_by_id("paint-opt-grid").click()?;
    page.get_by_id("paint-zoom-fit").click()?;

    // Resize OS window and verify artboard layout remains valid and renders cleanly
    page.resize(1120.0, 720.0)?;
    expect(page.get_by_id("paint-artboard")).to_have_bounds_min(200.0, 150.0)?;

    let png = page.screenshot_png()?;
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
    assert!(png.len() > 100);

    session.shutdown();
    Ok(())
}

#[test]
fn paint_new_canvas_dialog_and_declarative_script_runner() -> Result<(), String> {
    let session = launch_tul_paint()?;
    let page = session.page();

    // Open New Canvas dialog via Cmd/Ctrl+N and wait for its slide-down animation to settle
    page.press("secondary-n")?;
    let mut prev_bounds = expect(page.get_by_id("dlg-preset-1")).to_be_visible()?.bounds;
    for _ in 0..10 {
        std::thread::sleep(Duration::from_millis(60));
        let cur = expect(page.get_by_id("dlg-preset-1")).to_be_visible()?.bounds;
        if (cur.x - prev_bounds.x).abs() < 0.5 && (cur.y - prev_bounds.y).abs() < 0.5 {
            break;
        }
        prev_bounds = cur;
    }

    // Pick 1080×1080 preset and create
    page.get_by_id("dlg-preset-1").click()?;
    page.get_by_id("dlg-create-canvas").click()?;
    expect(page.get_by_id("dlg-create-canvas")).to_be_hidden()?;

    // Active canvas tab should now be the newly created 1080×1080 document
    expect(page.get_by_text_exact("Untitled 2")).to_be_visible()?;
    expect(page.get_by_id("paint-canvas-size")).to_contain_text("1080 × 1080 px")?;

    // Execute a declarative TestScript via SandboxSession::run_script
    let script = TestScript {
        name: "TulPaint Declarative Smoke Flow".to_string(),
        description: "Selects Ellipse, adds a layer, switches swatch, and captures PNG.".to_string(),
        viewport: None,
        steps: vec![
            TestStep::Click {
                locator: LocatorQuery::by_id("strip-tool-Ellipse"),
            },
            TestStep::Assert {
                locator: LocatorQuery::by_id("paint-active-tool"),
                assertion: AssertionKind::ToHaveText {
                    text: "Ellipse".to_string(),
                    exact: false,
                },
            },
            TestStep::Click {
                locator: LocatorQuery::by_id("layer-add"),
            },
            TestStep::Assert {
                locator: LocatorQuery::by_id("layers-count"),
                assertion: AssertionKind::ToHaveText {
                    text: "2".to_string(),
                    exact: false,
                },
            },
            TestStep::Click {
                locator: LocatorQuery::by_id("paint-swatch-8"),
            },
            TestStep::Assert {
                locator: LocatorQuery::by_id("colors-hex-input"),
                assertion: AssertionKind::ToHaveText {
                    text: "#22C55E".to_string(),
                    exact: false,
                },
            },
            TestStep::Screenshot {
                name: Some("tul-paint-ellipse-layer2".to_string()),
            },
        ],
    };

    let trace = session.run_script(&script, None);
    assert!(
        trace.passed,
        "Declarative TulPaint script failed: {:?}",
        trace.steps
    );
    assert!(
        trace
            .steps
            .last()
            .and_then(|s| s.screenshot_png_base64.as_ref())
            .is_some(),
        "Expected screenshot captured on final step"
    );

    session.shutdown();
    Ok(())
}
