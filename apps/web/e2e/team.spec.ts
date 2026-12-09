import { expect, test } from "@playwright/test";

import {
  PASSWORD,
  input,
  invite,
  linkFromEmail,
  otherBrowser,
  uniqueEmail,
  verifiedOwner,
} from "./helpers";

test("an owner changes a member's role, deactivates them and sees it in Activity", async ({
  page,
  browser,
}) => {
  const business = `Team Duka ${Date.now()}`;
  await verifiedOwner(page, business);
  const staff = uniqueEmail("staff");
  await invite(page, staff);

  const member = await otherBrowser(browser);
  await member.goto(await linkFromEmail(staff, "invited you"));
  await input(member, "Your name").fill("Otieno");
  await input(member, "Choose a password").fill(PASSWORD);
  await member.getByRole("button", { name: `Join ${business}` }).click();
  await expect(member.getByText("You are signed in as Agent.")).toBeVisible();

  // Promote to supervisor.
  await page.reload();
  await page.getByRole("combobox", { name: "Role for Otieno" }).click();
  await page.getByRole("option", { name: "Supervisor" }).click();
  await expect(page.getByRole("combobox", { name: "Role for Otieno" })).toContainText("Supervisor");
  await member.reload();
  await expect(member.getByText("You are signed in as Supervisor.")).toBeVisible();

  // Deactivate, after confirming: they lose the workspace at once.
  await page.getByRole("button", { name: "Deactivate Otieno" }).click();
  await page.getByRole("button", { name: "Yes, deactivate" }).click();
  const members = page.getByRole("list", { name: "Members" });
  await expect(members.getByText("Deactivated")).toBeVisible();
  await member.reload();
  await expect(member.getByText("No workspace selected")).toBeVisible();

  // The owner can't demote themselves, the last owner.
  await expect(page.getByRole("combobox", { name: "Role for Team Owner" })).toBeHidden();

  await page.getByRole("link", { name: "Activity" }).click();
  const activity = page.getByRole("list", { name: "Activity" });
  await expect(activity).toContainText("deactivated Otieno");
  await expect(activity).toContainText("changed Otieno's role from Agent to Supervisor");
  await expect(activity).toContainText(`invited ${staff} as Agent`);
  await expect(activity).toContainText(`created the workspace ${business}`);
});
