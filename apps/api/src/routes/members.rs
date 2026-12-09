//! `/api/v1/members*`: who is in the workspace, and changes to them.

use axum::Json;
use axum::extract::{Path, State};
use chrono::{DateTime, Utc};
use connectdesk_application::invitations::Member;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use super::{Data, RoleDto};
use crate::AppState;
use crate::error::{ApiResult, Problem};
use crate::extract::{ApiJson, Tenant};

#[derive(Serialize, ToSchema)]
pub struct MemberDto {
    pub membership_id: Uuid,
    pub user_id: Uuid,
    pub display_name: String,
    pub email: String,
    pub role: RoleDto,
    /// False for deactivated members.
    pub active: bool,
    pub joined_at: DateTime<Utc>,
}

impl From<Member> for MemberDto {
    fn from(m: Member) -> Self {
        Self {
            membership_id: m.membership_id,
            user_id: m.user_id,
            display_name: m.display_name,
            email: m.email,
            role: m.role.into(),
            active: m.active,
            joined_at: m.joined_at,
        }
    }
}

#[derive(Deserialize, ToSchema)]
pub struct ChangeRoleRequest {
    pub role: RoleDto,
}

/// Members of the active workspace, active first.
#[utoipa::path(
    get,
    path = "/api/v1/members",
    tag = "workspace",
    responses(
        (status = 200, description = "Members", body = Data<Vec<MemberDto>>),
        (status = 403, description = "No workspace selected (`no_active_workspace`)", body = Problem),
    )
)]
pub async fn list_members(
    State(state): State<AppState>,
    Tenant(ctx): Tenant,
) -> ApiResult<Json<Data<Vec<MemberDto>>>> {
    let members = state.auth.list_members(&ctx).await?;
    Ok(Json(Data::new(
        members.into_iter().map(Into::into).collect(),
    )))
}

/// Change a member's role. Owners may change anyone else; administrators
/// may change members who are not owners, to any role but owner.
#[utoipa::path(
    patch,
    path = "/api/v1/members/{id}",
    tag = "workspace",
    params(("id" = Uuid, Path, description = "Membership id")),
    request_body = ChangeRoleRequest,
    responses(
        (status = 200, description = "The member, changed", body = Data<MemberDto>),
        (status = 403, description = "Role not allowed (`forbidden`), or your own membership (`cannot_change_self`)", body = Problem),
        (status = 404, description = "No such member in this workspace", body = Problem),
        (status = 409, description = "Would leave the workspace without an owner (`last_owner`)", body = Problem),
    )
)]
pub async fn change_member_role(
    State(state): State<AppState>,
    Tenant(ctx): Tenant,
    Path(id): Path<Uuid>,
    ApiJson(body): ApiJson<ChangeRoleRequest>,
) -> ApiResult<Json<Data<MemberDto>>> {
    let member = state
        .auth
        .change_member_role(&ctx, id, body.role.into())
        .await?;
    Ok(Json(Data::new(member.into())))
}

/// Deactivate a member: they lose access to this workspace immediately.
#[utoipa::path(
    post,
    path = "/api/v1/members/{id}/deactivate",
    tag = "workspace",
    params(("id" = Uuid, Path, description = "Membership id")),
    responses(
        (status = 200, description = "The member, deactivated", body = Data<MemberDto>),
        (status = 403, description = "Role not allowed (`forbidden`), or your own membership (`cannot_change_self`)", body = Problem),
        (status = 404, description = "No such member in this workspace", body = Problem),
        (status = 409, description = "Would leave the workspace without an owner (`last_owner`)", body = Problem),
    )
)]
pub async fn deactivate_member(
    State(state): State<AppState>,
    Tenant(ctx): Tenant,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Data<MemberDto>>> {
    let member = state.auth.deactivate_member(&ctx, id).await?;
    Ok(Json(Data::new(member.into())))
}

/// Give a deactivated member access again, with their previous role.
#[utoipa::path(
    post,
    path = "/api/v1/members/{id}/reactivate",
    tag = "workspace",
    params(("id" = Uuid, Path, description = "Membership id")),
    responses(
        (status = 200, description = "The member, active", body = Data<MemberDto>),
        (status = 403, description = "Role not allowed (`forbidden`)", body = Problem),
        (status = 404, description = "No such member in this workspace", body = Problem),
    )
)]
pub async fn reactivate_member(
    State(state): State<AppState>,
    Tenant(ctx): Tenant,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Data<MemberDto>>> {
    let member = state.auth.reactivate_member(&ctx, id).await?;
    Ok(Json(Data::new(member.into())))
}
