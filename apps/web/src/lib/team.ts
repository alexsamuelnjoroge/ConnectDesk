"use client";

import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";

import { api, call, callEmpty, type Role } from "./api";
import { meQueryKey } from "./session";

const invitationsKey = ["workspace", "invitations"] as const;
const membersKey = ["workspace", "members"] as const;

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
    onSuccess: () => client.invalidateQueries({ queryKey: invitationsKey }),
  });
}

export function useRevokeInvitation() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (id: string) =>
      callEmpty(api.DELETE("/api/v1/invitations/{id}", { params: { path: { id } } })),
    onSuccess: () => client.invalidateQueries({ queryKey: invitationsKey }),
  });
}

export function useInvitationPreview(token: string | null | undefined) {
  return useQuery({
    queryKey: ["invitation-preview", token],
    queryFn: () =>
      call(api.POST("/api/v1/invitations/preview", { body: { token: token ?? "" } })),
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
