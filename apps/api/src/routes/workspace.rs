//! The session's active workspace.

use axum::Json;
use axum::extract::State;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use super::{Data, MeDto};
use crate::AppState;
use crate::error::{ApiResult, Problem};
use crate::extract::{ApiJson, Authenticated, Tenant};

#[derive(Deserialize, ToSchema)]
pub struct SwitchWorkspaceRequest {
    pub workspace_id: Uuid,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct WorkspaceDto {
    pub id: Uuid,
    pub name: String,
    /// IANA time zone, e.g. `Africa/Nairobi`.
    pub time_zone: String,
}

/// Switch the workspace this session acts in.
#[utoipa::path(
    post,
    path = "/api/v1/session/workspace",
    tag = "auth",
    request_body = SwitchWorkspaceRequest,
    responses(
        (status = 200, description = "Switched", body = Data<MeDto>),
        (status = 401, description = "Not logged in", body = Problem),
        (status = 404, description = "No active membership in that workspace", body = Problem),
    )
)]
pub async fn switch(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiJson(body): ApiJson<SwitchWorkspaceRequest>,
) -> ApiResult<Json<Data<MeDto>>> {
    let me = state
        .auth
        .switch_workspace(&principal, body.workspace_id)
        .await?;
    Ok(Json(Data::new(me.into())))
}

/// The workspace this session acts in.
#[utoipa::path(
    get,
    path = "/api/v1/workspace",
    tag = "workspace",
    responses(
        (status = 200, description = "Current workspace", body = Data<WorkspaceDto>),
        (status = 401, description = "Not logged in", body = Problem),
        (status = 403, description = "No workspace selected (`no_active_workspace`)", body = Problem),
    )
)]
pub async fn current(
    State(state): State<AppState>,
    Tenant(ctx): Tenant,
) -> ApiResult<Json<Data<WorkspaceDto>>> {
    let w = state.auth.current_workspace(&ctx).await?;
    Ok(Json(Data::new(WorkspaceDto {
        id: w.id,
        name: w.name,
        time_zone: w.time_zone,
    })))
}
