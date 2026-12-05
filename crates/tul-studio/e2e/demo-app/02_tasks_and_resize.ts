// Demo App — Tasks & Responsive Resize (TypeScript)
await test("Demo App — Tasks & Responsive Resize", async () => {
  await page.resize(1200, 800);

  for (let i = 0; i < 2; i++) {
    await page.getById("inc-btn").click();
  }
  await expect(page.getById("counter-value")).toContainText("Count: 2");

  const tasks: string[] = ["Inspect tree", "Run TS suite"];
  for (const title of tasks) {
    await page.getById("task-input").fill(title);
    await page.getById("add-task-btn").click();
  }

  await expect(page.getById("task-count")).toContainText("4 tasks");
  await expect(page.getByText("Inspect tree")).toBeVisible();
  await expect(page.getByText("Run TS suite")).toBeVisible();

  await page.resize(820, 620);
  await expect(page.getById("viewport-readout")).toContainText("820x620");
  await page.screenshot("demo-tasks-resized");
});
