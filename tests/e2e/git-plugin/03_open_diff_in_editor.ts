// @ts-check

await test("clicking Diff opens colored .diff in main FileEditorPanel", async () => {
  await page.getById("plugin:git-studio-rs:tab-changes").click();
  for (let i = 0; i < 20; i++) {
    const snap = await cmd("plugins.inspect", { plugin_id: "git-studio-rs" });
    const tree = snap.last_ui_tree;
    const status = tree && tree.children ? tree.children[tree.children.length - 1] : null;
    if (status && status.right === "Ready") {
      break;
    }
    await page.waitForTimeout(150);
  }
  await page.getById("plugin:git-studio-rs:diff:Cargo.lock").click();

  let activePath = "";
  for (let i = 0; i < 20; i++) {
    const st = await state("studio");
    activePath = st && st.active_file_path ? st.active_file_path : "";
    if (activePath.endsWith(".diff")) {
      break;
    }
    await page.waitForTimeout(150);
  }

  if (!activePath.endsWith(".diff")) {
    throw new Error("Expected active_file_path to end with .diff, got: " + activePath);
  }
});
