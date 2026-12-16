// @ts-check

await test("git-studio-rs is loaded and opens in a live panel", async () => {
  const list = await cmd("plugins.list");
  const found = (list.plugins || []).find((p) => p.id === "git-studio-rs");
  if (!found) {
    throw new Error("git-studio-rs not found in plugins.list");
  }
  if (!found.panels || !found.panels.includes("git-studio")) {
    throw new Error("git-studio-rs missing 'git-studio' panel");
  }
  if (list.load_errors && list.load_errors["git-studio-rs"]) {
    throw new Error("Unexpected load error: " + list.load_errors["git-studio-rs"]);
  }

  await cmd("settings.open");
  await page.getByText("Plugins", { exact: true }).click();
  await page.getById("plugin-open-git-studio-rs-git-studio").click();

  await expect(page.getById("plugin-panel-git-studio-rs-git-studio")).toBeVisible();

  const snap = await cmd("plugins.inspect", { plugin_id: "git-studio-rs" });
  if (snap.last_error !== null && snap.last_error !== undefined) {
    throw new Error("Plugin reported last_error: " + snap.last_error);
  }
});
