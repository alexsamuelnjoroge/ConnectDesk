//! The audit log (ADR-0002 §5). Inserts only: the table rejects updates and
//! deletes.

use std::net::IpAddr;

use chrono::{DateTime, Utc};
use sqlx::PgConnection;
use uuid::Uuid;

use crate::identity::new_id;

/// Who acted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Actor {
    User(Uuid),
    /// Background jobs (from Sprint 4).
    System,
}

pub struct NewAuditEvent<'a> {
    pub tenant_id: Uuid,
    pub actor: Actor,
    /// `area.verb`, e.g. `member.role_changed`.
    pub action: &'a str,
    pub resource_type: &'a str,
    pub resource_id: Option<Uuid>,
    /// A JSON object. Never tokens or password material.
    pub metadata: serde_json::Value,
    pub ip: Option<IpAddr>,
}

#[derive(Debug, Clone)]
pub struct AuditRow {
    pub id: Uuid,
    pub occurred_at: DateTime<Utc>,
    pub actor_type: String,
    pub actor_user_id: Option<Uuid>,
    pub actor_name: Option<String>,
    pub actor_email: Option<String>,
    pub action: String,
    pub resource_type: String,
    pub resource_id: Option<Uuid>,
    pub metadata: serde_json::Value,
    pub ip: Option<String>,
}

pub async fn insert_audit_event(
    conn: &mut PgConnection,
    event: NewAuditEvent<'_>,
) -> Result<(), sqlx::Error> {
    let (actor_type, actor_user_id) = match event.actor {
        Actor::User(id) => ("user", Some(id)),
        Actor::System => ("system", None),
    };
    sqlx::query!(
        "INSERT INTO audit_events
             (id, tenant_id, actor_type, actor_user_id, action, resource_type, resource_id,
              metadata, ip)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9::text::inet)",
        new_id(),
        event.tenant_id,
        actor_type,
        actor_user_id,
        event.action,
        event.resource_type,
        event.resource_id,
        event.metadata,
        event.ip.map(|ip| ip.to_string()),
    )
    .execute(conn)
    .await
    .map(|_| ())
}

/// The workspace's events, newest first: at most `limit`, older than
/// `before` (an event id) when given. Ids are UUIDv7, so id order is time
/// order and `before` is a stable keyset cursor.
pub async fn list_audit_events(
    conn: &mut PgConnection,
    tenant_id: Uuid,
    before: Option<Uuid>,
    limit: i64,
) -> Result<Vec<AuditRow>, sqlx::Error> {
    sqlx::query_as!(
        AuditRow,
        r#"SELECT a.id AS "id!", a.occurred_at AS "occurred_at!", a.actor_type AS "actor_type!",
                  a.actor_user_id, u.display_name AS "actor_name?",
                  u.email::text AS "actor_email?", a.action AS "action!",
                  a.resource_type AS "resource_type!", a.resource_id,
                  a.metadata AS "metadata!", host(a.ip) AS "ip?"
           FROM audit_events a LEFT JOIN users u ON u.id = a.actor_user_id
           WHERE a.tenant_id = $1 AND ($2::uuid IS NULL OR a.id < $2)
           ORDER BY a.id DESC
           LIMIT $3"#,
        tenant_id,
        before,
        limit,
    )
    .fetch_all(conn)
    .await
}
