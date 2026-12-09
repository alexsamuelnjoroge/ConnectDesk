import { afterEach, expect, test, vi } from "vitest";

import { createApiClient } from "./index";

afterEach(() => {
  vi.unstubAllGlobals();
});

test("GET /health calls the API origin and returns typed data", async () => {
  const fetchMock = vi.fn(
    async (_request: Request) =>
      new Response(JSON.stringify({ status: "ok", version: "0.1.0" }), {
        status: 200,
        headers: { "Content-Type": "application/json" },
      }),
  );
  vi.stubGlobal("fetch", fetchMock);

  const api = createApiClient({ baseUrl: "http://localhost:8080" });
  const { data, error } = await api.GET("/health");

  expect(error).toBeUndefined();
  expect(data?.status).toBe("ok");
  const request = fetchMock.mock.calls[0]?.[0];
  expect(request?.url).toBe("http://localhost:8080/health");
  expect(request?.credentials).toBe("include");
});
