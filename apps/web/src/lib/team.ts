"use client";

import {
  type QueryClient,
  useInfiniteQuery,
  useMutation,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";

import { ApiProblemError, api, asProblem, call, callEmpty, type Role } from "./api";
import { meQueryKey } from "./session";

const invitationsKey = ["workspace", "invitations"] as const;
const membersKey = ["workspace", "members"] as const;
const auditKey = ["workspace", "audit-events"] as const;

/**
 * Refetches after a change. A fetch already in flight may have been answered
 * before the change, and `invalidateQueries` would join it rather than start
 * a new one (when the query has no data yet), so cancel it first.
 */
async function refresh(client: QueryClient, ...keys: (readonly string[])[]) {
  await Promise.all(
    keys.map(async (queryKey) => {
      await client.cancelQueries({ queryKey });
      await client.invalidateQueries({ queryKey });
    }),
  );
}

export function useMembers() {
  return useQuery({
    queryKey: membersKey,
    queryFn: () => call(api.GET("/api/v1/members")),
  });
}

export function useInvitations(enabled: boolean) {
  return useQuery({
    queryKey: invitationsKey,
    queryFn: () => call(api.GET("/api/v1/invitations")),
    enabled,
  });
}

export function useInvite() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (body: { email: string; role: Role }) =>
      call(api.POST("/api/v1/invitations", { body })),
    onSuccess: () => refresh(client, invitationsKey, auditKey),
  });
}

export function useRevokeInvitation() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (id: string) =>
      callEmpty(api.DELETE("/api/v1/invitations/{id}", { params: { path: { id } } })),
    onSuccess: () => refresh(client, invitationsKey, auditKey),
  });
}

export function useInvitationPreview(token: string | null | undefined) {
  return useQuery({
    queryKey: ["invitation-preview", token],
    queryFn: () =>
      call(
        api.POST("/api/v1/invitations/preview", {
          body: { token: token ?? "" },
        }),
      ),
    enabled: Boolean(token),
    retry: false,
  });
}

export function useAcceptInvitation() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (body: { token: string; display_name?: string; password?: string }) =>
      call(api.POST("/api/v1/invitations/accept", { body })),
    onSuccess: (me) => {
      // Now acting in the new workspace: drop the old one's data.
      client.clear();
      client.setQueryData(meQueryKey, me);
    },
  });
}

function useMemberChange<T>(request: (args: T) => ReturnType<typeof call>) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: request,
    onSuccess: () => refresh(client, membersKey, auditKey),
  });
}

export function useChangeMemberRole() {
  return useMemberChange(({ id, role }: { id: string; role: Role }) =>
    call(
      api.PATCH("/api/v1/members/{id}", {
        params: { path: { id } },
        body: { role },
      }),
    ),
  );
}

export function useDeactivateMember() {
  return useMemberChange((id: string) =>
    call(api.POST("/api/v1/members/{id}/deactivate", { params: { path: { id } } })),
  );
}

export function useReactivateMember() {
  return useMemberChange((id: string) =>
    call(api.POST("/api/v1/members/{id}/reactivate", { params: { path: { id } } })),
  );
}

/** The audit log, a page at a time (newest first). */
export function useAuditEvents() {
  return useInfiniteQuery({
    queryKey: auditKey,
    queryFn: async ({ pageParam }) => {
      const result = await api.GET("/api/v1/audit-events", {
        params: { query: pageParam ? { cursor: pageParam } : {} },
      });
      if (result.data) return result.data;
      throw new ApiProblemError(asProblem(result.error, result.response.status));
    },
    initialPageParam: null as string | null,
    getNextPageParam: (last) => last.meta.next_cursor ?? null,
  });
}
