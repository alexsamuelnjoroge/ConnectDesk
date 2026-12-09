# ADR-0002: Permissions, audit log and tenant-isolation guards

- **Status:** Proposed
- **Date:** 2026-12-09
- **Scope:** Sprint 3: roles and permissions, member management, audit log, tenant-isolation
  guards and tests
- **Builds on:** ADR-0001 (workspaces are tenants; `TenantContext` is the only source of a
  tenant id)
- **Related rules (CLAUDE.md):** 1 (tenant from session), 2 (isolation in queries and tests),
  10 (API conventions, cursor pagination), 11 (audit sensitive actions)

## Context

Sprint 2 stores a role per membership, and has one hard-coded check: owners and administrators
may invite. Everything Sprint 4 onwards builds (channels, contacts, conversations) needs a single,
tested way to ask "may this member do X here?", and a record of who changed what.

The planning document proposes ~35 permission codes, custom roles, departments and resource-level
rules. The pilot needs a small, fixed subset that can grow without rework.

## Decisions

### 1. Permissions are code, roles are fixed

- `Permission` is an enum in `crates/domain`; each value has a stable code such as
  `members.invite` (the planning document's names).
- Each of the six roles maps to a fixed set of permissions in one pure function, unit-tested
  against the table below. **No roles/permissions tables and no custom roles** in the pilot.
  When customers need custom roles, the same codes move into tables without changing call sites.
- A permission that guards a feature not built yet is declared now, so later sprints don't
  re-decide the matrix, but it is enforced only when its feature lands.

### 2. The matrix

✓ = granted. O = Owner, A = Administrator, S = Supervisor, Ag = Agent, An = Analyst,
B = Billing manager.

| Permission | O | A | S | Ag | An | B | Enforced from |
|---|---|---|---|---|---|---|---|
| `workspace.read` | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | Sprint 2 |
| `workspace.manage` | ✓ | ✓ | | | | | when workspace settings exist |
| `members.read` | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | Sprint 3 |
| `members.invite` | ✓ | ✓ | | | | | Sprint 3 |
| `members.manage` (change role, deactivate, reactivate) | ✓ | ✓ | | | | | Sprint 3 |
| `audit.read` | ✓ | ✓ | | | | | Sprint 3 |
| `channels.read` | ✓ | ✓ | ✓ | ✓ | | | Sprint 4 |
| `channels.manage` (connect, disconnect) | ✓ | ✓ | | | | | Sprint 4 |
| `contacts.read` | ✓ | ✓ | ✓ | ✓ | | | Sprint 4 |
| `contacts.write` | ✓ | ✓ | ✓ | ✓ | | | Sprint 4 |
| `conversations.read` (assigned to me, or unassigned) | ✓ | ✓ | ✓ | ✓ | | | Sprint 6 |
| `conversations.read_all` | ✓ | ✓ | ✓ | | | | Sprint 6 |
| `conversations.assign` (assign others, reassign) | ✓ | ✓ | ✓ | | | | Sprint 6 |
| `conversations.resolve` | ✓ | ✓ | ✓ | ✓ | | | Sprint 6 |
| `messages.send` | ✓ | ✓ | ✓ | ✓ | | | Sprint 6 |
| `notes.create` | ✓ | ✓ | ✓ | ✓ | | | Sprint 6 |
| `analytics.read` | ✓ | ✓ | ✓ | | ✓ | | broader MVP |
| `billing.read` | ✓ | | | | | ✓ | billing readiness |
| `billing.manage` | ✓ | | | | | ✓ | billing readiness |

Notes:
- Administrators get everything except billing: in a 5–50 person business the owner usually
  keeps the money side.
- The planning document's `contacts.create/update/merge` are one `contacts.write` until merge
  exists.
- Agents claiming an unassigned conversation (as opposed to assigning someone else) is a Sprint 6
  decision.

### 3. Role hierarchy for member changes

The Sprint 2 grant rule extends to every change to a member:

- An owner may give or take away any role, including owner.
- An administrator may change members who are not owners, to any role except owner.
- Nobody changes their own role or deactivates themselves through these endpoints (a "leave
  workspace" action can come later).
- **A workspace always keeps at least one active owner.** Changes that would remove the last one
  are refused with `409 last_owner`. The check runs in the same transaction, with the workspace's
  owner memberships locked (`FOR UPDATE`), so two owners can't demote each other at once.
- Deactivation takes effect on the member's next request: `TenantContext` is rebuilt from an
  active membership on every request (ADR-0001). Their sessions stay valid for their other
  workspaces.

### 4. One enforcement point

- `TenantContext::require(permission)` returns `403 forbidden` unless the role grants it. Every
  use case that reads or changes tenant data calls it first. A missing context fails closed
  (ADR-0001: no context without an active membership).
- `GET /auth/me` returns the active workspace's `permissions` and `grantable_roles`. The web app
  uses them to show or hide controls; hiding is convenience only, the API always checks.

### 5. Audit log

Table `audit_events`:

| Column | Notes |
|---|---|
| `id uuid` | UUIDv7, so ids sort by time |
| `tenant_id uuid NOT NULL` | references `workspaces` |
| `actor_type text` | `user` or `system` (jobs, from Sprint 4) |
| `actor_user_id uuid NULL` | the member who acted |
| `action text` | e.g. `member.role_changed` |
| `resource_type text`, `resource_id uuid NULL` | what was acted on |
| `metadata jsonb` | details, e.g. `{"from": "agent", "to": "supervisor"}` |
| `ip inet NULL` | the client address (ADR-0001 / rate limiting resolve it) |
| `occurred_at timestamptz` | |

- **Written in the same transaction as the change**, so no change commits without its record,
  and no record exists for a change that rolled back.
- **Append-only:** a trigger rejects `UPDATE` and `DELETE`. Retention is an open ODPC question;
  when it's decided, a purge runs as a migration-defined function, not as application code.
- Only successful actions are recorded. Refused attempts go to the `tracing` logs.
- No secrets in metadata (no tokens, no password material). Emails of invitees are recorded:
  they are personal data, covered by the retention decision above.
- Sprint 3 records: `workspace.created`, `invitation.created`, `invitation.revoked`,
  `invitation.accepted`, `member.role_changed`, `member.deactivated`, `member.reactivated`.
  Sprint 4 adds channel connect/disconnect; exports and deletions are recorded when they exist.
- Account-level events that belong to no workspace (password reset, email verification) stay in
  the `tracing` logs for now.
- Deferred from the planning design: `outcome` (only successes are recorded) and
  `correlation_id` (comes with OpenTelemetry).
- `GET /api/v1/audit-events` (`audit.read`), newest first, cursor-paginated.

### 6. Cursor pagination

- First paginated endpoint; the pattern for all later lists. `?limit=` (default 25, max 100) and
  `?cursor=`; the response's `meta.next_cursor` is `null` on the last page.
- The cursor is opaque to clients (base64url). Inside, it is the last row's UUIDv7 id: ids sort
  by time, so `WHERE id < $cursor ORDER BY id DESC` is a stable keyset query with no offset.
- **Exception:** members and invitations lists stay unpaginated. They are bounded by the number
  of staff (5–50 in the target market) and the team screen needs them whole. Revisit for
  Contact Centre customers.

### 7. Tenant-isolation guards

- **Queries:** every repository function for tenant-owned data takes the tenant id from a
  `TenantContext` and filters by it in SQL, including `UPDATE` and `DELETE`. A resource in another
  workspace is `404`, never `403`, so its existence isn't revealed.
- **Schema test:** a test reads the database catalogue and fails if any table, other than an
  explicit list of global tables (`users`, `workspaces`, `sessions`, `user_tokens`,
  `login_failures`), lacks a `tenant_id uuid NOT NULL` that references `workspaces` and leads an
  index. New tables can't skip tenancy by accident.
- **HTTP tests:** for each tenant-owned resource, a test with two workspaces checks that lists
  don't leak and that reading or changing the other workspace's ids answers `404` with nothing
  changed.
- **Route inventory** (`apps/api/tests/isolation.rs`): every operation in the OpenAPI document is
  classified as public, logged-in or workspace-scoped, and a workspace-scoped one names its
  cross-tenant test, which must exist. An unclassified new endpoint fails the build. The same
  file calls every non-public endpoint without a session and expects `401`.
- **PostgreSQL Row-Level Security: deferred.** It needs a per-transaction `SET LOCAL` of the
  tenant id on pooled connections and a non-owner database role, which is real complexity. The
  application checks above are enforced and tested. Revisit before general availability, or
  earlier if anything other than the API (reporting, support tooling) reads tenant data.

## Consequences

- Sprint 4+ features call `ctx.require(Permission::…)` and get the matrix for free; the matrix
  test pins it.
- The UI never re-implements role rules (the Sprint 2 `grantableRoles` copy in the web app goes).
- Audit writes add one insert to each sensitive transaction.
- Custom roles, departments and resource-level restrictions remain future work; the permission
  codes are the seam for them.
