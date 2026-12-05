// TulPaint — Drawing, Shapes, Fill & History Undo/Redo (TypeScript)
await test("TulPaint — Drawing & History", async () => {
  await page.resize(1440, 920);
  await expect(page.getById("paint-artboard")).toBeVisible();
  await expect(page.getById("layer-clear")).toBeDisabled();

  const b = await page.getById("paint-artboard").bounds();

  // 1. Brush stroke
  await page.dragPoints(
    b.x + b.width * 0.2,
    b.y + b.height * 0.25,
    b.x + b.width * 0.75,
    b.y + b.height * 0.35,
    10
  );
  await expect(page.getById("paint-unsaved-tag")).toContainText("Unsaved");
  await expect(page.getById("paint-opt-undo")).toBeEnabled();
  await expect(page.getById("paint-opt-redo")).toBeDisabled();
  await expect(page.getById("layer-clear")).toBeEnabled();

  // 2. Filled Rectangle
  await page.getById("strip-tool-Rectangle").click();
  await page.getById("paint-opt-filled").click();
  await expect(page.getById("paint-opt-filled")).toBeChecked();
  await page.dragPoints(
    b.x + b.width * 0.25,
    b.y + b.height * 0.45,
    b.x + b.width * 0.65,
    b.y + b.height * 0.75,
    10
  );

  // 3. Fill Layer
  await page.getById("strip-tool-Fill Layer").click();
  await page.clickPoint(b.x + b.width * 0.5, b.y + b.height * 0.5);

  // 4. Verify History panel entries and Undo/Redo/Jump
  await page.getByText("History", true).first().click();
  await expect(page.getById("history-count")).toContainText("4");
  await expect(page.getById("history-step-1")).toContainText("Brush stroke");
  await expect(page.getById("history-step-2")).toContainText("Rectangle");
  await expect(page.getById("history-step-3")).toContainText("Fill layer");

  await page.getById("history-undo-btn").click();
  await expect(page.getById("history-redo-btn")).toBeEnabled();
  await expect(page.getById("paint-opt-redo")).toBeEnabled();

  await page.getById("history-redo-btn").click();
  await expect(page.getById("history-redo-btn")).toBeDisabled();

  await page.getById("history-step-0").click();
  await expect(page.getById("paint-unsaved-tag")).toBeHidden();
  await expect(page.getById("paint-opt-undo")).toBeDisabled();
  await expect(page.getById("paint-opt-redo")).toBeEnabled();

  await page.getByText("Layers", true).first().click();
  await page.getById("strip-tool-Brush").click();
  await page.screenshot("tul-paint-history");
});
