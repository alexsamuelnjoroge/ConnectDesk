import { defineConfig, devices } from "@playwright/test";

import { BASE_URL, randomTestIp } from "./e2e/helpers";

/**
 * End-to-end tests drive a real browser against the real web app and Rust
 * API, backed by the local PostgreSQL and Mailpit from Docker Compose
 * (migrations must be applied). Already-running servers are reused.
 */
export default defineConfig({
  testDir: "./e2e",
  // Keep results outside the app: the Next.js dev server watches this folder,
  // and writes here (traces, screenshots) trigger endless rebuilds/reloads.
  outputDir: "../../target/playwright",
  fullyParallel: true,
  forbidOnly: !!process.env.CI,
  retries: process.env.CI ? 1 : 0,
  reporter: process.env.CI ? "github" : "list",
  use: {
    baseURL: BASE_URL,
    trace: "retain-on-failure",
    // A fresh rate-limit budget per run (see randomTestIp).
    extraHTTPHeaders: { "X-Forwarded-For": randomTestIp() },
  },
  projects: [{ name: "chromium", use: { ...devices["Desktop Chrome"] } }],
  webServer: [
    {
      // Run from the repo root so the API finds .env.
      command: "cargo run -p connectdesk-api",
      cwd: "../..",
      url: "http://127.0.0.1:8080/health/ready",
      reuseExistingServer: !process.env.CI,
      timeout: 300_000,
    },
    {
      command: process.env.CI ? "pnpm start" : "pnpm dev",
      url: "http://localhost:3000/login",
      reuseExistingServer: !process.env.CI,
      timeout: 120_000,
    },
  ],
});
