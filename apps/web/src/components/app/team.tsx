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
import { type Invitation, type Me, type Role, fieldErrors, problemOf } from "@/lib/api";
import { ROLE_LABELS, grantableRoles } from "@/lib/roles";
import { useInvitations, useInvite, useMembers, useRevokeInvitation } from "@/lib/team";

import { FormField } from "../auth/form-field";

const dateFormat = new Intl.DateTimeFormat("en-KE", {
  day: "numeric",
  month: "short",
  timeZone: "Africa/Nairobi",
});

/** Members of the workspace, and for owners and admins, invitations. */
export function Team({ me }: { me: Me }) {
  const role = me.active_workspace?.role;
  const canInvite = grantableRoles(role).length > 0;

  return (
    <Card>
      <CardHeader>
        <CardTitle>Team</CardTitle>
        <CardDescription>People who can work in this workspace.</CardDescription>
      </CardHeader>
      <CardContent className="flex flex-col gap-6">
        <MemberList />
        {canInvite && (
          <>
            <Separator />
            {me.user.email_verified ? (
              <InviteForm roles={grantableRoles(role)} />
            ) : (
              <p className="text-sm text-muted-foreground">
                Confirm your email address to invite people.
              </p>
            )}
            <PendingInvitations role={role} />
          </>
        )}
      </CardContent>
    </Card>
  );
}

function MemberList() {
  const members = useMembers();
  if (members.isPending) return <p className="text-sm text-muted-foreground">Loading members…</p>;
  if (members.isError) {
    return <p className="text-sm text-destructive">{problemOf(members.error)?.title}</p>;
  }
  return (
    <ul className="flex flex-col gap-3" aria-label="Members">
      {members.data.map((m) => (
        <li key={m.membership_id} className="flex items-center justify-between gap-4 text-sm">
          <div className="min-w-0">
            <p className="truncate font-medium">{m.display_name}</p>
            <p className="truncate text-muted-foreground">{m.email}</p>
          </div>
          <span className="shrink-0 text-muted-foreground">
            {m.active ? ROLE_LABELS[m.role] : "Deactivated"}
          </span>
        </li>
      ))}
    </ul>
  );
}

function InviteForm({ roles }: { roles: Role[] }) {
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

function PendingInvitations({ role }: { role: Role | undefined }) {
  const invitations = useInvitations(true);
  const revoke = useRevokeInvitation();
  const revocable = new Set(grantableRoles(role));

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
            canRevoke={revocable.has(i.role)}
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
