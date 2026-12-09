import { cleanup, fireEvent, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";

import { ME, renderWithClient, stubFetch } from "@/test/utils";

import { LoginForm } from "./login-form";
import { SignupForm } from "./signup-form";

const replace = vi.fn();
vi.mock("next/navigation", () => ({ useRouter: () => ({ replace }) }));

beforeEach(() => replace.mockReset());
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

function fill(label: string, value: string) {
  fireEvent.change(screen.getByLabelText(label), { target: { value } });
}

describe("SignupForm", () => {
  function fillAndSubmit() {
    fill("Your name", "Wanjiru");
    fill("Work email", "wanjiru@duka.co.ke");
    fill("Password", "a long enough password");
    fill("Business name", "Duka Ltd");
    fireEvent.click(screen.getByRole("button", { name: "Create workspace" }));
  }

  test("sends the fields to the API and goes home on success", async () => {
    const fetchMock = stubFetch(201, { data: ME, meta: {} });
    renderWithClient(<SignupForm />);
    fillAndSubmit();

    await waitFor(() => expect(replace).toHaveBeenCalledWith("/"));
    const request = fetchMock.mock.calls[0]![0];
    expect(new URL(request.url).pathname).toBe("/api/v1/auth/signup");
    expect(await request.json()).toEqual({
      display_name: "Wanjiru",
      email: "wanjiru@duka.co.ke",
      password: "a long enough password",
      workspace_name: "Duka Ltd",
    });
  });

  test("shows each field's validation message next to the field", async () => {
    stubFetch(422, {
      type: "about:blank",
      title: "Some fields are invalid.",
      status: 422,
      code: "validation_failed",
      errors: [
        { field: "email", message: "must be a valid email address" },
        { field: "password", message: "must be at least 12 characters" },
      ],
    });
    renderWithClient(<SignupForm />);
    fillAndSubmit();

    expect(await screen.findByText("must be a valid email address")).toBeDefined();
    expect(screen.getByText("must be at least 12 characters")).toBeDefined();
    expect(screen.getByLabelText("Work email").getAttribute("aria-invalid")).toBe("true");
    expect(screen.getByLabelText("Your name").getAttribute("aria-invalid")).toBeNull();
    expect(replace).not.toHaveBeenCalled();
  });

  test("explains when the email is already registered", async () => {
    stubFetch(409, {
      type: "about:blank",
      title: "Conflict.",
      status: 409,
      code: "email_taken",
      detail: "An account with this email already exists. Log in instead.",
    });
    renderWithClient(<SignupForm />);
    fillAndSubmit();

    expect(
      await screen.findByText("An account with this email already exists. Log in instead."),
    ).toBeDefined();
  });
});

describe("LoginForm", () => {
  function submit(email: string, password: string) {
    fill("Email", email);
    fill("Password", password);
    fireEvent.click(screen.getByRole("button", { name: "Log in" }));
  }

  test("goes home after a successful login", async () => {
    stubFetch(200, { data: ME, meta: {} });
    renderWithClient(<LoginForm />);
    submit("wanjiru@duka.co.ke", "a long enough password");
    await waitFor(() => expect(replace).toHaveBeenCalledWith("/"));
  });

  test("shows the API's generic message for wrong credentials", async () => {
    stubFetch(401, {
      type: "about:blank",
      title: "Invalid email or password.",
      status: 401,
      code: "invalid_credentials",
    });
    renderWithClient(<LoginForm />);
    submit("wanjiru@duka.co.ke", "wrong password");

    expect(await screen.findByText("Invalid email or password.")).toBeDefined();
    expect(replace).not.toHaveBeenCalled();
  });

  test("reports a network failure instead of hanging", async () => {
    vi.stubGlobal("fetch", vi.fn(async () => Promise.reject(new TypeError("offline"))));
    renderWithClient(<LoginForm />);
    submit("wanjiru@duka.co.ke", "a long enough password");

    expect(await screen.findByText(/Can't reach ConnectDesk/)).toBeDefined();
  });
});
