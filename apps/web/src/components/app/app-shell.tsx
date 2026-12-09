"use client";

import Link from "next/link";
import { useRouter } from "next/navigation";
import { type ReactNode, useEffect } from "react";

import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert";
import { Button } from "@/components/ui/button";
import { type Me, problemOf } from "@/lib/api";
import { can } from "@/lib/roles";
import { useLogout, useMe } from "@/lib/session";

import { WorkspaceSwitcher } from "./workspace-switcher";

/**
 * The signed-in frame: waits for the session, sends visitors without one to
 * the login page, and shows the header. `children` gets the user.
 */
export function AppShell({ children }: { children: (me: Me) => ReactNode }) {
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
    return (
      <main className="mx-auto w-full max-w-xl p-8">
        <Alert variant="destructive">
          <AlertTitle>{problemOf(me.error)?.title ?? "Something went wrong."}</AlertTitle>
          <AlertDescription>
            <Button variant="outline" size="sm" onClick={() => me.refetch()}>
              Try again
            </Button>
          </AlertDescription>
        </Alert>
      </main>
    );
  }

  const { active_workspace: active, workspaces } = me.data;
  return (
    <div className="flex flex-1 flex-col">
      <header className="flex items-center justify-between gap-4 border-b px-6 py-3">
        <nav className="flex items-center gap-4 text-sm">
          <Link href="/" className="font-semibold tracking-tight">
            ConnectDesk
          </Link>
          {can(active, "audit.read") && (
            <Link href="/activity" className="text-muted-foreground hover:text-foreground">
              Activity
            </Link>
          )}
        </nav>
        <div className="flex items-center gap-3">
          <WorkspaceSwitcher workspaces={workspaces} activeId={active?.id ?? null} />
          <Button
            variant="outline"
            size="sm"
            disabled={logout.isPending}
            onClick={() =>
              logout.mutate(undefined, {
                onSettled: () => router.replace("/login"),
              })
            }
          >
            Log out
          </Button>
        </div>
      </header>
      <main className="mx-auto flex w-full max-w-xl flex-col gap-6 p-8">{children(me.data)}</main>
    </div>
  );
}
