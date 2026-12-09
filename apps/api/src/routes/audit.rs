//! `/api/v1/audit-events`: the workspace's audit log.

use axum::Json;
use axum::extract::State;
use chrono::{DateTime, Utc};
use connectdesk_application::audit::AuditEvent;
use serde::Serialize;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::AppState;
use crate::error::{ApiResult, Problem};
use crate::extract::{ApiQuery, Tenant};
use crate::pagination::{Page, PageQuery};

#[derive(Serialize, ToSchema)]
pub struct AuditActorDto {
    pub user_id: Uuid,
    /// `null` if the account no longer exists.
    pub display_name: Option<String>,
    pub email: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct AuditEventDto {
    pub id: Uuid,
    pub occurred_at: DateTime<Utc>,
    /// The member who acted; `null` for actions by ConnectDesk itself.
    pub actor: Option<AuditActorDto>,
    /// e.g. `invitation.created`, `member.role_changed`.
    #[schema(example = "member.role_changed")]
    pub action: String,
    #[schema(example = "membership")]
    pub resource_type: String,
    pub resource_id: Option<Uuid>,
    /// Details of the change, e.g. `{"from": "agent", "to": "supervisor"}`.
    #[schema(value_type = Object)]
    pub metadata: serde_json::Value,
    /// Client address of the request, when known.
    pub ip: Option<String>,
}

impl From<AuditEvent> for AuditEventDto {
    fn from(e: AuditEvent) -> Self {
        Self {
            id: e.id,
            occurred_at: e.occurred_at,
            actor: e.actor.map(|a| AuditActorDto {
                user_id: a.user_id,
                display_name: a.display_name,
                email: a.email,
            }),
            action: e.action,
            resource_type: e.resource_type,
            resource_id: e.resource_id,
            metadata: e.metadata,
            ip: e.ip,
        }
    }
}

/// The workspace's audit log, newest first. Owners and administrators.
#[utoipa::path(
    get,
    path = "/api/v1/audit-events",
    tag = "workspace",
    params(PageQuery),
    responses(
        (status = 200, description = "A page of events", body = Page<AuditEventDto>),
        (status = 403, description = "Role not allowed (`forbidden`)", body = Problem),
        (status = 422, description = "Bad `limit` or `cursor` (`validation_failed`)", body = Problem),
    )
)]
pub async fn list_audit_events(
    State(state): State<AppState>,
    Tenant(ctx): Tenant,
    ApiQuery(page): ApiQuery<PageQuery>,
) -> ApiResult<Json<Page<AuditEventDto>>> {
    let result = state
        .auth
        .audit_events(&ctx, page.after_id()?, page.limit())
        .await?;
    Ok(Json(Page::new(
        result.events.into_iter().map(Into::into).collect(),
        result.next_before,
    )))
}
