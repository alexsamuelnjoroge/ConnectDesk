import { NextResponse, type NextRequest } from "next/server";

/** Must match the API's cookie name (apps/api/src/session_cookie.rs). */
const SESSION_COOKIE = "cd_session";

/**
 * Sends visitors without a session cookie to the login page before any
 * signed-in page renders. This is only a convenience: the cookie is not
 * validated here, and the API checks the session on every request.
 */
export function proxy(request: NextRequest) {
  if (request.cookies.has(SESSION_COOKIE)) return NextResponse.next();
  return NextResponse.redirect(new URL("/login", request.url));
}

export const config = {
  // Everything except the API, Next.js internals, static files and the
  // public auth pages.
  matcher: [
    "/((?!api/|_next/|favicon.ico|login|signup|verify-email|forgot-password|reset-password|invitations/accept|.*\\.[a-zA-Z0-9]+$).*)",
  ],
};
