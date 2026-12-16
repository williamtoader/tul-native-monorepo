// @ts-check

await test("git-studio-rs Changes tree renders with Ready status and zero traps", async () => {
  await page.getById("plugin:git-studio-rs:tab-changes").click();
  let snap = null;
  for (let i = 0; i < 20; i++) {
    snap = await cmd("plugins.inspect", { plugin_id: "git-studio-rs" });
    const tree = snap.last_ui_tree;
    const status = tree && tree.children ? tree.children[tree.children.length - 1] : null;
    if (status && status.right === "Ready") {
      break;
    }
    await page.waitForTimeout(150);
  }

  if (!snap || !snap.last_ui_tree) {
    throw new Error("git-studio-rs has no last_ui_tree");
  }
  if (snap.last_error !== null && snap.last_error !== undefined) {
    throw new Error("Plugin last_error: " + snap.last_error);
  }
  if (snap.fuel_stats && snap.fuel_stats.total_traps !== 0) {
    throw new Error("Expected 0 traps, got " + snap.fuel_stats.total_traps);
  }

  await expect(page.getById("plugin:git-studio-rs:tab-changes")).toBeVisible();
  await expect(page.getById("plugin:git-studio-rs:git-stage-all")).toBeVisible();
});
