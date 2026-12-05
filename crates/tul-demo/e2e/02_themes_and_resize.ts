// TulDemo — Themes & Responsive Resize (TypeScript)
await test("TulDemo — Themes & Resize", async () => {
  await expect(page.getByText("Industrial Graphite", true)).toBeVisible();
  await page.getByText("Industrial Graphite", true).click();
  await page.waitForTimeout(80);

  await expect(page.getByText("Orbit Workstation", true)).toBeVisible();
  await page.getByText("Orbit Workstation", true).click();

  await page.resize(1040, 720);
  await expect(page.getByText("README.md", true)).toBeVisible();
  await page.screenshot("tul-demo-resized");
});
