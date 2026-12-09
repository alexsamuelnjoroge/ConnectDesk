import type { Role } from "./api";

export const ROLE_LABELS: Record<Role, string> = {
  owner: "Owner",
  admin: "Administrator",
  supervisor: "Supervisor",
  agent: "Agent",
  analyst: "Analyst",
  billing_manager: "Billing manager",
};

/** Mirrors the API's rule (crates/domain): who may invite, and to what. */
export function grantableRoles(role: Role | undefined): Role[] {
  switch (role) {
    case "owner":
      return ["agent", "supervisor", "analyst", "billing_manager", "admin", "owner"];
    case "admin":
      return ["agent", "supervisor", "analyst", "billing_manager", "admin"];
    default:
      return [];
  }
}
