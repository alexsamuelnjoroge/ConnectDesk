"use client";

import { type FormEvent, useId, useState } from "react";

import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { Field, FieldGroup, FieldLabel } from "@/components/ui/field";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Separator } from "@/components/ui/separator";
import {
  type Invitation,
  type Me,
  type Member,
  type Role,
  fieldErrors,
  problemOf,
} from "@/lib/api";
import { ROLE_LABELS, can } from "@/lib/roles";
import {
  useChangeMemberRole,
  useDeactivateMember,
  useInvitations,
  useInvite,
  useMembers,
  useReactivateMember,
  useRevokeInvitation,
} from "@/lib/team";

import { FormField } from "../auth/form-field";

const dateFormat = new Intl.DateTimeFormat("en-KE", {
  day: "numeric",
  month: "short",
  timeZone: "Africa/Nairobi",
});

/** Members of the workspace, and for those who may invite, invitations. */
export function Team({ me }: { me: Me }) {
  const workspace = me.active_workspace;
  const grantable = workspace?.grantable_roles ?? [];
  const canInvite = can(workspace, "members.invite") && grantable.length > 0;

  return (
    <Card>
      <CardHeader>
        <CardTitle>Team</CardTitle>
        <CardDescription>People who can work in this workspace.</CardDescription>
      </CardHeader>
      <CardContent className="flex flex-col gap-6">
        <MemberList
          selfId={me.user.id}
          manageable={can(workspace, "members.manage") ? grantable : []}
        />
        {canInvite && (
          <>
            <Separator />
            {me.user.email_verified ? (
              <InviteForm roles={grantable} />
            ) : (
              <p className="text-sm text-muted-foreground">
                Confirm your email address to invite people.
              </p>
            )}
            <PendingInvitations revocable={grantable} />
          </>
        )}
      </CardContent>
    </Card>
  );
}

interface MemberListProps {
  selfId: string;
  /** Roles the viewer may grant; members holding one of them can be changed. */
  manageable: readonly Role[];
}

function MemberList({ selfId, manageable }: MemberListProps) {
  const members = useMembers();
  const changeRole = useChangeMemberRole();
  const deactivate = useDeactivateMember();
  const reactivate = useReactivateMember();
  const failed = [changeRole, deactivate, reactivate].find((m) => m.isError);
  const problem = problemOf(failed?.error);

  if (members.isPending) return <p className="text-sm text-muted-foreground">Loading members…</p>;
  if (members.isError) {
    return <p className="text-sm text-destructive">{problemOf(members.error)?.title}</p>;
  }
  const busy = changeRole.isPending || deactivate.isPending || reactivate.isPending;
  // A new attempt clears the last error.
  const resetErrors = () => [changeRole, deactivate, reactivate].forEach((m) => m.reset());

  return (
    <div className="flex flex-col gap-3">
      {problem && (
        <Alert variant="destructive">
          <AlertTitle>{problem.detail ?? problem.title}</AlertTitle>
        </Alert>
      )}
      <ul className="flex flex-col gap-3" aria-label="Members">
        {members.data.map((m) => (
          <MemberRow
            key={m.membership_id}
            member={m}
            manageRoles={m.user_id !== selfId && manageable.includes(m.role) ? manageable : null}
            busy={busy}
            onRole={(role) => {
              resetErrors();
              changeRole.mutate({ id: m.membership_id, role });
            }}
            onDeactivate={() => {
              resetErrors();
              deactivate.mutate(m.membership_id);
            }}
            onReactivate={() => {
              resetErrors();
              reactivate.mutate(m.membership_id);
            }}
          />
        ))}
      </ul>
    </div>
  );
}

interface MemberRowProps {
  member: Member;
  /** The roles to offer, or null when the viewer can't change this member. */
  manageRoles: readonly Role[] | null;
  busy: boolean;
  onRole: (role: Role) => void;
  onDeactivate: () => void;
  onReactivate: () => void;
}

function MemberRow({
  member,
  manageRoles,
  busy,
  onRole,
  onDeactivate,
  onReactivate,
}: MemberRowProps) {
  const [confirming, setConfirming] = useState(false);
  const items = (manageRoles ?? []).map((r) => ({
    value: r,
    label: ROLE_LABELS[r],
  }));
  const name = member.display_name;

  return (
    <li className="flex flex-col gap-2 text-sm">
      <div className="flex items-center justify-between gap-4">
        <div className="min-w-0">
          <p className="truncate font-medium">{name}</p>
          <p className="truncate text-muted-foreground">{member.email}</p>
        </div>
        {manageRoles && member.active ? (
          <div className="flex shrink-0 items-center gap-2">
            <Select
              items={items}
              value={member.role}
              disabled={busy}
              onValueChange={(value) => {
                if (value && value !== member.role) onRole(value as Role);
              }}
            >
              <SelectTrigger size="sm" aria-label={`Role for ${name}`}>
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {items.map((item) => (
                  <SelectItem key={item.value} value={item.value}>
                    {item.label}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
            {!confirming && (
              <Button
                size="sm"
                variant="ghost"
                disabled={busy}
                onClick={() => setConfirming(true)}
                aria-label={`Deactivate ${name}`}
              >
                Deactivate
              </Button>
            )}
          </div>
        ) : (
          <span className="flex shrink-0 items-center gap-2 text-muted-foreground">
            {member.active ? ROLE_LABELS[member.role] : "Deactivated"}
            {manageRoles && !member.active && (
              <Button
                size="sm"
                variant="ghost"
                disabled={busy}
                onClick={onReactivate}
                aria-label={`Reactivate ${name}`}
              >
                Reactivate
              </Button>
            )}
          </span>
        )}
      </div>
      {confirming && member.active && (
        <div
          role="group"
          aria-label={`Confirm deactivating ${name}`}
          className="flex flex-wrap items-center justify-between gap-2 rounded-md border border-destructive/40 p-3"
        >
          <p>{name} will be signed out of this workspace and lose access until reactivated.</p>
          <div className="flex gap-2">
            <Button size="sm" variant="outline" onClick={() => setConfirming(false)}>
              Cancel
            </Button>
            <Button
              size="sm"
              variant="destructive"
              disabled={busy}
              onClick={() => {
                setConfirming(false);
                onDeactivate();
              }}
            >
              Yes, deactivate
            </Button>
          </div>
        </div>
      )}
    </li>
  );
}

function InviteForm({ roles }: { roles: readonly Role[] }) {
  const invite = useInvite();
  const [role, setRole] = useState<Role>("agent");
  const [formKey, setFormKey] = useState(0);
  const problem = problemOf(invite.error);
  const errors = fieldErrors(problem);
  const items = roles.map((r) => ({ value: r, label: ROLE_LABELS[r] }));
  const roleLabelId = useId();

  function onSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    invite.mutate(
      { email: String(form.get("email") ?? ""), role },
      // A fresh form for the next person.
      { onSuccess: () => setFormKey((k) => k + 1) },
    );
  }

  return (
    <form key={formKey} method="post" onSubmit={onSubmit} noValidate>
      <FieldGroup>
        <p className="font-medium">Invite someone</p>
        {invite.isSuccess && (
          <Alert>
            <AlertTitle>Invitation sent to {invite.data.email}</AlertTitle>
            <AlertDescription>The link works for 7 days.</AlertDescription>
          </Alert>
        )}
        {problem && problem.code !== "validation_failed" && (
          <Alert variant="destructive">
            <AlertTitle>{problem.detail ?? problem.title}</AlertTitle>
          </Alert>
        )}
        <FormField
          name="email"
          label="Email"
          type="email"
          autoComplete="off"
          required
          error={errors.email}
        />
        <Field>
          <FieldLabel id={roleLabelId}>Role</FieldLabel>
          <Select
            items={items}
            value={role}
            onValueChange={(value) => {
              if (value) setRole(value as Role);
            }}
          >
            <SelectTrigger aria-labelledby={roleLabelId} className="w-full">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {items.map((item) => (
                <SelectItem key={item.value} value={item.value}>
                  {item.label}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </Field>
        <Button type="submit" disabled={invite.isPending}>
          {invite.isPending ? "Sending…" : "Send invitation"}
        </Button>
      </FieldGroup>
    </form>
  );
}

function PendingInvitations({ revocable }: { revocable: readonly Role[] }) {
  const invitations = useInvitations(true);
  const revoke = useRevokeInvitation();

  if (!invitations.data?.length) return null;
  return (
    <div className="flex flex-col gap-3">
      <p className="font-medium">Pending invitations</p>
      {revoke.isError && (
        <p role="alert" className="text-sm text-destructive">
          {problemOf(revoke.error)?.title}
        </p>
      )}
      <ul className="flex flex-col gap-3" aria-label="Pending invitations">
        {invitations.data.map((i) => (
          <PendingInvitation
            key={i.id}
            invitation={i}
            canRevoke={revocable.includes(i.role)}
            revoking={revoke.isPending && revoke.variables === i.id}
            onRevoke={() => revoke.mutate(i.id)}
          />
        ))}
      </ul>
    </div>
  );
}

interface PendingInvitationProps {
  invitation: Invitation;
  canRevoke: boolean;
  revoking: boolean;
  onRevoke: () => void;
}

function PendingInvitation({ invitation, canRevoke, revoking, onRevoke }: PendingInvitationProps) {
  const expires = new Date(invitation.expires_at);
  // Reading the clock while rendering is fine here: the list re-renders
  // whenever it refetches, which is often enough for a day-level label.
  // eslint-disable-next-line react-hooks/purity
  const expired = expires.getTime() <= Date.now();
  return (
    <li className="flex items-center justify-between gap-4 text-sm">
      <div className="min-w-0">
        <p className="truncate font-medium">{invitation.email}</p>
        <p className="text-muted-foreground">
          {ROLE_LABELS[invitation.role]} ·{" "}
          {expired ? "Expired, invite again" : `Expires ${dateFormat.format(expires)}`}
        </p>
      </div>
      {canRevoke && (
        <Button
          size="sm"
          variant="ghost"
          disabled={revoking}
          onClick={onRevoke}
          aria-label={`Withdraw invitation for ${invitation.email}`}
        >
          {revoking ? "Withdrawing…" : "Withdraw"}
        </Button>
      )}
    </li>
  );
}
