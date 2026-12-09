//! `/api/v1` handlers and their request/response types.

pub mod account;
pub mod audit;
pub mod auth;
pub mod invitations;
pub mod members;
pub mod workspace;

use connectdesk_application::auth::{Me, WorkspaceSummary};
use connectdesk_domain::identity::Role;
use connectdesk_domain::permissions::Permission;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

/// Success envelope (CLAUDE.md rule 10): `{ "data": ..., "meta": {} }`.
#[derive(Debug, Serialize, ToSchema)]
pub struct Data<T> {
    pub data: T,
    pub meta: Meta,
}

/// Response metadata. Empty for now; pagination cursors go here.
#[derive(Debug, Default, Serialize, ToSchema)]
pub struct Meta {}

impl<T> Data<T> {
    pub fn new(data: T) -> Self {
        Self {
            data,
            meta: Meta::default(),
        }
    }
}

/// A member's role within a workspace.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum RoleDto {
    Owner,
    Admin,
    Supervisor,
    Agent,
    Analyst,
    BillingManager,
}

impl From<RoleDto> for Role {
    fn from(role: RoleDto) -> Self {
        match role {
            RoleDto::Owner => Role::Owner,
            RoleDto::Admin => Role::Admin,
            RoleDto::Supervisor => Role::Supervisor,
            RoleDto::Agent => Role::Agent,
            RoleDto::Analyst => Role::Analyst,
            RoleDto::BillingManager => Role::BillingManager,
        }
    }
}

impl From<Role> for RoleDto {
    fn from(role: Role) -> Self {
        match role {
            Role::Owner => RoleDto::Owner,
            Role::Admin => RoleDto::Admin,
            Role::Supervisor => RoleDto::Supervisor,
            Role::Agent => RoleDto::Agent,
            Role::Analyst => RoleDto::Analyst,
            Role::BillingManager => RoleDto::BillingManager,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct UserDto {
    pub id: Uuid,
    pub email: String,
    pub display_name: String,
    pub email_verified: bool,
}

/// A permission code (ADR-0002), e.g. `members.invite`.
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(transparent)]
pub struct PermissionDto(pub Permission);

impl utoipa::PartialSchema for PermissionDto {
    fn schema() -> utoipa::openapi::RefOr<utoipa::openapi::schema::Schema> {
        // Generated from the domain catalogue, so the two can't drift.
        utoipa::openapi::ObjectBuilder::new()
            .schema_type(utoipa::openapi::schema::Type::String)
            .enum_values(Some(Permission::ALL.map(Permission::code)))
            .description(Some("A permission code (ADR-0002)."))
            .into()
    }
}

impl ToSchema for PermissionDto {
    fn name() -> std::borrow::Cow<'static, str> {
        std::borrow::Cow::Borrowed("PermissionDto")
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct WorkspaceSummaryDto {
    pub id: Uuid,
    pub name: String,
    /// The signed-in user's role in this workspace.
    pub role: RoleDto,
    /// What the role allows here. For showing or hiding controls only:
    /// the API checks every request.
    pub permissions: Vec<PermissionDto>,
    /// Roles the user may give to others, or change, in this workspace.
    pub grantable_roles: Vec<RoleDto>,
}

impl From<WorkspaceSummary> for WorkspaceSummaryDto {
    fn from(w: WorkspaceSummary) -> Self {
        Self {
            id: w.id,
            name: w.name,
            role: w.role.into(),
            permissions: w
                .role
                .permissions()
                .into_iter()
                .map(PermissionDto)
                .collect(),
            grantable_roles: w
                .role
                .grantable_roles()
                .into_iter()
                .map(Into::into)
                .collect(),
        }
    }
}

/// The signed-in user, their workspaces and the one this session acts in.
#[derive(Debug, Serialize, ToSchema)]
pub struct MeDto {
    pub user: UserDto,
    pub active_workspace: Option<WorkspaceSummaryDto>,
    pub workspaces: Vec<WorkspaceSummaryDto>,
}

impl From<Me> for MeDto {
    fn from(me: Me) -> Self {
        Self {
            user: UserDto {
                id: me.user.id,
                email: me.user.email,
                display_name: me.user.display_name,
                email_verified: me.user.email_verified,
            },
            active_workspace: me.active_workspace.map(Into::into),
            workspaces: me.workspaces.into_iter().map(Into::into).collect(),
        }
    }
}
