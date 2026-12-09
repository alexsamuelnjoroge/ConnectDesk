# ADR-0001: Identity, workspaces (tenancy) and sessions

- **Status:** Accepted (2026-12-09)
- **Date:** 2026-12-09
- **Scope:** Sprint 2 — sign-up, login, sessions, workspaces, memberships, invitations
- **Related rules (CLAUDE.md):** 1 (tenant from session, never from client), 2 (isolation tests),
  3 (UUIDv7, timestamptz), 9 (secrets), 10 (API conventions), 11 (audit), 13 (no unwrap)

## Context

Every later feature (channels, conversations, messages) is owned by a tenant. How a request
becomes "user U acting in workspace W with role R" must be settled before anything else is built,
because it is very expensive to change once tenant-owned data exists.

## Decisions

### 1. A workspace is the tenant

- `workspaces.id` **is** the tenant id. Every tenant-owned table has a `tenant_id uuid NOT NULL
  REFERENCES workspaces(id)`.
- Users are **global**: one person (one email) can belong to several workspaces through
  `memberships`. This supports agencies, owners with two businesses, and consultants, and costs
  little now.

### 2. Tables

| Table | Tenant-owned? | Key columns |
|---|---|---|
| `users` | no (global) | `id`, `email citext UNIQUE`, `password_hash`, `display_name`, `email_verified_at`, `created_at`, `updated_at` |
| `workspaces` | is the tenant | `id`, `name`, `time_zone` (default `Africa/Nairobi`), `created_at`, `updated_at` |
| `memberships` | yes | `id`, `tenant_id`, `user_id`, `role`, `status` (`active` / `deactivated`), timestamps; `UNIQUE (tenant_id, user_id)` |
| `sessions` | no (belongs to a user) | `id`, `user_id`, `token_hash bytea UNIQUE`, `active_tenant_id NULL`, `created_at`, `last_seen_at`, `expires_at`, `ip`, `user_agent` |
| `invitations` | yes | `id`, `tenant_id`, `email citext`, `role`, `token_hash bytea UNIQUE`, `invited_by`, `expires_at`, `accepted_at`, `revoked_at`, `created_at`; one *pending* invite per `(tenant_id, email)` |
| `user_tokens` | no | `id`, `user_id`, `purpose` (`verify_email` / `reset_password`), `token_hash`, `expires_at`, `used_at` |

- IDs are UUIDv7 generated in Rust; all timestamps `timestamptz` (UTC).
- `role` is `text` with a `CHECK` constraint: `owner`, `admin`, `supervisor`, `agent`, `analyst`,
  `billing_manager`. Sprint 2 stores roles; Sprint 3 adds the permission matrix.
- Invariant: a workspace always has at least one active `owner` (enforced in the application
  layer inside the same transaction as any role change or deactivation).

### 3. Passwords

- **Argon2id**, OWASP baseline parameters: memory 19 MiB, 2 iterations, parallelism 1. The PHC
  string stores the parameters, so they can be raised later; hashes are upgraded on next login.
- Hashing runs on `tokio::task::spawn_blocking` so it never stalls the async runtime.
- Policy: 12–128 characters, no composition rules (NIST SP 800-63B). Reject the user's own email
  as a password.
- Responses never reveal whether an email is registered (sign-up, login and reset all answer the
  same way).

### 4. Sessions

- On login, generate a 32-byte random token. The browser gets it in a cookie; the database stores
  only its **SHA-256 hash**, so a database leak does not expose live sessions.
- Cookie `cd_session`: `HttpOnly`, `Secure` (relaxed only on `localhost`), `SameSite=Lax`, `Path=/`.
- Lifetime: **7 days idle, 30 days absolute** (configurable). `last_seen_at` is updated at most
  once a minute to avoid a write per request.
- Logout deletes the session. A password change or reset deletes all of the user's other sessions.
- Expired sessions are deleted by a periodic cleanup (a background job once the job queue exists
  in Sprint 4; until then, a cleanup at API startup).

### 5. From cookie to tenant context (rule 1)

The client never sends a tenant id. Every authenticated request goes through one Axum extractor:

```
cookie → hash → sessions row (not expired) → users row
       → session.active_tenant_id → memberships row (status = active)
       → TenantContext { tenant_id, user_id, membership_id, role }
```

- Handlers for tenant data take `TenantContext`; repositories take `tenant_id` from it and every
  query filters on it. There is no other way to obtain a tenant id inside a handler.
- Switching workspace: `POST /api/v1/session/workspace { workspace_id }` checks for an active
  membership, then updates `sessions.active_tenant_id`. If the user has no membership there, the
  answer is **404**, not 403, so other tenants' ids cannot be probed.
- Isolation tests (rule 2): for memberships and invitations, a user in workspace A attempts to
  read, list, change and accept resources of workspace B and must get 404 or an empty list.

### 6. Same origin for web and API

The browser talks to one origin. Next.js forwards `/api/*` to the Rust API (a rewrite in
`next.config.ts` in development; a reverse proxy in production). Cookies are first-party, no CORS
configuration is needed, and `SameSite=Lax` stays effective.

**CSRF:** besides `SameSite=Lax`, every state-changing request (`POST/PUT/PATCH/DELETE`) must
carry an `Origin` header that matches the configured app origin; otherwise 403.

### 7. Brute-force protection (no Redis, rule 12)

- Per IP: an in-process rate limiter on auth endpoints (fine while we run one API instance).
- Per account: failed attempts are counted in PostgreSQL; after 10 failures in 15 minutes, login
  for that email is refused for 15 minutes. The response looks the same as a wrong password.

### 8. Flows

**Sign-up** — `POST /api/v1/auth/signup { display_name, email, password, workspace_name }`
creates the user, the workspace and an `owner` membership in **one transaction**, logs the user
in, and sends a verification email.

**Email verification** — the user can use the app immediately, but must verify before **inviting
staff or connecting a channel**. This keeps sign-up fast while preventing abuse of someone else's
email address.

**Login / logout** — `POST /api/v1/auth/login`, `POST /api/v1/auth/logout`,
`GET /api/v1/auth/me` (user, memberships, active workspace).

**Password reset** — `POST /api/v1/auth/password-reset` (always 202), then
`POST /api/v1/auth/password-reset/confirm { token, new_password }`. Tokens are single-use and
expire after 1 hour.

**Invitations** — owners and admins only:
- `POST /api/v1/invitations { email, role }`. Inviting someone already pending replaces the old
  invite. Tokens expire after 7 days and are single-use. Nobody can invite with a role higher
  than their own, and only an owner can invite an owner.
- `GET /api/v1/invitations` and `DELETE /api/v1/invitations/{id}` (revoke).
- `POST /api/v1/invitations/accept { token, ... }`:
  - If the email has no account, the invitee sets a name and password; the email counts as
    verified, because they received the link.
  - If the email has an account, the invitee must be logged in **as that email**; the membership
    is added.

### 9. Email delivery

Sprint 2 sends email through a `Mailer` trait (SMTP via `lettre`; Mailpit locally) **directly
from the request**. Sprint 4 moves sending to the outbox and job queue. A failed send is logged
and can be retried with "resend invitation"; it never rolls back the sign-up or invitation.

### 10. API conventions established in Sprint 2

- Success responses use `{ "data": ..., "meta": {...} }` (rule 10).
- Errors use RFC 9457 problem details (`application/problem+json`), produced by one
  `ApiError` type in the API crate. Validation errors list the failing fields.
- Auth errors are deliberately vague (`invalid credentials`).

### 11. Audit

The audit log arrives in Sprint 3. Sprint 2 code emits a structured `tracing` event for each
sensitive action (role change, invitation created, revoked or accepted, member deactivated) at the
point where the Sprint 3 audit write will go.

## Not in Sprint 2

TOTP 2FA, OIDC/SSO, account deletion, workspace deletion, changing email, the permission matrix
(Sprint 3), audit table (Sprint 3), and job-queue delivery of email (Sprint 4).

## Review outcome (2026-12-09)

All proposals were accepted as written. Any of them can be revisited later with a new ADR.

1. People can belong to multiple workspaces.
2. Sessions last 7 days idle and 30 days absolute.
3. Email verification is required before inviting staff or connecting a channel, not before the
   first login.
4. Password reset is built in Sprint 2.
5. Email is sent directly from the request until the Sprint 4 outbox and job queue replace it.

## Amendments

**2026-12-09: sign-up reports a taken email.** Decision 3 said sign-up would not reveal whether an
email is registered, but decision 8 logs new users in immediately, and the two conflict: a
"successful" sign-up for a taken email cannot log anyone in. Sign-up therefore answers
`409 email_taken`. Login and password reset still reveal nothing, and the per-IP rate limit
(decision 7) limits the use of sign-up to probe for addresses.
