//! The audit table is append-only at the database level (ADR-0002 §5).
#![allow(clippy::unwrap_used)]

use sqlx::PgPool;

async fn workspace_with_event(pool: &PgPool) {
    sqlx::query("INSERT INTO workspaces (id, name) VALUES (uuidv7(), 'A')")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO audit_events (id, tenant_id, actor_type, action, resource_type)
         SELECT uuidv7(), id, 'system', 'workspace.created', 'workspace' FROM workspaces",
    )
    .execute(pool)
    .await
    .unwrap();
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn audit_events_cannot_be_changed_or_removed(pool: PgPool) {
    workspace_with_event(&pool).await;
    for sql in [
        "UPDATE audit_events SET action = 'workspace.deleted'",
        "DELETE FROM audit_events",
        "TRUNCATE audit_events",
        // Nor removed indirectly by deleting the workspace.
        "DELETE FROM workspaces",
    ] {
        let err = sqlx::query(sql).execute(&pool).await;
        assert!(err.is_err(), "{sql} should fail");
    }
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_events")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 1);
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn audit_events_are_validated(pool: PgPool) {
    sqlx::query("INSERT INTO workspaces (id, name) VALUES (uuidv7(), 'A')")
        .execute(&pool)
        .await
        .unwrap();
    for (actor_type, with_user, action, metadata) in [
        ("user", false, "workspace.created", "{}"), // user actor needs a user id
        ("robot", false, "workspace.created", "{}"),
        ("system", false, "Workspace Created", "{}"),
        ("system", false, "workspace.created", "[]"), // metadata must be an object
    ] {
        let result = sqlx::query(
            "INSERT INTO audit_events
                 (id, tenant_id, actor_type, actor_user_id, action, resource_type, metadata)
             SELECT uuidv7(), id, $1, CASE WHEN $2 THEN uuidv7() END, $3, 'workspace', $4::jsonb
             FROM workspaces",
        )
        .bind(actor_type)
        .bind(with_user)
        .bind(action)
        .bind(metadata)
        .execute(&pool)
        .await;
        assert!(result.is_err(), "{actor_type} {action} {metadata}");
    }
}
