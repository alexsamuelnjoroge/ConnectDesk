import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render } from "@testing-library/react";
import type { ReactElement } from "react";
import { vi } from "vitest";

/** Renders with a fresh, non-retrying query client. */
export function renderWithClient(ui: ReactElement) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  return render(<QueryClientProvider client={client}>{ui}</QueryClientProvider>);
}

/** Stubs fetch with a single JSON response and returns the mock. */
export function stubFetch(status: number, body: unknown) {
  const fetchMock = vi.fn<(request: Request) => Promise<Response>>(
    async () =>
      new Response(JSON.stringify(body), {
        status,
        headers: {
          "Content-Type": status >= 400 ? "application/problem+json" : "application/json",
        },
      }),
  );
  vi.stubGlobal("fetch", fetchMock);
  return fetchMock;
}

const AGENT_PERMISSIONS = [
  "workspace.read",
  "members.read",
  "channels.read",
  "contacts.read",
  "contacts.write",
  "conversations.read",
  "conversations.resolve",
  "messages.send",
  "notes.create",
] as const;
const ADMIN_PERMISSIONS = [
  ...AGENT_PERMISSIONS,
  "workspace.manage",
  "members.invite",
  "members.manage",
  "audit.read",
  "channels.manage",
  "conversations.read_all",
  "conversations.assign",
  "analytics.read",
] as const;
const ALL_ROLES = ["owner", "admin", "supervisor", "agent", "analyst", "billing_manager"] as const;

/**
 * The active workspace as `/me` reports it for `role`, following ADR-0002's
 * matrix for the roles the tests use.
 */
export function workspaceAs(role: "owner" | "admin" | "agent") {
  const access = {
    owner: {
      permissions: [...ADMIN_PERMISSIONS, "billing.read", "billing.manage"],
      grantable_roles: [...ALL_ROLES],
    },
    admin: {
      permissions: [...ADMIN_PERMISSIONS],
      grantable_roles: ALL_ROLES.slice(1),
    },
    agent: { permissions: [...AGENT_PERMISSIONS], grantable_roles: [] },
  }[role];
  return { id: "w1", name: "Duka Ltd", role, ...access };
}

export const ME = {
  user: {
    id: "01a25a17-6a17-7451-83c8-cab89c4a909f",
    email: "wanjiru@duka.co.ke",
    display_name: "Wanjiru",
    email_verified: false,
  },
  active_workspace: workspaceAs("owner"),
  workspaces: [{ id: "w1", name: "Duka Ltd", role: "owner" }],
};

type Reply = [status: number, body?: unknown];

/**
 * Stubs fetch with a reply per `"METHOD /path"`. Unlisted requests fail the
 * test loudly. Returns the mock to inspect the requests made.
 */
export function stubRoutes(routes: Record<string, Reply>) {
  const fetchMock = vi.fn<(request: Request) => Promise<Response>>(async (request) => {
    const key = `${request.method} ${new URL(request.url).pathname}`;
    const reply = routes[key];
    if (!reply) throw new Error(`unexpected request: ${key}`);
    const [status, body] = reply;
    if (body === undefined) return new Response(null, { status });
    return new Response(JSON.stringify(body), {
      status,
      headers: {
        "Content-Type": status >= 400 ? "application/problem+json" : "application/json",
      },
    });
  });
  vi.stubGlobal("fetch", fetchMock);
  return fetchMock;
}

/** A problem-details body as the API sends it. */
export function problem(status: number, code: string, title = "Problem.", detail?: string) {
  return {
    type: "about:blank",
    title,
    status,
    code,
    ...(detail ? { detail } : {}),
  };
}

/** Puts an emailed link's `#token=` in the address bar. */
export function openLinkWithToken(token: string | null) {
  window.history.replaceState(null, "", token ? `/#token=${token}` : "/");
}
