// TulDemo — Presets & Tabs (TypeScript)
await test("TulDemo — Presets & Tab Switching", async () => {
  await expect(page.getByText("README.md", true)).toBeVisible();
  await page.getByText("README.md", true).click();

  await expect(page.getById("btn-preset-ide")).toBeVisible();
  await expect(page.getById("btn-preset-dash")).toBeVisible();
  await expect(page.getById("btn-preset-grid")).toBeVisible();

  await page.getById("btn-preset-dash").click();
  await page.waitForTimeout(120);
  await page.screenshot("tul-demo-dashboard-preset");
});
