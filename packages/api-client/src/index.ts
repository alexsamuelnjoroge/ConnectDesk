// Typed client for the ConnectDesk API.
//
// `schema.d.ts` is generated from `openapi.json`, which is exported from the
// Rust API code. Never edit either by hand; regenerate with:
//   cargo run -p connectdesk-api --bin export-openapi
//   pnpm --filter @connectdesk/api-client generate
import createClient from "openapi-fetch";

import type { components, paths } from "./schema";

export type { components, paths };
export type Schemas = components["schemas"];

export interface ApiClientOptions {
  /** API origin, e.g. "http://localhost:8080". */
  baseUrl: string;
}

export function createApiClient({ baseUrl }: ApiClientOptions) {
  return createClient<paths>({
    baseUrl,
    // Session cookies (Sprint 2) must be sent with every request.
    credentials: "include",
  });
}

export type ApiClient = ReturnType<typeof createApiClient>;
