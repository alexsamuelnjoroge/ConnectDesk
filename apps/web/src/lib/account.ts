"use client";

import { useMutation, useQueryClient } from "@tanstack/react-query";

import { api, callEmpty } from "./api";
import { meQueryKey } from "./session";

export function useVerifyEmail() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (token: string) =>
      callEmpty(api.POST("/api/v1/auth/verify-email", { body: { token } })),
    onSuccess: () => client.invalidateQueries({ queryKey: meQueryKey }),
  });
}

export function useResendVerification() {
  return useMutation({
    mutationFn: () => callEmpty(api.POST("/api/v1/auth/verify-email/resend")),
  });
}

export function useRequestPasswordReset() {
  return useMutation({
    mutationFn: (email: string) =>
      callEmpty(api.POST("/api/v1/auth/password-reset", { body: { email } })),
  });
}

export function useResetPassword() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (body: { token: string; new_password: string }) =>
      callEmpty(api.POST("/api/v1/auth/password-reset/confirm", { body })),
    // Every session of the account just ended.
    onSuccess: () => {
      client.clear();
      client.setQueryData(meQueryKey, null);
    },
  });
}
