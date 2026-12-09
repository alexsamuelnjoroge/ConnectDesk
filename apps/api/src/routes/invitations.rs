//! `/api/v1/invitations*` and `/api/v1/members`.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use chrono::{DateTime, Utc};
use connectdesk_application::invitations::{
    AcceptInput, Invitation, InvitationPreview, InviteInput, Member,
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use super::account::TokenRequest;
use super::auth::{end_existing_session, logged_in};
use super::{Data, MeDto, RoleDto};
use crate::AppState;
use crate::error::{ApiResult, Problem};
use crate::extract::{ApiJson, Client, MaybeAuthenticated, Tenant};

#[derive(Deserialize, ToSchema)]
pub struct InviteRequest {
    #[schema(example = "otieno@duka.co.ke")]
    pub email: String,
    pub role: RoleDto,
}

#[derive(Serialize, ToSchema)]
pub struct InvitationDto {
    pub id: Uuid,
    pub email: String,
    pub role: RoleDto,
    pub invited_by_name: Option<String>,
    pub created_at: DateTime<Utc>,
    /// Past this time the link no longer works; invite again.
    pub expires_at: DateTime<Utc>,
}

impl From<Invitation> for InvitationDto {
    fn from(i: Invitation) -> Self {
        Self {
            id: i.id,
            email: i.email,
            role: i.role.into(),
            invited_by_name: i.invited_by_name,
            created_at: i.created_at,
            expires_at: i.expires_at,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub struct InvitationPreviewDto {
    pub workspace_name: String,
    pub email: String,
    pub role: RoleDto,
    pub invited_by_name: Option<String>,
    pub expires_at: DateTime<Utc>,
    /// True: log in as `email`, then accept. False: accept with a
    /// `display_name` and `password` to create the account.
    pub account_exists: bool,
}

impl From<InvitationPreview> for InvitationPreviewDto {
    fn from(p: InvitationPreview) -> Self {
        Self {
            workspace_name: p.workspace_name,
            email: p.email,
            role: p.role.into(),
            invited_by_name: p.invited_by_name,
            expires_at: p.expires_at,
            account_exists: p.account_exists,
        }
    }
}

#[derive(Deserialize, ToSchema)]
pub struct AcceptInvitationRequest {
    pub token: String,
    /// Required when no account exists for the invited email.
    pub display_name: Option<String>,
    /// Required when no account exists for the invited email. 12 to 128 characters.
    pub password: Option<String>,
}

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

/// Invite someone to the active workspace by email. Owners and
/// administrators only; administrators cannot invite owners.
#[utoipa::path(
    post,
    path = "/api/v1/invitations",
    tag = "workspace",
    request_body = InviteRequest,
    responses(
        (status = 201, description = "Invitation created and emailed; replaces any open invitation for the email", body = Data<InvitationDto>),
        (status = 403, description = "Role not allowed (`forbidden`) or own email unverified (`email_unverified`)", body = Problem),
        (status = 409, description = "Already a member (`already_member`)", body = Problem),
        (status = 422, description = "Invalid email (`validation_failed`)", body = Problem),
    )
)]
pub async fn create_invitation(
    State(state): State<AppState>,
    Tenant(ctx): Tenant,
    ApiJson(body): ApiJson<InviteRequest>,
) -> ApiResult<(StatusCode, Json<Data<InvitationDto>>)> {
    let invitation = state
        .auth
        .invite(
            &ctx,
            InviteInput {
                email: body.email,
                role: body.role.into(),
            },
        )
        .await?;
    Ok((StatusCode::CREATED, Json(Data::new(invitation.into()))))
}

/// Open invitations of the active workspace, newest first. Owners and
/// administrators only.
#[utoipa::path(
    get,
    path = "/api/v1/invitations",
    tag = "workspace",
    responses(
        (status = 200, description = "Open invitations, including expired ones", body = Data<Vec<InvitationDto>>),
        (status = 403, description = "Role not allowed (`forbidden`)", body = Problem),
    )
)]
pub async fn list_invitations(
    State(state): State<AppState>,
    Tenant(ctx): Tenant,
) -> ApiResult<Json<Data<Vec<InvitationDto>>>> {
    let invitations = state.auth.list_invitations(&ctx).await?;
    Ok(Json(Data::new(
        invitations.into_iter().map(Into::into).collect(),
    )))
}

/// Revoke an open invitation; its link stops working.
#[utoipa::path(
    delete,
    path = "/api/v1/invitations/{id}",
    tag = "workspace",
    params(("id" = Uuid, Path, description = "Invitation id")),
    responses(
        (status = 204, description = "Revoked"),
        (status = 403, description = "Role not allowed (`forbidden`)", body = Problem),
        (status = 404, description = "No open invitation with this id in the workspace", body = Problem),
    )
)]
pub async fn revoke_invitation(
    State(state): State<AppState>,
    Tenant(ctx): Tenant,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    state.auth.revoke_invitation(&ctx, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// What an invitation link is for. No login needed.
#[utoipa::path(
    post,
    path = "/api/v1/invitations/preview",
    tag = "workspace",
    request_body = TokenRequest,
    responses(
        (status = 200, description = "The invitation", body = Data<InvitationPreviewDto>),
        (status = 400, description = "Link invalid, expired, revoked or used (`invalid_token`)", body = Problem),
    )
)]
pub async fn preview_invitation(
    State(state): State<AppState>,
    ApiJson(body): ApiJson<TokenRequest>,
) -> ApiResult<Json<Data<InvitationPreviewDto>>> {
    let preview = state.auth.preview_invitation(&body.token).await?;
    Ok(Json(Data::new(preview.into())))
}

/// Accept an invitation; its workspace becomes the active one.
///
/// Without an account for the invited email, send `display_name` and
/// `password`: the account is created and a session cookie set. With an
/// account, log in as it first.
#[utoipa::path(
    post,
    path = "/api/v1/invitations/accept",
    tag = "workspace",
    request_body = AcceptInvitationRequest,
    responses(
        (status = 200, description = "Joined; a session cookie is set if the account was created", body = Data<MeDto>),
        (status = 400, description = "Link invalid, expired, revoked or used (`invalid_token`)", body = Problem),
        (status = 401, description = "The account exists: log in first (`unauthenticated`)", body = Problem),
        (status = 403, description = "Logged in as a different account (`wrong_account`)", body = Problem),
        (status = 409, description = "Already a member (`already_member`)", body = Problem),
        (status = 422, description = "Name or password invalid (`validation_failed`)", body = Problem),
    )
)]
pub async fn accept_invitation(
    State(state): State<AppState>,
    headers: HeaderMap,
    MaybeAuthenticated(principal): MaybeAuthenticated,
    Client(client): Client,
    ApiJson(body): ApiJson<AcceptInvitationRequest>,
) -> ApiResult<Response> {
    let accepted = state
        .auth
        .accept_invitation(
            principal,
            AcceptInput {
                token: body.token,
                display_name: body.display_name,
                password: body.password,
            },
            client,
        )
        .await?;
    match accepted.session {
        Some(session) => {
            // The new account's session replaces whatever this browser had.
            end_existing_session(&state, &headers).await;
            Ok(logged_in(&state, StatusCode::OK, session, accepted.me)?.into_response())
        }
        None => Ok(Json(Data::new(MeDto::from(accepted.me))).into_response()),
    }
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
