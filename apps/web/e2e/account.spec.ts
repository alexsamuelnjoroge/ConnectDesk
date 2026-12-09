import { expect, test } from "@playwright/test";

import { PASSWORD, input, linkFromEmail, logIn, signUp, uniqueEmail } from "./helpers";

test("confirm email from the emailed link", async ({ page }) => {
  const email = uniqueEmail();
  await signUp(page, "Verify Owner", email, "Verify Duka");
  await expect(page.getByText("Confirm your email", { exact: true })).toBeVisible();

  await page.goto(await linkFromEmail(email, "Confirm your email"));
  await expect(page.getByText("Email confirmed")).toBeVisible();
  await page.getByRole("link", { name: "Continue to ConnectDesk" }).click();
  await expect(page.getByRole("heading", { name: "Welcome, Verify Owner" })).toBeVisible();
  await expect(page.getByText("Confirm your email", { exact: true })).toBeHidden();

  // The link works once.
  await page.goto(await linkFromEmail(email, "Confirm your email"));
  await expect(page.getByText("This link has expired")).toBeVisible();
});

test("forgot password: email link, new password, signed out everywhere", async ({ page }) => {
  const email = uniqueEmail();
  await signUp(page, "Reset Owner", email, "Reset Duka");
  const newPassword = "a completely new passphrase";

  await page.getByRole("button", { name: "Log out" }).click();
  await page.getByRole("link", { name: "Forgot password?" }).click();
  await expect(page.getByText("Reset your password", { exact: true })).toBeVisible();
  await input(page, "Email").fill(email);
  await page.getByRole("button", { name: "Send reset link" }).click();
  await expect(page.getByText("Check your email")).toBeVisible();

  await page.goto(await linkFromEmail(email, "Reset your ConnectDesk password"));
  await input(page, "New password").fill(newPassword);
  await input(page, "Confirm new password").fill(newPassword);
  await page.getByRole("button", { name: "Change password" }).click();
  await expect(page.getByText("Password changed")).toBeVisible();

  await page.getByRole("link", { name: "Log in" }).click();
  await logIn(page, email, PASSWORD);
  await expect(page.getByText("Invalid email or password.")).toBeVisible();
  await logIn(page, email, newPassword);
  await expect(page.getByRole("heading", { name: "Welcome, Reset Owner" })).toBeVisible();
});
