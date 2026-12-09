-- Identity, workspaces (tenants), memberships, sessions and invitations.
-- Design: docs/decisions/ADR-0001-identity-tenancy-sessions.md
--
-- Conventions: UUIDv7 ids generated in Rust; timestamptz in UTC; tenant-owned
-- tables carry tenant_id referencing workspaces(id).
-- Token columns hold SHA-256 hashes (32 bytes), never the raw token.

CREATE EXTENSION IF NOT EXISTS citext;

-- People. Global: one account can belong to several workspaces.
CREATE TABLE users (
    id                uuid PRIMARY KEY,
    email             citext NOT NULL UNIQUE
                      CHECK (length(email) <= 254 AND position('@' IN email) > 1),
    password_hash     text NOT NULL,
    display_name      text NOT NULL CHECK (length(btrim(display_name)) BETWEEN 1 AND 100),
    email_verified_at timestamptz,
    created_at        timestamptz NOT NULL DEFAULT now(),
    updated_at        timestamptz NOT NULL DEFAULT now()
);
CREATE TRIGGER set_updated_at BEFORE UPDATE ON users
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();

-- A workspace is the tenant: workspaces.id is the tenant id.
-- time_zone is validated against the IANA database in the application.
CREATE TABLE workspaces (
    id         uuid PRIMARY KEY,
    name       text NOT NULL CHECK (length(btrim(name)) BETWEEN 1 AND 100),
    time_zone  text NOT NULL DEFAULT 'Africa/Nairobi',
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now()
);
CREATE TRIGGER set_updated_at BEFORE UPDATE ON workspaces
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();

-- A user's role in one workspace.
CREATE TABLE memberships (
    id         uuid PRIMARY KEY,
    tenant_id  uuid NOT NULL REFERENCES workspaces (id) ON DELETE CASCADE,
    user_id    uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    role       text NOT NULL CHECK (role IN
                   ('owner', 'admin', 'supervisor', 'agent', 'analyst', 'billing_manager')),
    status     text NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'deactivated')),
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, user_id)
);
CREATE INDEX memberships_user_id_idx ON memberships (user_id);
CREATE TRIGGER set_updated_at BEFORE UPDATE ON memberships
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();

-- Login sessions. Belong to a user; active_tenant_id is the workspace the
-- session currently acts in, and is only trusted after a membership check.
CREATE TABLE sessions (
    id               uuid PRIMARY KEY,
    user_id          uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    token_hash       bytea NOT NULL UNIQUE CHECK (length(token_hash) = 32),
    active_tenant_id uuid REFERENCES workspaces (id) ON DELETE SET NULL,
    created_at       timestamptz NOT NULL DEFAULT now(),
    last_seen_at     timestamptz NOT NULL DEFAULT now(),
    expires_at       timestamptz NOT NULL,
    ip               inet,
    user_agent       text CHECK (length(user_agent) <= 512)
);
CREATE INDEX sessions_user_id_idx ON sessions (user_id);
CREATE INDEX sessions_expires_at_idx ON sessions (expires_at);

-- Invitations to join a workspace.
CREATE TABLE invitations (
    id          uuid PRIMARY KEY,
    tenant_id   uuid NOT NULL REFERENCES workspaces (id) ON DELETE CASCADE,
    email       citext NOT NULL CHECK (length(email) <= 254 AND position('@' IN email) > 1),
    role        text NOT NULL CHECK (role IN
                    ('owner', 'admin', 'supervisor', 'agent', 'analyst', 'billing_manager')),
    token_hash  bytea NOT NULL UNIQUE CHECK (length(token_hash) = 32),
    invited_by  uuid REFERENCES users (id) ON DELETE SET NULL,
    expires_at  timestamptz NOT NULL,
    accepted_at timestamptz,
    revoked_at  timestamptz,
    created_at  timestamptz NOT NULL DEFAULT now(),
    updated_at  timestamptz NOT NULL DEFAULT now(),
    CHECK (accepted_at IS NULL OR revoked_at IS NULL)
);
-- At most one open invitation per email per workspace. Re-inviting revokes
-- the old one first (in the same transaction).
CREATE UNIQUE INDEX invitations_one_open_per_email_idx
    ON invitations (tenant_id, email)
    WHERE accepted_at IS NULL AND revoked_at IS NULL;
CREATE TRIGGER set_updated_at BEFORE UPDATE ON invitations
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();

-- Single-use tokens for email verification and password reset.
CREATE TABLE user_tokens (
    id         uuid PRIMARY KEY,
    user_id    uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    purpose    text NOT NULL CHECK (purpose IN ('verify_email', 'reset_password')),
    token_hash bytea NOT NULL UNIQUE CHECK (length(token_hash) = 32),
    expires_at timestamptz NOT NULL,
    used_at    timestamptz,
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX user_tokens_user_id_idx ON user_tokens (user_id);

-- Failed logins, for per-account lockout (ADR-0001 decision 7).
-- Keyed by the email typed, which may not belong to any account.
CREATE TABLE login_failures (
    id           bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    email        citext NOT NULL,
    ip           inet,
    attempted_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX login_failures_email_attempted_at_idx ON login_failures (email, attempted_at);
