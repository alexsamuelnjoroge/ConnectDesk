"use client";

import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { type Me, problemOf } from "@/lib/api";
import { actorName, describeEvent } from "@/lib/audit";
import { can } from "@/lib/roles";
import { useAuditEvents, useMembers } from "@/lib/team";

import { AppShell } from "./app-shell";

const timeFormat = new Intl.DateTimeFormat("en-KE", {
  day: "numeric",
  month: "short",
  year: "numeric",
  hour: "2-digit",
  minute: "2-digit",
  timeZone: "Africa/Nairobi",
});

export function Activity() {
  return (
    <AppShell>
      {(me) => <ActivityContent key={me.active_workspace?.id ?? "none"} me={me} />}
    </AppShell>
  );
}

function ActivityContent({ me }: { me: Me }) {
  const workspace = me.active_workspace;
  return (
    <Card>
      <CardHeader>
        <CardTitle>Activity</CardTitle>
        <CardDescription>
          Changes to {workspace?.name ?? "this workspace"}: invitations, roles and access.
        </CardDescription>
      </CardHeader>
      <CardContent>
        {can(workspace, "audit.read") ? (
          <EventList />
        ) : (
          <p className="text-sm text-muted-foreground">
            Only owners and administrators can see this workspace&apos;s activity.
          </p>
        )}
      </CardContent>
    </Card>
  );
}

function EventList() {
  const events = useAuditEvents();
  const members = useMembers();

  if (events.isPending) return <p className="text-sm text-muted-foreground">Loading activity…</p>;
  // A failed "Load more" also puts the query in error; keep what's loaded.
  if (!events.data) {
    return <p className="text-sm text-destructive">{problemOf(events.error)?.title}</p>;
  }
  const all = events.data.pages.flatMap((page) => page.data);
  if (all.length === 0) {
    return <p className="text-sm text-muted-foreground">Nothing has happened yet.</p>;
  }

  return (
    <div className="flex flex-col gap-4">
      <ol className="flex flex-col gap-3" aria-label="Activity">
        {all.map((event) => (
          <li key={event.id} className="text-sm">
            <p>
              <span className="font-medium">{actorName(event)}</span>{" "}
              {describeEvent(event, members.data)}
            </p>
            <p className="text-muted-foreground">
              <time dateTime={event.occurred_at}>
                {timeFormat.format(new Date(event.occurred_at))}
              </time>
            </p>
          </li>
        ))}
      </ol>
      {events.isFetchNextPageError && (
        <p role="alert" className="text-sm text-destructive">
          {problemOf(events.error)?.title ?? "Couldn't load more."}
        </p>
      )}
      {events.hasNextPage && (
        <Button
          variant="outline"
          size="sm"
          className="self-start"
          disabled={events.isFetchingNextPage}
          onClick={() => events.fetchNextPage()}
        >
          {events.isFetchingNextPage ? "Loading…" : "Load more"}
        </Button>
      )}
    </div>
  );
}
