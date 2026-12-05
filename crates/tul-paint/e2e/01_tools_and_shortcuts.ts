// TulPaint — Startup Layout, Tool Switching & Shortcuts (TypeScript)
await test("TulPaint — Tools & Shortcuts", async () => {
  await page.resize(1440, 920);
  await expect(page.getById("paint-artboard")).toBeVisible();
  await expect(page.getById("paint-active-tool")).toContainText("Brush");
  await expect(page.getById("paint-tool-size")).toContainText("6 px");
  await expect(page.getById("paint-tool-opacity")).toContainText("100%");
  await expect(page.getById("paint-canvas-size")).toContainText("960 × 640 px");
  await expect(page.getById("paint-active-layer")).toContainText("Layer 1");
  await expect(page.getById("layers-count")).toContainText("1");
  await expect(page.getById("paint-unsaved-tag")).toBeHidden();
  await expect(page.getById("paint-opt-undo")).toBeDisabled();
  await expect(page.getById("paint-opt-redo")).toBeDisabled();

  const toolChecks: Array<[string, string]> = [
    ["strip-tool-Rectangle", "Rectangle"],
    ["strip-tool-Ellipse", "Ellipse"],
    ["strip-tool-Line", "Line"],
    ["strip-tool-Fill Layer", "Fill Layer"],
    ["strip-tool-Eyedropper", "Eyedropper"],
    ["strip-tool-Pencil", "Pencil"],
    ["strip-tool-Eraser", "Eraser"],
  ];

  for (const [id, expected] of toolChecks) {
    await page.getById(id).click();
    await expect(page.getById("paint-active-tool")).toContainText(expected);
  }

  // Focus artboard cleanly using Eyedropper before pressing single-key shortcuts
  await page.getById("strip-tool-Eyedropper").click();
  const b = await page.getById("paint-artboard").bounds();
  await page.clickPoint(b.x + b.width * 0.5, b.y + b.height * 0.5);

  await page.press("r");
  await expect(page.getById("paint-active-tool")).toContainText("Rectangle");

  await page.press("o");
  await expect(page.getById("paint-active-tool")).toContainText("Ellipse");

  await page.press("b");
  await expect(page.getById("paint-active-tool")).toContainText("Brush");

  await page.press("]");
  await expect(page.getById("paint-tool-size")).toContainText("8 px");

  await page.press("[");
  await expect(page.getById("paint-tool-size")).toContainText("6 px");
});
