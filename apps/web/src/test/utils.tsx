import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render } from "@testing-library/react";
import type { ReactElement } from "react";
import { vi } from "vitest";

/** Renders with a fresh, non-retrying query client. */
export function renderWithClient(ui: ReactElement) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  return render(<QueryClientProvider client={client}>{ui}</QueryClientProvider>);
}

/** Stubs fetch with a single JSON response and returns the mock. */
export function stubFetch(status: number, body: unknown) {
  const fetchMock = vi.fn<(request: Request) => Promise<Response>>(
    async () =>
      new Response(JSON.stringify(body), {
        status,
        headers: {
          "Content-Type": status >= 400 ? "application/problem+json" : "application/json",
        },
      }),
  );
  vi.stubGlobal("fetch", fetchMock);
  return fetchMock;
}

export const ME = {
  user: {
    id: "01a25a17-6a17-7451-83c8-cab89c4a909f",
    email: "wanjiru@duka.co.ke",
    display_name: "Wanjiru",
    email_verified: false,
  },
  active_workspace: { id: "w1", name: "Duka Ltd", role: "owner" },
  workspaces: [{ id: "w1", name: "Duka Ltd", role: "owner" }],
};
