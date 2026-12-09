import { cleanup, fireEvent, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";

import { ME, openLinkWithToken, problem, renderWithClient, stubRoutes } from "@/test/utils";

import { AcceptInvitation } from "./accept-invitation";
import { ForgotPasswordForm } from "./forgot-password-form";
import { ResetPasswordForm } from "./reset-password-form";
import { VerifyEmail } from "./verify-email";

const replace = vi.fn();
vi.mock("next/navigation", () => ({ useRouter: () => ({ replace }) }));

beforeEach(() => {
  replace.mockReset();
  sessionStorage.clear();
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  openLinkWithToken(null);
});

function fill(label: string, value: string) {
  fireEvent.change(screen.getByLabelText(label), { target: { value } });
}

describe("VerifyEmail", () => {
  test("redeems the token from the link exactly once", async () => {
    openLinkWithToken("tok123");
    const fetchMock = stubRoutes({ "POST /api/v1/auth/verify-email": [204] });
    renderWithClient(<VerifyEmail />);

    expect(await screen.findByText("Email confirmed")).toBeTruthy();
    expect(fetchMock).toHaveBeenCalledTimes(1);
    expect(await fetchMock.mock.calls[0]![0].json()).toEqual({ token: "tok123" });
  });

  test("explains a used or expired link", async () => {
    openLinkWithToken("old");
    stubRoutes({ "POST /api/v1/auth/verify-email": [400, problem(400, "invalid_token")] });
    renderWithClient(<VerifyEmail />);
    expect(await screen.findByText("This link has expired")).toBeTruthy();
  });

  test("a link without a token is treated as expired", async () => {
    const fetchMock = stubRoutes({});
    renderWithClient(<VerifyEmail />);
    expect(await screen.findByText("This link has expired")).toBeTruthy();
    expect(fetchMock).not.toHaveBeenCalled();
  });
});

describe("ForgotPasswordForm", () => {
  test("gives the same answer whatever the email", async () => {
    stubRoutes({ "POST /api/v1/auth/password-reset": [202] });
    renderWithClient(<ForgotPasswordForm />);
    fill("Email", "someone@duka.co.ke");
    fireEvent.click(screen.getByRole("button", { name: "Send reset link" }));
    expect(await screen.findByText("Check your email")).toBeTruthy();
    expect(screen.getByText(/If someone@duka.co.ke has a ConnectDesk account/)).toBeTruthy();
  });
});

describe("ResetPasswordForm", () => {
  test("checks the two passwords match before sending", async () => {
    openLinkWithToken("tok");
    const fetchMock = stubRoutes({});
    renderWithClient(<ResetPasswordForm />);
    fill("New password", "a brand new passphrase");
    fill("Confirm new password", "something else entirely");
    fireEvent.click(screen.getByRole("button", { name: "Change password" }));
    expect(await screen.findByText("Passwords don't match")).toBeTruthy();
    expect(fetchMock).not.toHaveBeenCalled();
  });

  test("sends the token and new password, then asks to log in", async () => {
    openLinkWithToken("tok");
    const fetchMock = stubRoutes({ "POST /api/v1/auth/password-reset/confirm": [204] });
    renderWithClient(<ResetPasswordForm />);
    fill("New password", "a brand new passphrase");
    fill("Confirm new password", "a brand new passphrase");
    fireEvent.click(screen.getByRole("button", { name: "Change password" }));

    expect(await screen.findByText("Password changed")).toBeTruthy();
    expect(await fetchMock.mock.calls[0]![0].json()).toEqual({
      token: "tok",
      new_password: "a brand new passphrase",
    });
  });

  test("shows the API's password rules next to the field", async () => {
    openLinkWithToken("tok");
    stubRoutes({
      "POST /api/v1/auth/password-reset/confirm": [
        422,
        {
          ...problem(422, "validation_failed"),
          errors: [{ field: "new_password", message: "must be at least 12 characters" }],
        },
      ],
    });
    renderWithClient(<ResetPasswordForm />);
    fill("New password", "short");
    fill("Confirm new password", "short");
    fireEvent.click(screen.getByRole("button", { name: "Change password" }));
    expect(await screen.findByText("must be at least 12 characters")).toBeTruthy();
  });
});

describe("AcceptInvitation", () => {
  const preview = (account_exists: boolean) => ({
    data: {
      workspace_name: "Duka Ltd",
      email: "otieno@duka.co.ke",
      role: "agent",
      invited_by_name: "Wanjiru",
      expires_at: "2026-12-16T10:00:00Z",
      account_exists,
    },
    meta: {},
  });

  test("a new person creates their account and joins", async () => {
    openLinkWithToken("inv");
    const fetchMock = stubRoutes({
      "POST /api/v1/invitations/preview": [200, preview(false)],
      "POST /api/v1/invitations/accept": [200, { data: ME, meta: {} }],
    });
    renderWithClient(<AcceptInvitation />);

    expect(await screen.findByText("Wanjiru invited you to join as Agent.")).toBeTruthy();
    fill("Your name", "Otieno");
    fill("Choose a password", "a long enough password");
    fireEvent.click(screen.getByRole("button", { name: "Join Duka Ltd" }));

    await waitFor(() => expect(replace).toHaveBeenCalledWith("/"));
    const accept = fetchMock.mock.calls.find(([r]) => r.url.endsWith("/accept"))![0];
    expect(await accept.json()).toEqual({
      token: "inv",
      display_name: "Otieno",
      password: "a long enough password",
    });
    expect(sessionStorage.length).toBe(0);
  });

  test("an existing account is sent to log in and brought back", async () => {
    openLinkWithToken("inv");
    stubRoutes({
      "POST /api/v1/invitations/preview": [200, preview(true)],
      "GET /api/v1/auth/me": [401, problem(401, "unauthenticated")],
    });
    renderWithClient(<AcceptInvitation />);

    const link = await screen.findByRole("link", { name: "Log in as otieno@duka.co.ke" });
    // The token waits in this tab, never in the login URL.
    expect(link.getAttribute("href")).toBe("/login?next=/invitations/accept");
    expect(sessionStorage.getItem("connectdesk.invitation-token")).toBe("inv");
  });

  test("after logging in, the stored token is used", async () => {
    sessionStorage.setItem("connectdesk.invitation-token", "inv");
    const me = { ...ME, user: { ...ME.user, email: "otieno@duka.co.ke" } };
    const fetchMock = stubRoutes({
      "POST /api/v1/invitations/preview": [200, preview(true)],
      "GET /api/v1/auth/me": [200, { data: me, meta: {} }],
      "POST /api/v1/invitations/accept": [200, { data: me, meta: {} }],
    });
    renderWithClient(<AcceptInvitation />);

    fireEvent.click(await screen.findByRole("button", { name: "Join Duka Ltd" }));
    await waitFor(() => expect(replace).toHaveBeenCalledWith("/"));
    const accept = fetchMock.mock.calls.find(([r]) => r.url.endsWith("/accept"))![0];
    expect(await accept.json()).toEqual({ token: "inv" });
  });

  test("warns when logged in as someone else", async () => {
    openLinkWithToken("inv");
    stubRoutes({
      "POST /api/v1/invitations/preview": [200, preview(true)],
      "GET /api/v1/auth/me": [200, { data: ME, meta: {} }],
    });
    renderWithClient(<AcceptInvitation />);
    expect(await screen.findByText("You're logged in as wanjiru@duka.co.ke")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Join Duka Ltd" })).toBeNull();
  });

  test("explains an invitation that no longer works", async () => {
    openLinkWithToken("gone");
    stubRoutes({ "POST /api/v1/invitations/preview": [400, problem(400, "invalid_token")] });
    renderWithClient(<AcceptInvitation />);
    expect(await screen.findByText("This invitation is no longer valid")).toBeTruthy();
  });
});
