import { type Browser, expect, type Page } from "@playwright/test";

export const BASE_URL = "http://localhost:3000";
export const PASSWORD = "a long enough password";

/**
 * An address from 198.18.0.0/15, reserved for testing. Sent as
 * X-Forwarded-For: Next.js forwards it and the API trusts it from loopback,
 * so each run gets its own rate-limit budget.
 */
export function randomTestIp() {
  const octet = () => Math.floor(Math.random() * 256);
  return `198.${18 + Math.floor(Math.random() * 2)}.${octet()}.${octet()}`;
}

/** Another person's browser: separate cookies and storage. */
export async function otherBrowser(browser: Browser): Promise<Page> {
  const context = await browser.newContext({
    baseURL: BASE_URL,
    extraHTTPHeaders: { "X-Forwarded-For": randomTestIp() },
  });
  return context.newPage();
}

/** Mailpit's API (infra/docker/docker-compose.yml). */
const MAILPIT = "http://localhost:8025/api/v1";

/**
 * The visible input with exactly this label. Next.js keeps recently visited
 * pages mounted but hidden, so plain `getByLabel` can also match the hidden
 * login or sign-up form.
 */
export function input(page: Page, label: string) {
  return page.getByLabel(label, { exact: true }).filter({ visible: true });
}

export function uniqueEmail(prefix = "e2e") {
  return `${prefix}-${Date.now()}-${Math.random().toString(36).slice(2, 8)}@duka.co.ke`;
}

export async function signUp(page: Page, name: string, email: string, business: string) {
  await page.goto("/signup");
  await input(page, "Your name").fill(name);
  await input(page, "Work email").fill(email);
  await input(page, "Password").fill(PASSWORD);
  await input(page, "Business name").fill(business);
  await page.getByRole("button", { name: "Create workspace" }).click();
  await expect(page.getByRole("heading", { name: `Welcome, ${name}` })).toBeVisible();
}

export async function logIn(page: Page, email: string, password = PASSWORD) {
  await input(page, "Email").fill(email);
  await input(page, "Password").fill(password);
  await page.getByRole("button", { name: "Log in" }).click();
}

interface MailSummary {
  ID: string;
  Subject: string;
  To: { Address: string }[];
}

/**
 * The link in the newest email to `to` whose subject contains `subject`,
 * waiting for it to arrive (sending happens in the background).
 */
export async function linkFromEmail(to: string, subject: string): Promise<string> {
  let link: string | undefined;
  await expect
    .poll(
      async () => {
        const list = (await (await fetch(`${MAILPIT}/messages?limit=50`)).json()) as {
          messages: MailSummary[];
        };
        const found = list.messages.find(
          (m) => m.Subject.includes(subject) && m.To.some((t) => t.Address === to),
        );
        if (!found) return undefined;
        const message = (await (await fetch(`${MAILPIT}/message/${found.ID}`)).json()) as {
          Text: string;
        };
        link = message.Text.match(/https?:\/\/\S+#token=\S+/)?.[0];
        return link;
      },
      { message: `email "${subject}" to ${to}`, timeout: 15_000 },
    )
    .toBeTruthy();
  return link!;
}

/** Signs up an owner, confirms their email and returns to the home page. */
export async function verifiedOwner(page: Page, business: string) {
  const email = uniqueEmail("owner");
  await signUp(page, "Team Owner", email, business);
  await page.goto(await linkFromEmail(email, "Confirm your email"));
  await expect(page.getByText("Email confirmed")).toBeVisible();
  await page.goto("/");
  await expect(page.getByText("Invite someone")).toBeVisible();
}

export async function invite(page: Page, email: string) {
  await input(page, "Email").fill(email);
  await page.getByRole("button", { name: "Send invitation" }).click();
  await expect(page.getByText(`Invitation sent to ${email}`)).toBeVisible();
  await expect(page.getByRole("list", { name: "Pending invitations" })).toContainText(email);
}
