import { expect, test, type Page } from "@playwright/test";

import {
  PASSWORD,
  input,
  linkFromEmail,
  logIn,
  otherBrowser,
  signUp,
  uniqueEmail,
} from "./helpers";

/** Signs up an owner, confirms their email and returns to the home page. */
async function verifiedOwner(page: Page, business: string) {
  const email = uniqueEmail("owner");
  await signUp(page, "Team Owner", email, business);
  await page.goto(await linkFromEmail(email, "Confirm your email"));
  await expect(page.getByText("Email confirmed")).toBeVisible();
  await page.goto("/");
  await expect(page.getByText("Invite someone")).toBeVisible();
}

async function invite(page: Page, email: string) {
  await input(page, "Email").fill(email);
  await page.getByRole("button", { name: "Send invitation" }).click();
  await expect(page.getByText(`Invitation sent to ${email}`)).toBeVisible();
  await expect(page.getByRole("list", { name: "Pending invitations" })).toContainText(email);
}

test("a new staff member accepts an invitation", async ({ page, browser }) => {
  const business = `Invite Duka ${Date.now()}`;
  await verifiedOwner(page, business);
  const staff = uniqueEmail("staff");
  await invite(page, staff);

  // The invitee opens the link in their own browser.
  const invitee = await otherBrowser(browser);
  await invitee.goto(await linkFromEmail(staff, "invited you"));
  await expect(invitee.getByText("Team Owner invited you to join as Agent.")).toBeVisible();
  await input(invitee, "Your name").fill("Otieno");
  await input(invitee, "Choose a password").fill(PASSWORD);
  await invitee.getByRole("button", { name: `Join ${business}` }).click();

  await expect(invitee.getByRole("heading", { name: "Welcome, Otieno" })).toBeVisible();
  await expect(invitee.getByText("You are signed in as Agent.")).toBeVisible();
  // Accepting proved the mailbox: no "confirm your email" prompt.
  await expect(invitee.getByText("Confirm your email", { exact: true })).toBeHidden();
  await expect(invitee.getByRole("list", { name: "Members" })).toContainText("Team Owner");

  // The owner sees them in the team, and the invitation is gone.
  await page.reload();
  await expect(page.getByRole("list", { name: "Members" })).toContainText(staff);
  await expect(page.getByRole("list", { name: "Pending invitations" })).toBeHidden();
});

test("someone with an account logs in, then joins", async ({ page, browser }) => {
  const business = `Join Duka ${Date.now()}`;
  const existing = uniqueEmail("existing");
  const invitee = await otherBrowser(browser);
  await signUp(invitee, "Amina", existing, "Amina's Shop");
  await invitee.getByRole("button", { name: "Log out" }).click();

  await verifiedOwner(page, business);
  await invite(page, existing);

  await invitee.goto(await linkFromEmail(existing, "invited you"));
  await invitee.getByRole("link", { name: `Log in as ${existing}` }).click();
  await logIn(invitee, existing);
  // Back on the invitation, without the token ever being in a URL query.
  await expect(invitee).toHaveURL(/\/invitations\/accept$/);
  await invitee.getByRole("button", { name: `Join ${business}` }).click();

  await expect(invitee.getByRole("heading", { name: "Welcome, Amina" })).toBeVisible();
  await expect(invitee.getByText("You are signed in as Agent.")).toBeVisible();
});
