import { useSyncExternalStore } from "react";

function subscribe(onChange: () => void) {
  window.addEventListener("hashchange", onChange);
  return () => window.removeEventListener("hashchange", onChange);
}

/**
 * The `token` from the URL fragment (`#token=...`) of an emailed link.
 * Browsers never send the fragment to a server, so tokens stay out of logs.
 * `undefined` until hydrated (the server can't see the fragment), then the
 * token or `null`.
 */
export function useFragmentToken(): string | null | undefined {
  return useSyncExternalStore(
    subscribe,
    () => new URLSearchParams(window.location.hash.slice(1)).get("token"),
    () => undefined,
  );
}

/**
 * A same-site path to continue to after login, or `/`. Rejects absolute and
 * protocol-relative URLs so `?next=` can't send users to another site.
 */
export function safeNext(next: string | null | undefined): string {
  if (!next || !next.startsWith("/") || next.startsWith("//") || next.includes("\\")) {
    return "/";
  }
  return next;
}
