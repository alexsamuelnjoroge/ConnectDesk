"use client";

import Link from "next/link";
import { useRouter } from "next/navigation";
import { type FormEvent, useEffect, useId, useSyncExternalStore } from "react";

import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert";
import { Button, buttonVariants } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { Field, FieldGroup, FieldLabel } from "@/components/ui/field";
import { Input } from "@/components/ui/input";
import { type InvitationPreview, fieldErrors, problemOf } from "@/lib/api";
import { ROLE_LABELS } from "@/lib/roles";
import { useLogout, useMe } from "@/lib/session";
import { useAcceptInvitation, useInvitationPreview } from "@/lib/team";
import { useHydrated } from "@/lib/use-hydrated";
import { useFragmentToken } from "@/lib/url";

import { FormField } from "./form-field";
import { Notice } from "./notice";

/** Where the link's token waits while an existing user logs in. */
const STORAGE_KEY = "connectdesk.invitation-token";
/** Comes back here after login; the token is never put in a URL query. */
const LOGIN_AND_RETURN = "/login?next=/invitations/accept";

const noSubscribe = () => () => {};

function useInvitationToken(): string | null | undefined {
  const fromLink = useFragmentToken();
  const stored = useSyncExternalStore(
    noSubscribe,
    () => sessionStorage.getItem(STORAGE_KEY),
    () => undefined,
  );
  useEffect(() => {
    if (fromLink) sessionStorage.setItem(STORAGE_KEY, fromLink);
  }, [fromLink]);
  if (fromLink === undefined) return undefined;
  return fromLink ?? stored ?? null;
}

export function AcceptInvitation() {
  const token = useInvitationToken();
  const preview = useInvitationPreview(token);

  if (token === null || problemOf(preview.error)?.code === "invalid_token") {
    return (
      <Notice title="This invitation is no longer valid" action={{ href: "/", label: "Go to ConnectDesk" }}>
        It may have expired, been withdrawn or already been used. Ask the person who invited you
        to send a new one.
      </Notice>
    );
  }
  if (preview.isError) {
    return (
      <Notice title="We couldn't load this invitation">
        {problemOf(preview.error)?.title ?? "Something went wrong."} Reload the page to try again.
      </Notice>
    );
  }
  if (!token || !preview.data) return <Notice title="Loading invitation…" />;

  const invitation = preview.data;
  return (
    <Card>
      <CardHeader>
        <CardTitle>Join {invitation.workspace_name}</CardTitle>
        <CardDescription>
          {invitation.invited_by_name ?? "Someone"} invited you to join as{" "}
          {ROLE_LABELS[invitation.role]}.
        </CardDescription>
      </CardHeader>
      <CardContent>
        {invitation.account_exists ? (
          <JoinAsExistingUser token={token} invitation={invitation} />
        ) : (
          <CreateAccountAndJoin token={token} invitation={invitation} />
        )}
      </CardContent>
    </Card>
  );
}

interface StepProps {
  token: string;
  invitation: InvitationPreview;
}

function useAccept() {
  const router = useRouter();
  const accept = useAcceptInvitation();
  const join = (body: Parameters<typeof accept.mutate>[0]) =>
    accept.mutate(body, {
      onSuccess: () => {
        sessionStorage.removeItem(STORAGE_KEY);
        router.replace("/");
      },
    });
  return { accept, join };
}

function AcceptProblem({ error }: { error: unknown }) {
  const problem = problemOf(error);
  if (!problem || problem.code === "validation_failed") return null;
  return (
    <Alert variant="destructive">
      <AlertTitle>{problem.title}</AlertTitle>
      {problem.detail && <AlertDescription>{problem.detail}</AlertDescription>}
    </Alert>
  );
}

function CreateAccountAndJoin({ token, invitation }: StepProps) {
  const { accept, join } = useAccept();
  const hydrated = useHydrated();
  const errors = fieldErrors(problemOf(accept.error));
  const emailId = useId();

  function onSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    join({
      token,
      display_name: String(form.get("display_name") ?? ""),
      password: String(form.get("password") ?? ""),
    });
  }

  return (
    <form method="post" onSubmit={onSubmit} noValidate>
      <FieldGroup>
        <AcceptProblem error={accept.error} />
        <Field>
          <FieldLabel htmlFor={emailId}>Email</FieldLabel>
          <Input id={emailId} value={invitation.email} readOnly disabled />
        </Field>
        <FormField
          name="display_name"
          label="Your name"
          autoComplete="name"
          required
          error={errors.display_name}
        />
        <FormField
          name="password"
          label="Choose a password"
          type="password"
          autoComplete="new-password"
          description="At least 12 characters. A short phrase is easy to remember."
          required
          error={errors.password}
        />
        <Button type="submit" disabled={!hydrated || accept.isPending}>
          {accept.isPending ? "Joining…" : `Join ${invitation.workspace_name}`}
        </Button>
      </FieldGroup>
    </form>
  );
}

function JoinAsExistingUser({ token, invitation }: StepProps) {
  const router = useRouter();
  const me = useMe();
  const logout = useLogout();
  const { accept, join } = useAccept();

  if (me.isPending) return <p className="text-sm text-muted-foreground">Checking your session…</p>;

  if (!me.data) {
    return (
      <FieldGroup>
        <p className="text-sm text-muted-foreground">
          {invitation.email} already has a ConnectDesk account. Log in to accept.
        </p>
        <Link href={LOGIN_AND_RETURN} className={buttonVariants()}>
          Log in as {invitation.email}
        </Link>
      </FieldGroup>
    );
  }

  if (me.data.user.email.toLowerCase() !== invitation.email.toLowerCase()) {
    return (
      <FieldGroup>
        <Alert>
          <AlertTitle>You&apos;re logged in as {me.data.user.email}</AlertTitle>
          <AlertDescription>
            This invitation is for {invitation.email}. Log out, then log in as that account.
          </AlertDescription>
        </Alert>
        <Button
          variant="outline"
          disabled={logout.isPending}
          onClick={() =>
            logout.mutate(undefined, { onSettled: () => router.replace(LOGIN_AND_RETURN) })
          }
        >
          Log out
        </Button>
      </FieldGroup>
    );
  }

  return (
    <FieldGroup>
      <AcceptProblem error={accept.error} />
      <Button disabled={accept.isPending} onClick={() => join({ token })}>
        {accept.isPending ? "Joining…" : `Join ${invitation.workspace_name}`}
      </Button>
    </FieldGroup>
  );
}
