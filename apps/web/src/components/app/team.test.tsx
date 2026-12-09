import { cleanup, fireEvent, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, test, vi } from "vitest";

import type { Me } from "@/lib/api";
import { ME, problem, renderWithClient, stubRoutes } from "@/test/utils";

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

function asRole(role: Me["workspaces"][number]["role"], verified = true): Me {
  return {
    ...ME,
    user: { ...ME.user, email_verified: verified },
    active_workspace: { id: "w1", name: "Duka Ltd", role },
  } as Me;
}

describe("Team", () => {
  test("agents see the members but no invitation tools", async () => {
    const fetchMock = stubRoutes({ "GET /api/v1/members": [200, MEMBERS] });
    renderWithClient(<Team me={asRole("agent")} />);
    expect(await screen.findByText("wanjiru@duka.co.ke")).toBeTruthy();
    expect(screen.queryByText("Invite someone")).toBeNull();
    expect(fetchMock.mock.calls.map(([r]) => new URL(r.url).pathname)).toEqual([
      "/api/v1/members",
    ]);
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
    expect(await post.json()).toEqual({ email: "otieno@duka.co.ke", role: "agent" });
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
      await screen.findByRole("button", { name: "Withdraw invitation for otieno@duka.co.ke" }),
    );
    await waitFor(() =>
      expect(fetchMock.mock.calls.some(([r]) => r.method === "DELETE")).toBe(true),
    );
  });
});
