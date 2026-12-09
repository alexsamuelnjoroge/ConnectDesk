import { expect, test, type Page } from "@playwright/test";

import { PASSWORD, input, logIn, uniqueEmail } from "./helpers";

async function login(page: Page, email: string, password: string) {
  await page.goto("/login");
  await logIn(page, email, password);
}

test("sign up, stay signed in, log out and log back in", async ({ page }) => {
  const email = uniqueEmail();

  // Signed-out visitors are sent to the login page.
  await page.goto("/");
  await expect(page).toHaveURL(/\/login$/);

  // Sign up creates the workspace and lands on the signed-in page.
  await page.getByRole("link", { name: "Create a workspace" }).click();
  await expect(page).toHaveURL(/\/signup$/);
  await input(page, "Your name").fill("E2E Owner");
  await input(page, "Work email").fill(email);
  await input(page, "Password").fill(PASSWORD);
  await input(page, "Business name").fill("E2E Duka");
  await page.getByRole("button", { name: "Create workspace" }).click();

  await expect(page.getByRole("heading", { name: "Welcome, E2E Owner" })).toBeVisible();
  await expect(page.getByText("E2E Duka").first()).toBeVisible();
  await expect(page.getByText("You are signed in as Owner.")).toBeVisible();

  // The session survives a reload (cookie, not page state).
  await page.reload();
  await expect(page.getByRole("heading", { name: "Welcome, E2E Owner" })).toBeVisible();

  // Log out ends the session.
  await page.getByRole("button", { name: "Log out" }).click();
  await expect(page).toHaveURL(/\/login$/);
  await page.goto("/");
  await expect(page).toHaveURL(/\/login$/);

  // Log back in.
  await login(page, email, PASSWORD);
  await expect(page.getByRole("heading", { name: "Welcome, E2E Owner" })).toBeVisible();
});

test("wrong password shows a generic error", async ({ page }) => {
  await login(page, uniqueEmail(), "definitely wrong password");
  await expect(page.getByText("Invalid email or password.")).toBeVisible();
  await expect(page).toHaveURL(/\/login$/);
});

test("sign-up validation errors appear next to their fields", async ({ page }) => {
  await page.goto("/signup");
  await input(page, "Your name").fill("Someone");
  await input(page, "Work email").fill("not-an-email");
  await input(page, "Password").fill("short");
  await input(page, "Business name").fill("Duka");
  await page.getByRole("button", { name: "Create workspace" }).click();

  await expect(page.getByText("must be a valid email address")).toBeVisible();
  await expect(page.getByText("must be at least 12 characters")).toBeVisible();
  await expect(input(page, "Work email")).toHaveAttribute("aria-invalid", "true");
});
