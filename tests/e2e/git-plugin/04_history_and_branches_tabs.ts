// @ts-check

await test("History and Branches tabs switch cleanly", async () => {
  await page.getById("plugin:git-studio-rs:tab-history").click();
  await page.waitForTimeout(150);

  const histSnap = await cmd("plugins.inspect", { plugin_id: "git-studio-rs" });
  if (histSnap.last_error !== null && histSnap.last_error !== undefined) {
    throw new Error("History tab error: " + histSnap.last_error);
  }

  await page.getById("plugin:git-studio-rs:tab-branches").click();
  await page.waitForTimeout(150);
  const brSnap = await cmd("plugins.inspect", { plugin_id: "git-studio-rs" });
  const brJson = JSON.stringify(brSnap.last_ui_tree || {});
  if (!brJson.includes('"current"')) {
    throw new Error("Expected 'current' branch badge in Branches tab");
  }

  await page.getById("plugin:git-studio-rs:tab-changes").click();
  await expect(page.getById("plugin:git-studio-rs:git-stage-all")).toBeVisible();
});
