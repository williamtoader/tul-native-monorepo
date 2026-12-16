// @ts-check

await test("staging and unstaging Cargo.lock updates Staged count in UI", async () => {
  await page.getById("plugin:git-studio-rs:tab-changes").click();
  await page.getById("plugin:git-studio-rs:git-unstage-all").click();
  for (let i = 0; i < 20; i++) {
    const snap = await cmd("plugins.inspect", { plugin_id: "git-studio-rs" });
    if (JSON.stringify(snap.last_ui_tree || {}).includes("Staged (0)")) {
      break;
    }
    await page.waitForTimeout(150);
  }

  await page.getById("plugin:git-studio-rs:stage:Cargo.lock").click();

  let stagedOne = false;
  for (let i = 0; i < 20; i++) {
    const snap = await cmd("plugins.inspect", { plugin_id: "git-studio-rs" });
    if (JSON.stringify(snap.last_ui_tree || {}).includes("Staged (1)")) {
      stagedOne = true;
      break;
    }
    await page.waitForTimeout(150);
  }
  if (!stagedOne) {
    throw new Error("Expected Staged (1) after clicking stage:Cargo.lock");
  }

  await page.getById("plugin:git-studio-rs:unstage:Cargo.lock").click();

  let stagedZero = false;
  for (let i = 0; i < 20; i++) {
    const snap = await cmd("plugins.inspect", { plugin_id: "git-studio-rs" });
    if (JSON.stringify(snap.last_ui_tree || {}).includes("Staged (0)")) {
      stagedZero = true;
      break;
    }
    await page.waitForTimeout(150);
  }
  if (!stagedZero) {
    throw new Error("Expected Staged (0) after clicking unstage:Cargo.lock");
  }
});
