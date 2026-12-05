// TulPaint — Layers, Colors, Paper & Zoom Resize (TypeScript)
await test("TulPaint — Layers & Colors", async () => {
  await page.resize(1440, 920);
  await page.getByText("Layers", true).first().click();
  await expect(page.getById("layers-count")).toContainText("1");
  await expect(page.getById("paint-active-layer")).toContainText("Layer 1");
  await expect(page.getById("layer-delete")).toBeDisabled();

  // Add, toggle visibility, reorder, duplicate, inline rename, delete
  await page.getById("layer-add").click();
  await expect(page.getById("layers-count")).toContainText("2");
  await expect(page.getById("paint-active-layer")).toContainText("Layer 2");

  await page.getById("layer-vis-2").click();
  await expect(page.getById("paint-layer-hidden-tag")).toContainText("Hidden");
  await page.getById("layer-vis-2").click();
  await expect(page.getById("paint-layer-hidden-tag")).toBeHidden();

  await page.getById("layer-down").click();
  await expect(page.getById("layer-up")).toBeEnabled();
  await page.getById("layer-up").click();
  await expect(page.getById("layer-up")).toBeDisabled();

  await page.getById("layer-dup").click();
  await expect(page.getById("layers-count")).toContainText("3");
  await expect(page.getById("paint-active-layer")).toContainText("Layer 2 copy");

  await page.getById("paint-layer-row-3").doubleClick();
  await expect(page.getById("layer-rename-input")).toBeVisible();
  await page.getById("layer-rename-input").fill("Highlights");
  await page.press("enter");
  await expect(page.getById("paint-active-layer")).toContainText("Highlights");

  await page.getById("layer-delete").click();
  await page.getById("layer-delete").click();
  await expect(page.getById("layers-count")).toContainText("1");

  // Swatches, hex input, swap, reset, paper dot, zoom, resize
  await page.getById("paint-swatch-11").click();
  await expect(page.getById("colors-hex-input")).toContainText("#3B82F6");

  await page.getById("colors-hex-input").fill("#22c55e");
  await page.press("enter");
  await expect(page.getById("colors-hex-input")).toContainText("#22C55E");

  await page.getById("colors-swap-btn").click();
  await expect(page.getById("colors-hex-input")).toContainText("#FFFFFF");
  await page.getById("colors-swap-btn").click();
  await expect(page.getById("colors-hex-input")).toContainText("#22C55E");

  await page.getById("colors-reset-btn").click();
  await expect(page.getById("colors-hex-input")).toContainText("#111827");

  await page.getById("paper-dot-3").click();
  await expect(page.getById("paint-unsaved-tag")).toContainText("Unsaved");

  await page.getById("paint-zoom-reset").click();
  await expect(page.getById("paint-zoom-readout")).toContainText("100%");
  await page.getById("paint-zoom-in").click();
  await expect(page.getById("paint-zoom-readout")).toContainText("150%");
  await page.getById("paint-zoom-out").click();
  await expect(page.getById("paint-zoom-readout")).toContainText("100%");

  await page.getById("paint-opt-grid").click();
  await page.getById("paint-zoom-fit").click();
  await page.resize(1120, 720);
  await expect(page.getById("paint-artboard")).toHaveBoundsMin(200, 150);
  await page.screenshot("tul-paint-layers-colors");
});
