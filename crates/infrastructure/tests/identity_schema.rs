//! Database-level guarantees of the identity migration. These hold even if
//! application code has a bug, so they are tested directly with SQL.

#![allow(clippy::unwrap_used)]

use sqlx::{PgPool, Row};

async fn new_workspace(pool: &PgPool, name: &str) -> sqlx::types::Uuid {
    sqlx::query("INSERT INTO workspaces (id, name) VALUES (uuidv7(), $1) RETURNING id")
        .bind(name)
        .fetch_one(pool)
        .await
        .unwrap()
        .get("id")
}

async fn new_user(pool: &PgPool, email: &str) -> Result<sqlx::types::Uuid, sqlx::Error> {
    sqlx::query(
        "INSERT INTO users (id, email, password_hash, display_name)
         VALUES (uuidv7(), $1, 'x', 'Test User') RETURNING id",
    )
    .bind(email)
    .fetch_one(pool)
    .await
    .map(|row| row.get("id"))
}

async fn invite(
    pool: &PgPool,
    tenant: sqlx::types::Uuid,
    email: &str,
) -> Result<sqlx::types::Uuid, sqlx::Error> {
    sqlx::query(
        "INSERT INTO invitations (id, tenant_id, email, role, token_hash, expires_at)
         VALUES (uuidv7(), $1, $2, 'agent', sha256(gen_random_uuid()::text::bytea),
                 now() + interval '7 days')
         RETURNING id",
    )
    .bind(tenant)
    .bind(email)
    .fetch_one(pool)
    .await
    .map(|row| row.get("id"))
}

fn is_unique_violation(err: &sqlx::Error) -> bool {
    err.as_database_error()
        .is_some_and(|e| e.is_unique_violation())
}

fn is_check_violation(err: &sqlx::Error) -> bool {
    err.as_database_error()
        .is_some_and(|e| e.is_check_violation())
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn emails_are_unique_ignoring_case(pool: PgPool) {
    new_user(&pool, "Wanjiru@Example.com").await.unwrap();
    let err = new_user(&pool, "wanjiru@example.COM").await.unwrap_err();
    assert!(is_unique_violation(&err));
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn workspace_defaults_to_nairobi_time_zone(pool: PgPool) {
    let id = new_workspace(&pool, "Duka Ltd").await;
    let tz: String = sqlx::query_scalar("SELECT time_zone FROM workspaces WHERE id = $1")
        .bind(id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(tz, "Africa/Nairobi");
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn one_membership_per_user_per_workspace_and_valid_roles_only(pool: PgPool) {
    let ws = new_workspace(&pool, "Duka Ltd").await;
    let user = new_user(&pool, "a@example.com").await.unwrap();
    let add = |role: &'static str| {
        sqlx::query(
            "INSERT INTO memberships (id, tenant_id, user_id, role) VALUES (uuidv7(), $1, $2, $3)",
        )
        .bind(ws)
        .bind(user)
        .bind(role)
        .execute(&pool)
    };

    let err = add("superuser").await.unwrap_err();
    assert!(is_check_violation(&err));
    add("owner").await.unwrap();
    let err = add("agent").await.unwrap_err();
    assert!(is_unique_violation(&err));
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn only_one_open_invitation_per_email_per_workspace(pool: PgPool) {
    let ws_a = new_workspace(&pool, "A").await;
    let ws_b = new_workspace(&pool, "B").await;

    let first = invite(&pool, ws_a, "new@example.com").await.unwrap();
    let err = invite(&pool, ws_a, "NEW@example.com").await.unwrap_err();
    assert!(
        is_unique_violation(&err),
        "second open invite in same workspace"
    );

    // The same person may be invited to a different workspace.
    invite(&pool, ws_b, "new@example.com").await.unwrap();

    // After revoking the first invite, a new one is allowed.
    sqlx::query("UPDATE invitations SET revoked_at = now() WHERE id = $1")
        .bind(first)
        .execute(&pool)
        .await
        .unwrap();
    invite(&pool, ws_a, "new@example.com").await.unwrap();
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn invitation_cannot_be_both_accepted_and_revoked(pool: PgPool) {
    let ws = new_workspace(&pool, "A").await;
    let id = invite(&pool, ws, "x@example.com").await.unwrap();
    let err =
        sqlx::query("UPDATE invitations SET accepted_at = now(), revoked_at = now() WHERE id = $1")
            .bind(id)
            .execute(&pool)
            .await
            .unwrap_err();
    assert!(is_check_violation(&err));
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn session_token_hash_must_be_32_bytes(pool: PgPool) {
    let user = new_user(&pool, "a@example.com").await.unwrap();
    let insert = |hash: Vec<u8>| {
        sqlx::query(
            "INSERT INTO sessions (id, user_id, token_hash, expires_at)
             VALUES (uuidv7(), $1, $2, now() + interval '7 days')",
        )
        .bind(user)
        .bind(hash)
        .execute(&pool)
    };
    let err = insert(b"raw-token-not-a-hash".to_vec()).await.unwrap_err();
    assert!(is_check_violation(&err));
    insert(vec![7u8; 32]).await.unwrap();
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn deleting_a_workspace_removes_its_memberships_and_unsets_sessions(pool: PgPool) {
    let ws = new_workspace(&pool, "A").await;
    let user = new_user(&pool, "a@example.com").await.unwrap();
    sqlx::query(
        "INSERT INTO memberships (id, tenant_id, user_id, role) VALUES (uuidv7(), $1, $2, 'owner')",
    )
    .bind(ws)
    .bind(user)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO sessions (id, user_id, token_hash, active_tenant_id, expires_at)
         VALUES (uuidv7(), $1, $2, $3, now() + interval '7 days')",
    )
    .bind(user)
    .bind(vec![1u8; 32])
    .bind(ws)
    .execute(&pool)
    .await
    .unwrap();

    sqlx::query("DELETE FROM workspaces WHERE id = $1")
        .bind(ws)
        .execute(&pool)
        .await
        .unwrap();

    let memberships: i64 = sqlx::query_scalar("SELECT count(*) FROM memberships")
        .fetch_one(&pool)
        .await
        .unwrap();
    let active: Option<sqlx::types::Uuid> =
        sqlx::query_scalar("SELECT active_tenant_id FROM sessions")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(memberships, 0);
    assert_eq!(
        active, None,
        "session survives but no longer points at the workspace"
    );
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn updated_at_is_maintained_by_trigger(pool: PgPool) {
    let ws = new_workspace(&pool, "Before").await;
    sqlx::query("UPDATE workspaces SET created_at = now() - interval '1 day', updated_at = now() - interval '1 day' WHERE id = $1")
        .bind(ws)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE workspaces SET name = 'After' WHERE id = $1")
        .bind(ws)
        .execute(&pool)
        .await
        .unwrap();
    let fresh: bool = sqlx::query_scalar(
        "SELECT updated_at > now() - interval '1 minute' FROM workspaces WHERE id = $1",
    )
    .bind(ws)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(fresh);
}
