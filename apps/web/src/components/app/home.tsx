"use client";

import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import type { Me } from "@/lib/api";
import { ROLE_LABELS } from "@/lib/roles";

import { AppShell } from "./app-shell";
import { ResendVerification } from "./resend-verification";
import { Team } from "./team";

/** Signed-in landing page. The inbox replaces it in later sprints. */
export function Home() {
  return <AppShell>{(me) => <HomeContent me={me} />}</AppShell>;
}

function HomeContent({ me }: { me: Me }) {
  const { user, active_workspace: active } = me;
  return (
    <>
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

      {active && <Team key={active.id} me={me} />}
    </>
  );
}
