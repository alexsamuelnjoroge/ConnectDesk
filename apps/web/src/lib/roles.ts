import type { Me, Role, Schemas } from "./api";

export const ROLE_LABELS: Record<Role, string> = {
  owner: "Owner",
  admin: "Administrator",
  supervisor: "Supervisor",
  agent: "Agent",
  analyst: "Analyst",
  billing_manager: "Billing manager",
};

export type Permission = Schemas["PermissionDto"];
export type ActiveWorkspace = NonNullable<Me["active_workspace"]>;

/**
 * Whether the member's role allows `permission` in the active workspace,
 * as reported by the API. For showing controls only: the API checks every
 * request.
 */
export function can(workspace: ActiveWorkspace | null | undefined, permission: Permission) {
  return workspace?.permissions.includes(permission) ?? false;
}
