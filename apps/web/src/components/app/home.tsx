"use client";

import { useRouter } from "next/navigation";
import { useEffect } from "react";

import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { ApiProblemError } from "@/lib/api";
import { ROLE_LABELS } from "@/lib/roles";
import { useLogout, useMe } from "@/lib/session";

import { ResendVerification } from "./resend-verification";
import { Team } from "./team";
import { WorkspaceSwitcher } from "./workspace-switcher";

/** Signed-in landing page. The inbox replaces it in later sprints. */
export function Home() {
  const router = useRouter();
  const me = useMe();
  const logout = useLogout();

  // No valid session (expired, logged out elsewhere): go to login.
  useEffect(() => {
    if (me.data === null) router.replace("/login");
  }, [me.data, router]);

  if (me.isPending || me.data === null) {
    return <p className="p-8 text-muted-foreground">Loading…</p>;
  }

  if (me.isError) {
    const title =
      me.error instanceof ApiProblemError ? me.error.problem.title : "Something went wrong.";
    return (
      <main className="mx-auto w-full max-w-xl p-8">
        <Alert variant="destructive">
          <AlertTitle>{title}</AlertTitle>
          <AlertDescription>
            <Button variant="outline" size="sm" onClick={() => me.refetch()}>
              Try again
            </Button>
          </AlertDescription>
        </Alert>
      </main>
    );
  }

  const { user, active_workspace: active, workspaces } = me.data;

  return (
    <div className="flex flex-1 flex-col">
      <header className="flex items-center justify-between gap-4 border-b px-6 py-3">
        <p className="font-semibold tracking-tight">ConnectDesk</p>
        <div className="flex items-center gap-3">
          <WorkspaceSwitcher workspaces={workspaces} activeId={active?.id ?? null} />
          <Button
            variant="outline"
            size="sm"
            disabled={logout.isPending}
            onClick={() => logout.mutate(undefined, { onSettled: () => router.replace("/login") })}
          >
            Log out
          </Button>
        </div>
      </header>

      <main className="mx-auto flex w-full max-w-xl flex-col gap-6 p-8">
        <h1 className="text-2xl font-semibold tracking-tight">Welcome, {user.display_name}</h1>

        {!user.email_verified && (
          <Alert>
            <AlertTitle>Confirm your email</AlertTitle>
            <AlertDescription className="flex flex-col gap-3">
              <span>
                We sent a link to {user.email}. Confirm it before you invite staff or connect
                WhatsApp.
              </span>
              <ResendVerification />
            </AlertDescription>
          </Alert>
        )}

        <Card>
          <CardHeader>
            <CardTitle>{active ? active.name : "No workspace selected"}</CardTitle>
            <CardDescription>
              {active
                ? `You are signed in as ${ROLE_LABELS[active.role]}.`
                : "Choose a workspace from the menu above."}
            </CardDescription>
          </CardHeader>
          <CardContent className="text-sm text-muted-foreground">
            Your shared inbox will appear here once WhatsApp is connected.
          </CardContent>
        </Card>

        {active && <Team key={active.id} me={me.data} />}
      </main>
    </div>
  );
}
