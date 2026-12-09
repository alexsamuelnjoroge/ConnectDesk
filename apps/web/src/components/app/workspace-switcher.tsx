"use client";

import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import type { Me } from "@/lib/api";
import { useSwitchWorkspace } from "@/lib/session";

interface Props {
  workspaces: Me["workspaces"];
  activeId: string | null;
}

/** Lists the user's workspaces; a single workspace is shown as plain text. */
export function WorkspaceSwitcher({ workspaces, activeId }: Props) {
  const switchWorkspace = useSwitchWorkspace();

  if (workspaces.length <= 1) {
    return <span className="text-sm text-muted-foreground">{workspaces[0]?.name}</span>;
  }

  const items = workspaces.map((w) => ({ value: w.id, label: w.name }));
  return (
    <Select
      items={items}
      value={activeId}
      onValueChange={(id) => {
        if (typeof id === "string" && id !== activeId) switchWorkspace.mutate(id);
      }}
      disabled={switchWorkspace.isPending}
    >
      <SelectTrigger aria-label="Workspace" size="sm" className="min-w-40">
        <SelectValue placeholder="Choose a workspace" />
      </SelectTrigger>
      <SelectContent>
        {items.map((item) => (
          <SelectItem key={item.value} value={item.value}>
            {item.label}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
}
