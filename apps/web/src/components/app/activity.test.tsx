import { cleanup, fireEvent, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, test, vi } from "vitest";

import { describeEvent } from "@/lib/audit";
import { ME, renderWithClient, stubRoutes, workspaceAs } from "@/test/utils";

import { Activity } from "./activity";

const replace = vi.fn();
vi.mock("next/navigation", () => ({ useRouter: () => ({ replace }) }));

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const OWNER = { ...ME, user: { ...ME.user, email_verified: true } };
const MEMBERS = {
  data: [
    {
      membership_id: "m2",
      user_id: "u2",
      display_name: "Otieno",
      email: "otieno@duka.co.ke",
      role: "supervisor",
      active: true,
      joined_at: "2026-12-02T08:00:00Z",
    },
  ],
  meta: {},
};

function event(id: string, action: string, metadata: Record<string, unknown>) {
  return {
    id,
    action,
    metadata,
    actor: {
      user_id: ME.user.id,
      display_name: "Wanjiru",
      email: ME.user.email,
    },
    resource_type: "membership",
    resource_id: "m2",
    ip: null,
    occurred_at: "2026-12-09T07:30:00Z",
  };
}

describe("describeEvent", () => {
  test("names members by id and roles by label", () => {
    const e = event("e1", "member.role_changed", {
      user_id: "u2",
      from: "agent",
      to: "supervisor",
    });
    expect(describeEvent(e as never, MEMBERS.data as never)).toBe(
      "changed Otieno's role from Agent to Supervisor",
    );
    expect(describeEvent(e as never)).toBe("changed a member's role from Agent to Supervisor");
  });

  test("falls back to the action code for unknown events", () => {
    expect(describeEvent(event("e1", "channel.connected", {}) as never)).toBe("channel.connected");
  });
});

describe("Activity", () => {
  test("lists events in plain sentences and loads more", async () => {
    const fetchMock = stubRoutes({
      "GET /api/v1/auth/me": [200, { data: OWNER, meta: {} }],
      "GET /api/v1/members": [200, MEMBERS],
      "GET /api/v1/audit-events": [
        200,
        {
          data: [
            event("e2", "invitation.created", {
              email: "otieno@duka.co.ke",
              role: "agent",
            }),
          ],
          meta: { next_cursor: "abc" },
        },
      ],
    });
    renderWithClient(<Activity />);

    expect(await screen.findByText("invited otieno@duka.co.ke as Agent")).toBeTruthy();
    expect(screen.getByText("Wanjiru")).toBeTruthy();
    // 10:30 in Nairobi (UTC+3).
    expect(screen.getByText(/10:30/)).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "Load more" }));
    await waitFor(() =>
      expect(
        fetchMock.mock.calls.some(([r]) => new URL(r.url).searchParams.get("cursor") === "abc"),
      ).toBe(true),
    );
  });

  test("members without audit access are told so, and nothing is fetched", async () => {
    const fetchMock = stubRoutes({
      "GET /api/v1/auth/me": [
        200,
        {
          data: { ...OWNER, active_workspace: workspaceAs("agent") },
          meta: {},
        },
      ],
    });
    renderWithClient(<Activity />);
    expect(await screen.findByText(/Only owners and administrators/)).toBeTruthy();
    expect(fetchMock.mock.calls.map(([r]) => new URL(r.url).pathname)).toEqual(["/api/v1/auth/me"]);
  });
});
