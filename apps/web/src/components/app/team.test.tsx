import { cleanup, fireEvent, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, test, vi } from "vitest";

import type { Me } from "@/lib/api";
import { ME, problem, renderWithClient, stubRoutes, workspaceAs } from "@/test/utils";

import { Team } from "./team";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const MEMBERS = {
  data: [
    {
      membership_id: "m1",
      user_id: "u1",
      display_name: "Wanjiru",
      email: "wanjiru@duka.co.ke",
      role: "owner",
      active: true,
      joined_at: "2026-12-01T08:00:00Z",
    },
  ],
  meta: {},
};

function asRole(role: "owner" | "admin" | "agent", verified = true): Me {
  return {
    ...ME,
    user: { ...ME.user, email_verified: verified },
    active_workspace: workspaceAs(role),
  } as Me;
}

const OTIENO = {
  membership_id: "m2",
  user_id: "u2",
  display_name: "Otieno",
  email: "otieno@duka.co.ke",
  role: "agent",
  active: true,
  joined_at: "2026-12-02T08:00:00Z",
};

/** The viewer (ME's user) as owner, plus Otieno and another owner. */
const TEAM = {
  data: [
    { ...MEMBERS.data[0], user_id: ME.user.id },
    OTIENO,
    {
      ...OTIENO,
      membership_id: "m3",
      user_id: "u3",
      display_name: "Akinyi",
      email: "akinyi@duka.co.ke",
      role: "owner",
    },
  ],
  meta: {},
};

describe("Team", () => {
  test("agents see the members but no invitation tools", async () => {
    const fetchMock = stubRoutes({ "GET /api/v1/members": [200, MEMBERS] });
    renderWithClient(<Team me={asRole("agent")} />);
    expect(await screen.findByText("wanjiru@duka.co.ke")).toBeTruthy();
    expect(screen.queryByText("Invite someone")).toBeNull();
    expect(fetchMock.mock.calls.map(([r]) => new URL(r.url).pathname)).toEqual(["/api/v1/members"]);
  });

  test("an unverified owner is asked to confirm their email first", async () => {
    stubRoutes({
      "GET /api/v1/members": [200, MEMBERS],
      "GET /api/v1/invitations": [200, { data: [], meta: {} }],
    });
    renderWithClient(<Team me={asRole("owner", false)} />);
    expect(await screen.findByText("Confirm your email address to invite people.")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Send invitation" })).toBeNull();
  });

  test("an owner invites someone as an agent by default", async () => {
    const fetchMock = stubRoutes({
      "GET /api/v1/members": [200, MEMBERS],
      "GET /api/v1/invitations": [200, { data: [], meta: {} }],
      "POST /api/v1/invitations": [
        201,
        {
          data: {
            id: "i1",
            email: "otieno@duka.co.ke",
            role: "agent",
            invited_by_name: "Wanjiru",
            created_at: "2026-12-09T08:00:00Z",
            expires_at: "2026-12-16T08:00:00Z",
          },
          meta: {},
        },
      ],
    });
    renderWithClient(<Team me={asRole("owner")} />);

    fireEvent.change(await screen.findByLabelText("Email"), {
      target: { value: "otieno@duka.co.ke" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Send invitation" }));

    expect(await screen.findByText("Invitation sent to otieno@duka.co.ke")).toBeTruthy();
    const post = fetchMock.mock.calls.find(([r]) => r.method === "POST")![0];
    expect(await post.json()).toEqual({
      email: "otieno@duka.co.ke",
      role: "agent",
    });
  });

  test("shows why an invitation was refused", async () => {
    stubRoutes({
      "GET /api/v1/members": [200, MEMBERS],
      "GET /api/v1/invitations": [200, { data: [], meta: {} }],
      "POST /api/v1/invitations": [
        409,
        problem(409, "already_member", "Conflict.", "This person is already a member."),
      ],
    });
    renderWithClient(<Team me={asRole("admin")} />);
    fireEvent.change(await screen.findByLabelText("Email"), {
      target: { value: "wanjiru@duka.co.ke" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Send invitation" }));
    expect(await screen.findByText("This person is already a member.")).toBeTruthy();
  });

  test("lists pending invitations and withdraws one", async () => {
    const pending = {
      id: "i1",
      email: "otieno@duka.co.ke",
      role: "agent",
      invited_by_name: "Wanjiru",
      created_at: "2026-12-09T08:00:00Z",
      expires_at: "2099-12-16T08:00:00Z",
    };
    const fetchMock = stubRoutes({
      "GET /api/v1/members": [200, MEMBERS],
      "GET /api/v1/invitations": [200, { data: [pending], meta: {} }],
      "DELETE /api/v1/invitations/i1": [204],
    });
    renderWithClient(<Team me={asRole("owner")} />);

    fireEvent.click(
      await screen.findByRole("button", {
        name: "Withdraw invitation for otieno@duka.co.ke",
      }),
    );
    await waitFor(() =>
      expect(fetchMock.mock.calls.some(([r]) => r.method === "DELETE")).toBe(true),
    );
  });

  test("nobody gets controls for themselves, and admins none for owners", async () => {
    stubRoutes({
      "GET /api/v1/members": [200, TEAM],
      "GET /api/v1/invitations": [200, { data: [], meta: {} }],
    });
    renderWithClient(<Team me={asRole("admin")} />);
    expect(await screen.findByLabelText("Role for Otieno")).toBeTruthy();
    expect(screen.queryByLabelText("Role for Wanjiru")).toBeNull();
    expect(screen.queryByLabelText("Role for Akinyi")).toBeNull();
    expect(screen.queryByRole("button", { name: "Deactivate Akinyi" })).toBeNull();
  });

  test("agents can't change anyone", async () => {
    stubRoutes({ "GET /api/v1/members": [200, TEAM] });
    renderWithClient(<Team me={asRole("agent")} />);
    expect(await screen.findByText("otieno@duka.co.ke")).toBeTruthy();
    expect(screen.queryByLabelText("Role for Otieno")).toBeNull();
    expect(screen.queryByRole("button", { name: "Deactivate Otieno" })).toBeNull();
  });

  test("deactivating asks first, then sends the request", async () => {
    const fetchMock = stubRoutes({
      "GET /api/v1/members": [200, TEAM],
      "GET /api/v1/invitations": [200, { data: [], meta: {} }],
      "POST /api/v1/members/m2/deactivate": [200, { data: { ...OTIENO, active: false }, meta: {} }],
    });
    renderWithClient(<Team me={asRole("owner")} />);

    fireEvent.click(await screen.findByRole("button", { name: "Deactivate Otieno" }));
    expect(fetchMock.mock.calls.some(([r]) => r.method === "POST")).toBe(false);
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("button", { name: "Yes, deactivate" })).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "Deactivate Otieno" }));
    fireEvent.click(screen.getByRole("button", { name: "Yes, deactivate" }));
    await waitFor(() =>
      expect(
        fetchMock.mock.calls.some(
          ([r]) =>
            r.method === "POST" && new URL(r.url).pathname === "/api/v1/members/m2/deactivate",
        ),
      ).toBe(true),
    );
  });

  test("shows why a change was refused", async () => {
    stubRoutes({
      "GET /api/v1/members": [200, TEAM],
      "GET /api/v1/invitations": [200, { data: [], meta: {} }],
      "POST /api/v1/members/m3/deactivate": [
        409,
        problem(409, "last_owner", "Conflict.", "The workspace needs at least one active owner."),
      ],
    });
    renderWithClient(<Team me={asRole("owner")} />);
    fireEvent.click(await screen.findByRole("button", { name: "Deactivate Akinyi" }));
    fireEvent.click(screen.getByRole("button", { name: "Yes, deactivate" }));
    expect(await screen.findByText("The workspace needs at least one active owner.")).toBeTruthy();
  });

  test("deactivated members can be reactivated", async () => {
    const fetchMock = stubRoutes({
      "GET /api/v1/members": [200, { data: [{ ...OTIENO, active: false }], meta: {} }],
      "GET /api/v1/invitations": [200, { data: [], meta: {} }],
      "POST /api/v1/members/m2/reactivate": [200, { data: OTIENO, meta: {} }],
    });
    renderWithClient(<Team me={asRole("owner")} />);
    expect(await screen.findByText("Deactivated")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Reactivate Otieno" }));
    await waitFor(() =>
      expect(fetchMock.mock.calls.some(([r]) => r.url.endsWith("/m2/reactivate"))).toBe(true),
    );
  });

  test("a list fetched before an invitation was sent is fetched again", async () => {
    const pending = {
      id: "i1",
      email: "otieno@duka.co.ke",
      role: "agent",
      invited_by_name: "Wanjiru",
      created_at: "2026-12-09T08:00:00Z",
      expires_at: "2099-12-16T08:00:00Z",
    };
    // The first list request, sent before the invitation, is answered after it.
    let releaseFirstList!: () => void;
    const firstList = new Promise<void>((resolve) => (releaseFirstList = resolve));
    let lists = 0;
    const json = (status: number, body: unknown) =>
      new Response(JSON.stringify(body), {
        status,
        headers: { "Content-Type": "application/json" },
      });
    vi.stubGlobal(
      "fetch",
      vi.fn(async (request: Request) => {
        const path = new URL(request.url).pathname;
        if (path === "/api/v1/members") return json(200, MEMBERS);
        if (path === "/api/v1/invitations" && request.method === "GET") {
          lists += 1;
          if (lists === 1) {
            await firstList;
            return json(200, { data: [], meta: {} });
          }
          return json(200, { data: [pending], meta: {} });
        }
        if (path === "/api/v1/invitations") {
          // Lands just after this response, as it did in the browser.
          setTimeout(releaseFirstList, 20);
          return json(201, { data: pending, meta: {} });
        }
        throw new Error(`unexpected request: ${request.method} ${path}`);
      }),
    );
    renderWithClient(<Team me={asRole("owner")} />);

    fireEvent.change(await screen.findByLabelText("Email"), {
      target: { value: "otieno@duka.co.ke" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Send invitation" }));
    expect(
      await screen.findByRole("button", { name: "Withdraw invitation for otieno@duka.co.ke" }),
    ).toBeTruthy();
  });
});
