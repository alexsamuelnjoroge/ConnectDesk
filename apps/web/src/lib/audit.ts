import type { Member, Role, Schemas } from "./api";
import { ROLE_LABELS } from "./roles";

export type AuditEvent = Schemas["AuditEventDto"];

const roleLabel = (role: unknown) =>
  typeof role === "string" && role in ROLE_LABELS ? ROLE_LABELS[role as Role] : String(role);

/**
 * One line describing what happened, e.g. "invited otieno@duka.co.ke as
 * Agent". `members` names the people that metadata refers to by id.
 */
export function describeEvent(event: AuditEvent, members: Member[] = []): string {
  const meta = event.metadata as Record<string, unknown>;
  const who = () => {
    const member = members.find((m) => m.user_id === meta.user_id);
    return member ? member.display_name : "a member";
  };
  switch (event.action) {
    case "workspace.created":
      return `created the workspace ${String(meta.name)}`;
    case "invitation.created":
      return `invited ${String(meta.email)} as ${roleLabel(meta.role)}`;
    case "invitation.revoked":
      return `withdrew the invitation for ${String(meta.email)}`;
    case "invitation.accepted":
      return `joined as ${roleLabel(meta.role)}`;
    case "member.role_changed":
      return `changed ${who()}'s role from ${roleLabel(meta.from)} to ${roleLabel(meta.to)}`;
    case "member.deactivated":
      return `deactivated ${who()}`;
    case "member.reactivated":
      return `reactivated ${who()}`;
    default:
      return event.action;
  }
}

export function actorName(event: AuditEvent): string {
  if (!event.actor) return "ConnectDesk";
  return event.actor.display_name ?? event.actor.email ?? "A former member";
}
