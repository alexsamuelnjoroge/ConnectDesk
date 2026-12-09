//! Queries for users, workspaces, memberships, sessions and login failures.
//!
//! Every query that touches tenant-owned rows takes the tenant id as an
//! argument and filters on it (CLAUDE.md rule 1).
//!
//! Durations are passed as seconds (`f64`) and turned into intervals in SQL,
//! so all time arithmetic uses the database clock.

use std::net::IpAddr;

use sqlx::PgConnection;
use uuid::Uuid;

/// Creates a new UUIDv7 (time-ordered) id.
pub fn new_id() -> Uuid {
    Uuid::now_v7()
}

// ---------------------------------------------------------------- users

pub async fn insert_user(
    conn: &mut PgConnection,
    id: Uuid,
    email: &str,
    password_hash: &str,
    display_name: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO users (id, email, password_hash, display_name)
         VALUES ($1, $2::text, $3, $4)",
        id,
        email,
        password_hash,
        display_name,
    )
    .execute(conn)
    .await
    .map(|_| ())
}

pub struct LoginUser {
    pub id: Uuid,
    pub password_hash: String,
}

pub async fn find_user_for_login(
    conn: &mut PgConnection,
    email: &str,
) -> Result<Option<LoginUser>, sqlx::Error> {
    sqlx::query_as!(
        LoginUser,
        "SELECT id, password_hash FROM users WHERE email = $1::text::citext",
        email,
    )
    .fetch_optional(conn)
    .await
}

pub async fn update_password_hash(
    conn: &mut PgConnection,
    user_id: Uuid,
    password_hash: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE users SET password_hash = $2 WHERE id = $1",
        user_id,
        password_hash,
    )
    .execute(conn)
    .await
    .map(|_| ())
}

pub struct UserProfile {
    pub id: Uuid,
    pub email: String,
    pub display_name: String,
    pub email_verified: bool,
}

pub async fn user_profile(
    conn: &mut PgConnection,
    user_id: Uuid,
) -> Result<Option<UserProfile>, sqlx::Error> {
    sqlx::query_as!(
        UserProfile,
        r#"SELECT id,
                  email::text AS "email!",
                  display_name,
                  (email_verified_at IS NOT NULL) AS "email_verified!"
           FROM users WHERE id = $1"#,
        user_id,
    )
    .fetch_optional(conn)
    .await
}

// ----------------------------------------------------------- workspaces

pub async fn insert_workspace(
    conn: &mut PgConnection,
    id: Uuid,
    name: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO workspaces (id, name) VALUES ($1, $2)",
        id,
        name
    )
    .execute(conn)
    .await
    .map(|_| ())
}

pub struct WorkspaceRow {
    pub id: Uuid,
    pub name: String,
    pub time_zone: String,
}

/// The workspace itself; `tenant_id` comes from a verified tenant context.
pub async fn workspace(
    conn: &mut PgConnection,
    tenant_id: Uuid,
) -> Result<Option<WorkspaceRow>, sqlx::Error> {
    sqlx::query_as!(
        WorkspaceRow,
        "SELECT id, name, time_zone FROM workspaces WHERE id = $1",
        tenant_id,
    )
    .fetch_optional(conn)
    .await
}

// ---------------------------------------------------------- memberships

pub async fn insert_membership(
    conn: &mut PgConnection,
    id: Uuid,
    tenant_id: Uuid,
    user_id: Uuid,
    role: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO memberships (id, tenant_id, user_id, role) VALUES ($1, $2, $3, $4)",
        id,
        tenant_id,
        user_id,
        role,
    )
    .execute(conn)
    .await
    .map(|_| ())
}

pub struct ActiveMembership {
    pub id: Uuid,
    pub role: String,
}

/// The user's membership in `tenant_id`, only if it is active.
pub async fn active_membership(
    conn: &mut PgConnection,
    tenant_id: Uuid,
    user_id: Uuid,
) -> Result<Option<ActiveMembership>, sqlx::Error> {
    sqlx::query_as!(
        ActiveMembership,
        "SELECT id, role FROM memberships
         WHERE tenant_id = $1 AND user_id = $2 AND status = 'active'",
        tenant_id,
        user_id,
    )
    .fetch_optional(conn)
    .await
}

pub struct UserWorkspace {
    pub id: Uuid,
    pub name: String,
    pub role: String,
}

/// Workspaces where the user has an active membership, oldest first.
pub async fn user_workspaces(
    conn: &mut PgConnection,
    user_id: Uuid,
) -> Result<Vec<UserWorkspace>, sqlx::Error> {
    sqlx::query_as!(
        UserWorkspace,
        r#"SELECT w.id AS "id!", w.name AS "name!", m.role AS "role!"
           FROM memberships m JOIN workspaces w ON w.id = m.tenant_id
           WHERE m.user_id = $1 AND m.status = 'active'
           ORDER BY m.created_at, w.id"#,
        user_id,
    )
    .fetch_all(conn)
    .await
}

// ------------------------------------------------------------- sessions

pub struct NewSessionRow<'a> {
    pub id: Uuid,
    pub user_id: Uuid,
    pub token_hash: &'a [u8; 32],
    pub active_tenant_id: Option<Uuid>,
    pub absolute_lifetime_secs: f64,
    pub ip: Option<IpAddr>,
    pub user_agent: Option<&'a str>,
}

pub async fn insert_session(
    conn: &mut PgConnection,
    s: NewSessionRow<'_>,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO sessions (id, user_id, token_hash, active_tenant_id, expires_at, ip, user_agent)
         VALUES ($1, $2, $3, $4, now() + make_interval(secs => $5), $6::text::inet, $7)",
        s.id,
        s.user_id,
        s.token_hash.as_slice(),
        s.active_tenant_id,
        s.absolute_lifetime_secs,
        s.ip.map(|ip| ip.to_string()),
        s.user_agent,
    )
    .execute(conn)
    .await
    .map(|_| ())
}

pub struct SessionRow {
    pub id: Uuid,
    pub user_id: Uuid,
    pub active_tenant_id: Option<Uuid>,
    /// `last_seen_at` is older than the touch interval.
    pub needs_touch: bool,
}

/// A session that is neither past its absolute expiry nor idle too long.
pub async fn find_live_session(
    conn: &mut PgConnection,
    token_hash: &[u8; 32],
    idle_timeout_secs: f64,
    touch_interval_secs: f64,
) -> Result<Option<SessionRow>, sqlx::Error> {
    sqlx::query_as!(
        SessionRow,
        r#"SELECT id, user_id, active_tenant_id,
                  (last_seen_at < now() - make_interval(secs => $3)) AS "needs_touch!"
           FROM sessions
           WHERE token_hash = $1
             AND expires_at > now()
             AND last_seen_at > now() - make_interval(secs => $2)"#,
        token_hash.as_slice(),
        idle_timeout_secs,
        touch_interval_secs,
    )
    .fetch_optional(conn)
    .await
}

pub async fn touch_session(conn: &mut PgConnection, session_id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE sessions SET last_seen_at = now() WHERE id = $1",
        session_id
    )
    .execute(conn)
    .await
    .map(|_| ())
}

pub async fn set_session_tenant(
    conn: &mut PgConnection,
    session_id: Uuid,
    tenant_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE sessions SET active_tenant_id = $2 WHERE id = $1",
        session_id,
        tenant_id,
    )
    .execute(conn)
    .await
    .map(|_| ())
}

pub async fn delete_session(
    conn: &mut PgConnection,
    token_hash: &[u8; 32],
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "DELETE FROM sessions WHERE token_hash = $1",
        token_hash.as_slice()
    )
    .execute(conn)
    .await
    .map(|_| ())
}

/// Removes sessions past their absolute expiry or idle timeout.
pub async fn delete_dead_sessions(
    conn: &mut PgConnection,
    idle_timeout_secs: f64,
) -> Result<u64, sqlx::Error> {
    sqlx::query!(
        "DELETE FROM sessions
         WHERE expires_at <= now() OR last_seen_at <= now() - make_interval(secs => $1)",
        idle_timeout_secs,
    )
    .execute(conn)
    .await
    .map(|r| r.rows_affected())
}

// ------------------------------------------------------- login failures

pub async fn recent_login_failures(
    conn: &mut PgConnection,
    email: &str,
    window_secs: f64,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT count(*) AS "count!" FROM login_failures
           WHERE email = $1::text::citext AND attempted_at > now() - make_interval(secs => $2)"#,
        email,
        window_secs,
    )
    .fetch_one(conn)
    .await
}

pub async fn record_login_failure(
    conn: &mut PgConnection,
    email: &str,
    ip: Option<IpAddr>,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO login_failures (email, ip) VALUES ($1::text, $2::text::inet)",
        email,
        ip.map(|ip| ip.to_string()),
    )
    .execute(conn)
    .await
    .map(|_| ())
}

pub async fn clear_login_failures(conn: &mut PgConnection, email: &str) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "DELETE FROM login_failures WHERE email = $1::text::citext",
        email
    )
    .execute(conn)
    .await
    .map(|_| ())
}

/// Removes failure records older than the lockout window.
pub async fn delete_old_login_failures(
    conn: &mut PgConnection,
    window_secs: f64,
) -> Result<u64, sqlx::Error> {
    sqlx::query!(
        "DELETE FROM login_failures WHERE attempted_at <= now() - make_interval(secs => $1)",
        window_secs,
    )
    .execute(conn)
    .await
    .map(|r| r.rows_affected())
}

// ---------------------------------------------- user tokens (verify/reset)

/// What a [`user_tokens`] row authorizes. Values match the database CHECK.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenPurpose {
    VerifyEmail,
    ResetPassword,
}

impl TokenPurpose {
    pub const fn as_str(self) -> &'static str {
        match self {
            TokenPurpose::VerifyEmail => "verify_email",
            TokenPurpose::ResetPassword => "reset_password",
        }
    }
}

pub async fn insert_user_token(
    conn: &mut PgConnection,
    user_id: Uuid,
    purpose: TokenPurpose,
    token_hash: &[u8; 32],
    lifetime_secs: f64,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO user_tokens (id, user_id, purpose, token_hash, expires_at)
         VALUES ($1, $2, $3, $4, now() + make_interval(secs => $5))",
        new_id(),
        user_id,
        purpose.as_str(),
        token_hash.as_slice(),
        lifetime_secs,
    )
    .execute(conn)
    .await
    .map(|_| ())
}

/// Whether a token of this purpose was issued to the user within the last
/// `within_secs` (used to throttle repeat emails).
pub async fn user_token_issued_recently(
    conn: &mut PgConnection,
    user_id: Uuid,
    purpose: TokenPurpose,
    within_secs: f64,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS (
               SELECT 1 FROM user_tokens
               WHERE user_id = $1 AND purpose = $2
                 AND created_at > now() - make_interval(secs => $3)
           ) AS "exists!""#,
        user_id,
        purpose.as_str(),
        within_secs,
    )
    .fetch_one(conn)
    .await
}

/// Marks a live token as used and returns its user, atomically: a token can
/// be redeemed exactly once, even under concurrent requests.
pub async fn consume_user_token(
    conn: &mut PgConnection,
    token_hash: &[u8; 32],
    purpose: TokenPurpose,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        "UPDATE user_tokens SET used_at = now()
         WHERE token_hash = $1 AND purpose = $2 AND used_at IS NULL AND expires_at > now()
         RETURNING user_id",
        token_hash.as_slice(),
        purpose.as_str(),
    )
    .fetch_optional(conn)
    .await
}

/// Retires every unused token of this purpose for the user.
pub async fn retire_user_tokens(
    conn: &mut PgConnection,
    user_id: Uuid,
    purpose: TokenPurpose,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE user_tokens SET used_at = now()
         WHERE user_id = $1 AND purpose = $2 AND used_at IS NULL",
        user_id,
        purpose.as_str(),
    )
    .execute(conn)
    .await
    .map(|_| ())
}

pub async fn mark_email_verified(
    conn: &mut PgConnection,
    user_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE users SET email_verified_at = coalesce(email_verified_at, now()) WHERE id = $1",
        user_id,
    )
    .execute(conn)
    .await
    .map(|_| ())
}

/// Ends every session of the user (after a password reset).
pub async fn delete_user_sessions(
    conn: &mut PgConnection,
    user_id: Uuid,
) -> Result<u64, sqlx::Error> {
    sqlx::query!("DELETE FROM sessions WHERE user_id = $1", user_id)
        .execute(conn)
        .await
        .map(|r| r.rows_affected())
}

/// Looks a user up by email (case-insensitive).
pub async fn find_user_by_email(
    conn: &mut PgConnection,
    email: &str,
) -> Result<Option<UserProfile>, sqlx::Error> {
    sqlx::query_as!(
        UserProfile,
        r#"SELECT id,
                  email::text AS "email!",
                  display_name,
                  (email_verified_at IS NOT NULL) AS "email_verified!"
           FROM users WHERE email = $1::text::citext"#,
        email,
    )
    .fetch_optional(conn)
    .await
}
