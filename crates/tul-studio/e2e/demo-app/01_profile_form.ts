// Demo App — Profile Form Flow (TypeScript)
interface Profile {
  name: string;
  email: string;
}

const profile: Profile = {
  name: "Ada Lovelace",
  email: "ada@analytical.org",
};

await test("Demo App — Profile Form Flow", async () => {
  await page.resize(1100, 760);
  await expect(page.getById("submit-btn")).toBeDisabled();

  console.log("Filling profile form for", profile.name);
  await page.getById("name-input").fill(profile.name);
  await page.getById("email-input").fill(profile.email);
  await page.getById("terms-checkbox").click();

  await expect(page.getById("terms-checkbox")).toBeChecked();
  await expect(page.getById("submit-btn")).toBeEnabled();

  await page.getById("submit-btn").click();
  await expect(page.getById("status-banner")).toContainText(
    `Saved ${profile.name} (${profile.email})`
  );
  await page.screenshot("demo-profile-submitted");
});
