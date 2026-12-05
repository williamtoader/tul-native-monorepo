// TulStudio — Dogfood Panels & Script Modes (TypeScript)
await test("TulStudio — Script Mode Toggle & Presets", async () => {
  await expect(page.getByText("Test Script", true)).toBeVisible();
  await page.getByText("Test Script", true).click();

  await expect(page.getById("script-mode-ts")).toBeVisible();
  await expect(page.getById("script-mode-json")).toBeVisible();
  await expect(page.getById("script-open-folder-btn")).toBeVisible();
  await expect(page.getById("script-run-btn")).toBeVisible();

  await page.getById("script-mode-json").click();
  await expect(page.getById("script-apply-json-btn")).toBeVisible();

  await page.getById("script-mode-ts").click();
  await expect(page.getById("ts-preset-1")).toBeVisible();
  await page.getById("ts-preset-1").click();

  await page.resize(1280, 820);
  await page.screenshot("tul-studio-dogfood");
});
