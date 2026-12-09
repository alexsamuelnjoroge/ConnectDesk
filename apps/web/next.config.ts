import type { NextConfig } from "next";

// Where the Rust API listens. The browser never calls it directly: it calls
// /api/* on this app's origin, and Next.js forwards the request
// (ADR-0001 decision 6). Cookies stay first-party and no CORS is needed.
const apiOrigin = process.env.API_ORIGIN ?? "http://127.0.0.1:8080";

const nextConfig: NextConfig = {
  cacheComponents: true,
  async rewrites() {
    return [{ source: "/api/:path*", destination: `${apiOrigin}/api/:path*` }];
  },
  partialPrefetching: true,
  turbopack: {
    rules: {
      "*.css": {
        loaders: ["@tailwindcss/turbopack"],
        as: "*.css",
      },
    },
  },
};

export default nextConfig;
