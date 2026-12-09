import { createApiClient, type Schemas } from "@connectdesk/api-client";

/**
 * Typed client for the ConnectDesk API. Requests go to `/api/*` on this
 * app's own origin and Next.js forwards them to the Rust API, so the session
 * cookie is first-party and the browser sets the `Origin` header the API's
 * CSRF check expects.
 */
export const api = createApiClient({
  // Absolute URLs are required by fetch outside the browser (tests, SSR).
  baseUrl: typeof window === "undefined" ? "" : window.location.origin,
});

export type { Schemas };
export type Problem = Schemas["Problem"];
export type Me = Schemas["MeDto"];
export type Role = Schemas["RoleDto"];
export type Invitation = Schemas["InvitationDto"];
export type InvitationPreview = Schemas["InvitationPreviewDto"];
export type Member = Schemas["MemberDto"];

/** Thrown by data hooks so components can show the API's message. */
export class ApiProblemError extends Error {
  constructor(readonly problem: Problem) {
    super(problem.title);
    this.name = "ApiProblemError";
  }
}

/** Fallback for failures that never reached the API (network, proxy). */
export function networkProblem(): Problem {
  return {
    type: "about:blank",
    title: "Can't reach ConnectDesk. Check your connection and try again.",
    status: 0,
    code: "network_error",
  };
}

/** Reads an error body as a problem, tolerating non-problem responses. */
export function asProblem(error: unknown, status: number): Problem {
  if (error && typeof error === "object" && "code" in error && "title" in error) {
    return error as Problem;
  }
  return {
    type: "about:blank",
    title: "Something went wrong. Please try again.",
    status,
    code: "unexpected_response",
  };
}

type ApiResult<T> = Promise<{ data?: T; error?: unknown; response: Response }>;

async function settle<T>(request: ApiResult<T>) {
  try {
    return await request;
  } catch {
    throw new ApiProblemError(networkProblem());
  }
}

/** Unwraps a `{ data, meta }` response; failures become ApiProblemError. */
export async function call<T>(request: ApiResult<{ data: T }>): Promise<T> {
  const result = await settle(request);
  if (result.data) return result.data.data;
  throw new ApiProblemError(asProblem(result.error, result.response.status));
}

/** For endpoints that answer with no body (202, 204). */
export async function callEmpty(request: ApiResult<unknown>): Promise<void> {
  const result = await settle(request);
  if (result.response.ok) return;
  throw new ApiProblemError(asProblem(result.error, result.response.status));
}

/** The problem behind a failed query or mutation, if it came from the API. */
export function problemOf(error: unknown): Problem | null {
  return error instanceof ApiProblemError ? error.problem : null;
}

/** Maps `validation_failed` field errors to `{ field: message }`. */
export function fieldErrors(problem: Problem | null): Record<string, string> {
  const result: Record<string, string> = {};
  for (const { field, message } of problem?.errors ?? []) {
    result[field] ??= message;
  }
  return result;
}
