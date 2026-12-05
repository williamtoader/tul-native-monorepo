// TulPaint — Bounding Boxes, Margins, Padding & Borders (TypeScript)

interface BoxRect {
  x: number;
  y: number;
  width: number;
  height: number;
}

function assertApprox(actual: number, expected: number, tol: number, label: string): void {
  const diff = Math.abs(actual - expected);
  if (diff > tol) {
    throw new Error(`${label}: expected ${expected} ± ${tol}, got ${actual.toFixed(2)}`);
  }
}

function assertBetween(actual: number, min: number, max: number, label: string): void {
  if (actual < min || actual > max) {
    throw new Error(`${label}: expected in [${min}, ${max}], got ${actual.toFixed(2)}`);
  }
}

function assertNoOverlap(a: BoxRect, b: BoxRect, label: string): void {
  const sepX = a.x + a.width <= b.x + 0.5 || b.x + b.width <= a.x + 0.5;
  const sepY = a.y + a.height <= b.y + 0.5 || b.y + b.height <= a.y + 0.5;
  if (!sepX && !sepY) {
    throw new Error(
      `${label}: overlapping rects A=${JSON.stringify(a)} B=${JSON.stringify(b)}`
    );
  }
}

function assertInside(child: BoxRect, parent: BoxRect, label: string): void {
  const tol = 1.0;
  if (
    child.x < parent.x - tol ||
    child.y < parent.y - tol ||
    child.x + child.width > parent.x + parent.width + tol ||
    child.y + child.height > parent.y + parent.height + tol
  ) {
    throw new Error(
      `${label}: child ${JSON.stringify(child)} escapes parent ${JSON.stringify(parent)}`
    );
  }
}

await test("TulPaint — Bounding Boxes, Margins, Padding & Borders", async () => {
  await page.resize(1440, 920);
  await page.getByText("Layers", true).first().click();

  const panelIds = [
    "tul-paint-toolstrip",
    "paint-options-bar",
    "paint-canvas-viewport",
    "paint-artboard",
    "paint-status-bar",
    "tul-paint-colors-scroll",
    "tul-paint-layers-scroll",
  ];
  for (const id of panelIds) {
    await expect(page.getById(id)).toBeVisible();
  }

  const snap = await page.snapshot();
  const winBox: BoxRect = { x: 0, y: 0, width: snap.window.width, height: snap.window.height };

  const toolstrip = await page.getById("tul-paint-toolstrip").bounds();
  const optionsBar = await page.getById("paint-options-bar").bounds();
  const viewport = await page.getById("paint-canvas-viewport").bounds();
  const artboard = await page.getById("paint-artboard").bounds();
  const statusBar = await page.getById("paint-status-bar").bounds();
  const colors = await page.getById("tul-paint-colors-scroll").bounds();
  const layers = await page.getById("tul-paint-layers-scroll").bounds();

  // 1. Bounding Boxes & Spatial Containment
  for (const [name, box] of [
    ["toolstrip", toolstrip],
    ["optionsBar", optionsBar],
    ["viewport", viewport],
    ["artboard", artboard],
    ["statusBar", statusBar],
    ["colors", colors],
    ["layers", layers],
  ] as Array<[string, BoxRect]>) {
    expect(box.width).toBeGreaterThan(0);
    expect(box.height).toBeGreaterThan(0);
    assertInside(box, winBox, `${name} within window`);
  }

  assertApprox(toolstrip.width, 56, 4, "toolstrip fixed width");
  assertInside(artboard, viewport, "artboard inside viewport");

  assertNoOverlap(toolstrip, optionsBar, "toolstrip vs optionsBar");
  assertNoOverlap(toolstrip, viewport, "toolstrip vs viewport");
  assertNoOverlap(toolstrip, statusBar, "toolstrip vs statusBar");
  assertNoOverlap(optionsBar, colors, "optionsBar vs colors");
  assertNoOverlap(viewport, colors, "viewport vs colors");
  assertNoOverlap(viewport, layers, "viewport vs layers");
  assertNoOverlap(colors, layers, "colors vs layers");

  expect(toolstrip.x + toolstrip.width <= viewport.x + 1).toBeTruthy();
  expect(viewport.x + viewport.width <= colors.x + 1).toBeTruthy();
  expect(colors.y + colors.height <= layers.y + 1).toBeTruthy();

  // 2. Container Padding Insets
  const brushBtn = await page.getById("strip-tool-Brush").bounds();
  assertInside(brushBtn, toolstrip, "Brush button inside toolstrip");
  assertApprox(brushBtn.y - toolstrip.y, 8, 2, "toolstrip top padding");
  const brushPadL = brushBtn.x - toolstrip.x;
  const brushPadR = toolstrip.x + toolstrip.width - (brushBtn.x + brushBtn.width);
  assertBetween(brushPadL, 5, 20, "toolstrip left padding");
  assertApprox(brushPadL, brushPadR, 2, "toolstrip horizontal padding symmetry");

  const activeTool = await page.getById("paint-active-tool").bounds();
  const redoBtn = await page.getById("paint-opt-redo").bounds();
  assertInside(activeTool, optionsBar, "activeTool inside optionsBar");
  assertInside(redoBtn, optionsBar, "redoBtn inside optionsBar");
  assertApprox(activeTool.x - optionsBar.x, 10, 2, "optionsBar left padding");
  assertApprox(
    optionsBar.x + optionsBar.width - (redoBtn.x + redoBtn.width),
    10,
    2,
    "optionsBar right padding"
  );
  assertBetween(activeTool.y - optionsBar.y, 2, 12, "optionsBar top padding");

  const zoomFit = await page.getById("paint-zoom-fit").bounds();
  assertInside(zoomFit, statusBar, "zoomFit inside statusBar");
  assertApprox(
    statusBar.x + statusBar.width - (zoomFit.x + zoomFit.width),
    10,
    2,
    "statusBar right padding"
  );
  assertBetween(zoomFit.y - statusBar.y, 1, 10, "statusBar top padding");

  const swatch0 = await page.getById("paint-swatch-0").bounds();
  const swatch3 = await page.getById("paint-swatch-3").bounds();
  assertApprox(swatch0.x - colors.x, 10, 2, "colors left padding");
  assertApprox(
    colors.x + colors.width - (swatch3.x + swatch3.width),
    10,
    2,
    "colors right padding"
  );

  const initialLayerRow = snap.elements.find((e: any) => e.id.startsWith("paint-layer-row-"));
  if (!initialLayerRow) {
    throw new Error("Expected at least one paint-layer-row-* element");
  }
  const layerRow1: BoxRect = initialLayerRow.bounds;
  assertInside(layerRow1, layers, "layerRow1 inside layers scroll");
  assertApprox(layerRow1.x - layers.x, 8, 2, "layers left padding");
  assertApprox(
    layers.x + layers.width - (layerRow1.x + layerRow1.width),
    8,
    2,
    "layers right padding"
  );
  assertApprox(layerRow1.y - layers.y, 8, 2, "layers top padding");

  // 3. Sibling Margins & Grid Gaps
  const pencilBtn = await page.getById("strip-tool-Pencil").bounds();
  const eraserBtn = await page.getById("strip-tool-Eraser").bounds();
  const lineBtn = await page.getById("strip-tool-Line").bounds();
  const intraGap1 = pencilBtn.y - (brushBtn.y + brushBtn.height);
  const intraGap2 = eraserBtn.y - (pencilBtn.y + pencilBtn.height);
  const dividerGap = lineBtn.y - (eraserBtn.y + eraserBtn.height);
  assertApprox(intraGap1, 4, 2, "toolstrip intra-group gap 1");
  assertApprox(intraGap2, 4, 2, "toolstrip intra-group gap 2");
  assertApprox(dividerGap, 13, 3, "toolstrip inter-group divider gap");
  expect(dividerGap > intraGap1 + 4).toBeTruthy();

  // Swatch grid 4x4 (gap 5px)
  const grid: BoxRect[][] = [];
  for (let r = 0; r < 4; r++) {
    const row: BoxRect[] = [];
    for (let c = 0; c < 4; c++) {
      row.push(await page.getById(`paint-swatch-${r * 4 + c}`).bounds());
    }
    grid.push(row);
  }
  for (let r = 0; r < 4; r++) {
    for (let c = 0; c < 4; c++) {
      assertApprox(grid[r][c].height, 24, 1.5, `swatch[${r},${c}] height`);
      if (c > 0) {
        assertApprox(
          grid[r][c].x - (grid[r][c - 1].x + grid[r][c - 1].width),
          5,
          2,
          `swatch[${r},${c}] horizontal gap`
        );
      }
      if (r > 0) {
        assertApprox(
          grid[r][c].y - (grid[r - 1][c].y + grid[r - 1][c].height),
          5,
          2,
          `swatch[${r},${c}] vertical gap`
        );
      }
    }
  }

  // Paper dots spacing
  const dot0 = await page.getById("paper-dot-0").bounds();
  const dot1 = await page.getById("paper-dot-1").bounds();
  const dot2 = await page.getById("paper-dot-2").bounds();
  const dot3 = await page.getById("paper-dot-3").bounds();
  const dots = [dot0, dot1, dot2, dot3];
  for (let i = 0; i < dots.length; i++) {
    assertApprox(dots[i].width, 20, 1.5, `paper-dot-${i} width`);
    assertApprox(dots[i].height, 20, 1.5, `paper-dot-${i} height`);
    if (i > 0) {
      assertApprox(dots[i].x - (dots[i - 1].x + dots[i - 1].width), 6, 2, `paper-dot gap ${i}`);
      assertApprox(dots[i].y, dots[0].y, 1.5, `paper-dot-${i} y alignment`);
    }
  }

  // Slider thumb clearance & gap to value readout
  const sizeWrap = await page.getById("paint-size-slider-wrap").bounds();
  const sizeVal = await page.getById("paint-tool-size").bounds();
  assertNoOverlap(sizeWrap, sizeVal, "size slider wrap vs size readout");
  assertApprox(sizeWrap.width, 116, 1.5, "size slider wrap width");
  assertApprox(sizeVal.x - (sizeWrap.x + sizeWrap.width), 6, 2, "size slider wrap->value gap");

  const opWrap = await page.getById("paint-opacity-slider-wrap").bounds();
  const opVal = await page.getById("paint-tool-opacity").bounds();
  assertNoOverlap(opWrap, opVal, "opacity slider wrap vs opacity readout");
  assertApprox(opWrap.width, 104, 1.5, "opacity slider wrap width");
  assertApprox(opVal.x - (opWrap.x + opWrap.width), 6, 2, "opacity slider wrap->value gap");

  const layerOpWrap = await page.getById("layer-opacity-slider-wrap").bounds();
  const layerOpVal = await page.getById("layer-opacity-value").bounds();
  assertNoOverlap(layerOpWrap, layerOpVal, "layer opacity slider wrap vs readout");
  assertApprox(
    layerOpVal.x - (layerOpWrap.x + layerOpWrap.width),
    8,
    2,
    "layer opacity slider wrap->value gap"
  );

  // Layer rows gap
  await page.getById("layer-add").click();
  await expect(page.getById("layers-count")).toContainText("2");
  const snapTwoLayers = await page.snapshot();
  const layerRows: BoxRect[] = snapTwoLayers.elements
    .filter((e: any) => e.id.startsWith("paint-layer-row-"))
    .map((e: any) => e.bounds)
    .sort((a: BoxRect, b: BoxRect) => a.y - b.y);
  expect(layerRows.length).toBe(2);
  const rowTop = layerRows[0];
  const rowBot = layerRows[1];
  assertApprox(rowBot.y - (rowTop.y + rowTop.height), 4, 2, "layer row vertical gap");
  assertApprox(rowTop.x, rowBot.x, 1, "layer row x alignment");
  assertApprox(rowTop.width, rowBot.width, 1, "layer row width match");
  await page.getById("layer-delete").click();

  // 4. Borders: flush seams & border-box stability on selection
  assertApprox(optionsBar.y + optionsBar.height, viewport.y, 1.5, "optionsBar-viewport seam");
  assertApprox(viewport.y + viewport.height, statusBar.y, 1.5, "viewport-statusBar seam");

  await page.getById("paint-swatch-0").click();
  const s11Before = await page.getById("paint-swatch-11").bounds();
  const s12Before = await page.getById("paint-swatch-12").bounds();
  await page.getById("paint-swatch-11").click();
  const s11After = await page.getById("paint-swatch-11").bounds();
  const s12After = await page.getById("paint-swatch-12").bounds();
  assertApprox(s11After.width, s11Before.width, 0.5, "selected swatch width stability");
  assertApprox(s11After.height, s11Before.height, 0.5, "selected swatch height stability");
  assertApprox(s12After.x, s12Before.x, 0.5, "neighbor swatch x stability");

  await page.getById("paper-dot-0").click();
  const d3Before = await page.getById("paper-dot-3").bounds();
  await page.getById("paper-dot-3").click();
  const d3After = await page.getById("paper-dot-3").bounds();
  assertApprox(d3After.width, d3Before.width, 0.5, "selected paper dot width stability");
  assertApprox(d3After.height, d3Before.height, 0.5, "selected paper dot height stability");

  // 5. Responsive Resize + Fit to Viewport
  await page.resize(1120, 720);
  await page.getById("paint-zoom-fit").click();
  const snapSmall = await page.snapshot();
  const winSmall: BoxRect = {
    x: 0,
    y: 0,
    width: snapSmall.window.width,
    height: snapSmall.window.height,
  };
  const vpSmall = await page.getById("paint-canvas-viewport").bounds();
  const artSmall = await page.getById("paint-artboard").bounds();
  const sbSmall = await page.getById("paint-status-bar").bounds();
  assertInside(vpSmall, winSmall, "resized viewport inside window");
  assertInside(artSmall, vpSmall, "resized artboard inside viewport");
  assertInside(sbSmall, winSmall, "resized statusBar inside window");
  await expect(page.getById("paint-artboard")).toHaveBoundsMin(200, 150);
});

