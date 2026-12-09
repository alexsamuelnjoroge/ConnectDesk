//! Recording and reading the audit log (ADR-0002 §5).

use std::net::IpAddr;

use chrono::{DateTime, Utc};
use connectdesk_domain::permissions::Permission;
use connectdesk_domain::validation::FieldError;
use connectdesk_infrastructure::audit::{self as repo, Actor};
use sqlx::PgConnection;
use uuid::Uuid;

use crate::auth::{AuthService, TenantContext};
use crate::error::{AppError, AppResult};

/// Who is acting where; records events inside the caller's transaction, so
/// a change and its record commit or roll back together.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Audit {
    pub tenant_id: Uuid,
    pub actor: Actor,
    pub ip: Option<IpAddr>,
}

impl From<&TenantContext> for Audit {
    fn from(ctx: &TenantContext) -> Self {
        Self {
            tenant_id: ctx.tenant_id(),
            actor: Actor::User(ctx.user_id()),
            ip: ctx.client_ip(),
        }
    }
}

impl Audit {
    pub async fn record(
        &self,
        conn: &mut PgConnection,
        action: &str,
        resource: (&str, Uuid),
        metadata: serde_json::Value,
    ) -> AppResult<()> {
        let (resource_type, resource_id) = resource;
        repo::insert_audit_event(
            conn,
            repo::NewAuditEvent {
                tenant_id: self.tenant_id,
                actor: self.actor,
                action,
                resource_type,
                resource_id: Some(resource_id),
                metadata,
                ip: self.ip,
            },
        )
        .await?;
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct AuditEvent {
    pub id: Uuid,
    pub occurred_at: DateTime<Utc>,
    /// `None` for system actions.
    pub actor: Option<AuditActor>,
    pub action: String,
    pub resource_type: String,
    pub resource_id: Option<Uuid>,
    pub metadata: serde_json::Value,
    pub ip: Option<String>,
}

#[derive(Debug, Clone)]
pub struct AuditActor {
    pub user_id: Uuid,
    pub display_name: Option<String>,
    pub email: Option<String>,
}

#[derive(Debug, Clone)]
pub struct AuditPage {
    pub events: Vec<AuditEvent>,
    /// Pass back as `before` for the next (older) page; `None` on the last.
    pub next_before: Option<Uuid>,
}

pub const MAX_PAGE: u32 = 100;

impl AuthService {
    /// The workspace's audit log, newest first.
    pub async fn audit_events(
        &self,
        ctx: &TenantContext,
        before: Option<Uuid>,
        limit: u32,
    ) -> AppResult<AuditPage> {
        ctx.require(Permission::AuditRead)?;
        if !(1..=MAX_PAGE).contains(&limit) {
            return Err(AppError::Validation(vec![FieldError::new(
                "limit",
                format!("must be between 1 and {MAX_PAGE}"),
            )]));
        }
        let mut conn = self.pool.acquire().await?;
        // One extra row says whether another page exists.
        let mut rows =
            repo::list_audit_events(&mut conn, ctx.tenant_id(), before, i64::from(limit) + 1)
                .await?;
        let more = rows.len() > limit as usize;
        rows.truncate(limit as usize);
        let next_before = if more {
            rows.last().map(|r| r.id)
        } else {
            None
        };
        let events = rows
            .into_iter()
            .map(|r| AuditEvent {
                id: r.id,
                occurred_at: r.occurred_at,
                actor: r.actor_user_id.map(|user_id| AuditActor {
                    user_id,
                    display_name: r.actor_name,
                    email: r.actor_email,
                }),
                action: r.action,
                resource_type: r.resource_type,
                resource_id: r.resource_id,
                metadata: r.metadata,
                ip: r.ip,
            })
            .collect();
        Ok(AuditPage {
            events,
            next_before,
        })
    }
}
