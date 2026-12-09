# ConnectDesk — Project Guide for Claude Code

## What we are building
ConnectDesk is a Kenya-first, 3CX-inspired business communications platform. Customers message a
business through normal WhatsApp (and later website chat and phone calls); the business's staff
handle every conversation from one shared, multi-tenant web inbox.

**Differentiators (build later, design for now):**
- **Conversation-to-Resolution Engine** — every conversation gets an owner, follow-ups and a
  recorded outcome.
- **Business Pulse** — deterministic operational signals: unanswered chats, overdue follow-ups,
  unassigned enquiries, growing backlogs, disconnected channels.

**Initial market:** Nairobi SMEs, 5–50 staff, already using WhatsApp (retail, e-commerce, logistics first).
**Candidate pricing (unvalidated):** Starter KES 3,000 / Business KES 9,000 / Contact Centre from KES 20,000 per month.

## Working arrangement
- The developer builds this together with Claude in VS Code. Explain decisions briefly, keep
  changes small and reviewable, and run tests/linters before saying something works.
- Original planning conversation (ChatGPT, ~1.2 MB): `docs/reference/ConnectDesk-full-conversation.md`.
  It is reference material, not a build list. The specs there are far larger than the pilot needs.

## Technology (Rust backend + TypeScript web app)
| Part | Choice |
|---|---|
| Backend | Rust (stable) — Axum + Tokio, modular monolith |
| Database | PostgreSQL + SQLx (compile-time checked queries), `sqlx migrate` SQL migrations |
| Background jobs | PostgreSQL job table processed with `FOR UPDATE SKIP LOCKED` + leases; transactional outbox |
| Real-time | Axum WebSockets (`/realtime`) |
| Auth | Server-managed sessions (secure HTTP-only cookies), Argon2id password hashing, TOTP 2FA; OIDC/Keycloak only if enterprise needs it later |
| API contract | OpenAPI 3.1 generated from Rust with `utoipa`; TypeScript client generated for the web app |
| Errors / logs | `thiserror`/`anyhow`, `tracing` + OpenTelemetry |
| Web app | Next.js (App Router) + TypeScript + Tailwind + shadcn/ui |
| Monorepo | Cargo workspace + pnpm workspaces |
| Files | S3-compatible storage (MinIO locally) |
| Local dev | Docker Compose (Postgres, MinIO, Mailpit) |
| CI | GitHub Actions: `cargo fmt`, `clippy -D warnings`, `cargo test`, web lint/typecheck/test |
| Tests | Rust unit + integration tests against a real Postgres; Vitest; Playwright e2e |
| Later | Flutter mobile; Asterisk/FreeSWITCH voice; AI provider layer |

## Repository layout
```
apps/api            Rust binary: HTTP API, webhooks, WebSocket gateway
apps/worker         Rust binary: background job processor
apps/web            Next.js staff web app
apps/chat-widget    Embeddable website chat (Stage 3)
crates/domain       Entities, state machines, business rules (no I/O)
crates/application  Use cases, permission checks, transactions
crates/infrastructure  SQLx repositories, storage, outbox, job queue
crates/provider-adapters  WhatsApp Cloud API adapter (later: others)
crates/shared       IDs (UUIDv7), errors, config, tenant context
packages/api-client Generated TypeScript client from OpenAPI
packages/ui         Shared React components
database/migrations SQL migrations
infra/docker        docker-compose and Dockerfiles
docs/               Decisions (docs/decisions/ADR-*.md), runbooks, reference
```

## Common commands
```
docker compose -f infra/docker/docker-compose.yml up -d   # Postgres + Mailpit
sqlx migrate run --source database/migrations             # apply migrations to the dev DB
cargo run -p connectdesk-api                              # API on :8080
pnpm dev:web                                              # web app on :3000
cargo test --workspace && pnpm test                       # all tests (Docker must be running)
pnpm --filter @connectdesk/web test:e2e                   # Playwright: real browser + API + DB
```
Don't run `pnpm add`/`install` while `next dev` is running: it can leave the dev server in a
broken state (page reload loop). Restart the dev server afterwards.
After changing **SQL in `query!` macros**: `cargo sqlx prepare --workspace` and commit `.sqlx/`
(CI compiles offline from it).
After changing **API endpoints/schemas**: `cargo run -p connectdesk-api --bin export-openapi`,
then `pnpm --filter @connectdesk/api-client generate`, and commit both (tests/CI check this).

Adding a **tenant-owned table**: `tenant_id uuid NOT NULL REFERENCES workspaces (id)` plus an
index leading with `tenant_id` (`crates/infrastructure/tests/tenancy_schema.rs` enforces it).
Adding an **endpoint**: classify it in `apps/api/tests/isolation.rs`; if it touches workspace
data, check `ctx.require(Permission::…)` first and write a cross-tenant test. Sensitive changes
write an audit event in the same transaction (ADR-0002).

## Engineering rules (non-negotiable)
1. PostgreSQL is the source of truth. Every tenant-owned table has `tenant_id`; never trust a
   client-supplied tenant id — derive it from the authenticated session/membership.
2. Enforce tenant isolation in queries AND test it (cross-tenant access tests for every resource).
3. IDs: UUIDv7. Timestamps: `timestamptz`, stored UTC; business time zone default `Africa/Nairobi`.
   Money: integer minor units (KES cents). Table names plural snake_case.
4. WhatsApp only through Meta's official Cloud API. Never unofficial automation. Verify webhook
   signatures (`X-Hub-Signature-256`) on every request.
5. Inbound webhooks: verify → store raw event durably (`inbound_events`) → return 200 fast →
   process in a background job. Assume at-least-once delivery; deduplicate by provider event/message id.
6. Outbound messages: idempotency key per send; never blindly resend an "unknown" outcome.
   Outbound states: queued → submitting → provider_accepted → sent → delivered → read | failed | unknown.
7. Conversation status: open ↔ pending → resolved (reopen allowed). Archival is separate.
8. Internal notes must never be sent through a provider adapter.
9. Secrets never in git. Use `.env` (gitignored) + `.env.example`.
10. API: REST under `/api/v1`, cursor pagination (default 25, max 100), problem-details errors,
    `{ data, meta }` responses, optimistic concurrency via `version` where it matters.
11. Audit sensitive actions (role changes, channel connect/disconnect, exports, deletions).
12. No microservices, Kubernetes, Redis or message brokers until measured need.
13. Rust: no `unwrap()`/`expect()` in request or job paths; `clippy -D warnings` must pass.

## Roles
Owner, Administrator, Supervisor, Agent, Analyst, Billing Manager (+ restricted platform operator).

## Build plan
**Narrow pilot (current target):** workspace sign-up, staff invitations, roles/permissions,
WhatsApp connection, shared inbox, inbound/outbound text + media, assignment, conversation status,
contact profiles, internal notes, labels + filters, delivery status, real-time updates, health checks.

**Broader MVP:** website live chat, departments + routing, business hours, follow-up reminders,
notifications, basic reports, responsive/PWA, billing readiness.

**Post-MVP:** Resolution Engine, Business Pulse, AI assist, business integrations, telephony,
native mobile, desktop, self-hosted edition.

### Sprints (2 weeks each, provisional)
- **Sprint 1** — Cargo + pnpm monorepo, Docker Compose, Axum + Next.js skeletons, SQLx + first
  migrations, CI (fmt, clippy, tests, web lint/typecheck), health endpoint, OpenAPI generation.
- **Sprint 2** — auth: sign-up/login/sessions (Argon2id), workspaces (tenants), memberships, invitations.
- **Sprint 3** — roles & permissions, tenant-isolation guards + tests, audit log.
- **Sprint 4** — channels, contacts + identities, conversations, messages, inbound_events, job queue, outbox.
- **Sprint 5** — WhatsApp adapter: webhook verify, inbound processing, media download.
- **Sprint 6** — outbound replies, templates, delivery statuses, inbox UI, assignment, notes, status.
- **Sprint 7** — WebSocket real-time, contact profiles, labels/filters/search, hardening.

## WhatsApp status
- Not yet applied. Development uses the free Meta developer **test number**
  (App Dashboard → WhatsApp → API Setup).
- To do: Meta Business portfolio + business verification; then become a **Tech Provider** and
  implement **Embedded Signup** (v4) so client businesses connect their own numbers.
  Consider Tech Partner level later for WhatsApp Business app coexistence.

## Open decisions (do not assume)
Cloud provider + region; production budget; ODPC/data-protection review; final product name;
pricing validation; customer interviews; mobile framework.
