//! `/api/v1` handlers and their request/response types.

pub mod account;
pub mod auth;
pub mod invitations;
pub mod workspace;

use connectdesk_application::auth::{Me, WorkspaceSummary};
use connectdesk_domain::identity::Role;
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

#[derive(Debug, Serialize, ToSchema)]
pub struct WorkspaceSummaryDto {
    pub id: Uuid,
    pub name: String,
    /// The signed-in user's role in this workspace.
    pub role: RoleDto,
}

impl From<WorkspaceSummary> for WorkspaceSummaryDto {
    fn from(w: WorkspaceSummary) -> Self {
        Self {
            id: w.id,
            name: w.name,
            role: w.role.into(),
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
