"use client";

import {
  useMutation,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";

import {
  ApiProblemError,
  api,
  asProblem,
  networkProblem,
  type Me,
} from "./api";

export const meQueryKey = ["auth", "me"] as const;

/** Unwraps an openapi-fetch result, turning failures into ApiProblemError. */
async function call<T>(
  request: Promise<{ data?: { data: T }; error?: unknown; response: Response }>,
): Promise<T> {
  let result: Awaited<typeof request>;
  try {
    result = await request;
  } catch {
    throw new ApiProblemError(networkProblem());
  }
  if (result.data) return result.data.data;
  throw new ApiProblemError(asProblem(result.error, result.response.status));
}

/**
 * The signed-in user, or `null` when there is no valid session.
 * Other failures surface as errors.
 */
export function useMe() {
  return useQuery({
    queryKey: meQueryKey,
    queryFn: async (): Promise<Me | null> => {
      try {
        return await call(api.GET("/api/v1/auth/me"));
      } catch (e) {
        if (e instanceof ApiProblemError && e.problem.status === 401) return null;
        throw e;
      }
    },
    retry: false,
    staleTime: 30_000,
  });
}

export interface SignupFields {
  display_name: string;
  email: string;
  password: string;
  workspace_name: string;
}

export interface LoginFields {
  email: string;
  password: string;
}

export function useSignup() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (body: SignupFields) =>
      call(api.POST("/api/v1/auth/signup", { body })),
    onSuccess: (me) => client.setQueryData(meQueryKey, me),
  });
}

export function useLogin() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (body: LoginFields) =>
      call(api.POST("/api/v1/auth/login", { body })),
    onSuccess: (me) => client.setQueryData(meQueryKey, me),
  });
}

export function useLogout() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: async () => {
      // Logout always succeeds server-side; ignore network failures so the
      // user is never stuck signed in on screen.
      await api.POST("/api/v1/auth/logout").catch(() => undefined);
    },
    onSettled: () => {
      client.clear();
      client.setQueryData(meQueryKey, null);
    },
  });
}

export function useSwitchWorkspace() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (workspaceId: string) =>
      call(
        api.POST("/api/v1/session/workspace", {
          body: { workspace_id: workspaceId },
        }),
      ),
    onSuccess: (me) => {
      // Everything cached so far belongs to the previous workspace.
      client.clear();
      client.setQueryData(meQueryKey, me);
    },
  });
}
