//! What each role may do (ADR-0002). Roles are fixed; the matrix is code.

use std::fmt;

use serde::Serialize;

use crate::identity::Role;

/// An action a member may be allowed to take in a workspace. Codes follow
/// the planning document (`area.verb`) and are stable: the API exposes them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub enum Permission {
    #[serde(rename = "workspace.read")]
    WorkspaceRead,
    #[serde(rename = "workspace.manage")]
    WorkspaceManage,
    #[serde(rename = "members.read")]
    MembersRead,
    #[serde(rename = "members.invite")]
    MembersInvite,
    /// Change roles, deactivate and reactivate members.
    #[serde(rename = "members.manage")]
    MembersManage,
    #[serde(rename = "audit.read")]
    AuditRead,
    #[serde(rename = "channels.read")]
    ChannelsRead,
    #[serde(rename = "channels.manage")]
    ChannelsManage,
    #[serde(rename = "contacts.read")]
    ContactsRead,
    #[serde(rename = "contacts.write")]
    ContactsWrite,
    /// Conversations assigned to the member, or unassigned.
    #[serde(rename = "conversations.read")]
    ConversationsRead,
    #[serde(rename = "conversations.read_all")]
    ConversationsReadAll,
    #[serde(rename = "conversations.assign")]
    ConversationsAssign,
    #[serde(rename = "conversations.resolve")]
    ConversationsResolve,
    #[serde(rename = "messages.send")]
    MessagesSend,
    #[serde(rename = "notes.create")]
    NotesCreate,
    #[serde(rename = "analytics.read")]
    AnalyticsRead,
    #[serde(rename = "billing.read")]
    BillingRead,
    #[serde(rename = "billing.manage")]
    BillingManage,
}

impl Permission {
    pub const ALL: [Permission; 19] = [
        Permission::WorkspaceRead,
        Permission::WorkspaceManage,
        Permission::MembersRead,
        Permission::MembersInvite,
        Permission::MembersManage,
        Permission::AuditRead,
        Permission::ChannelsRead,
        Permission::ChannelsManage,
        Permission::ContactsRead,
        Permission::ContactsWrite,
        Permission::ConversationsRead,
        Permission::ConversationsReadAll,
        Permission::ConversationsAssign,
        Permission::ConversationsResolve,
        Permission::MessagesSend,
        Permission::NotesCreate,
        Permission::AnalyticsRead,
        Permission::BillingRead,
        Permission::BillingManage,
    ];

    pub const fn code(self) -> &'static str {
        match self {
            Permission::WorkspaceRead => "workspace.read",
            Permission::WorkspaceManage => "workspace.manage",
            Permission::MembersRead => "members.read",
            Permission::MembersInvite => "members.invite",
            Permission::MembersManage => "members.manage",
            Permission::AuditRead => "audit.read",
            Permission::ChannelsRead => "channels.read",
            Permission::ChannelsManage => "channels.manage",
            Permission::ContactsRead => "contacts.read",
            Permission::ContactsWrite => "contacts.write",
            Permission::ConversationsRead => "conversations.read",
            Permission::ConversationsReadAll => "conversations.read_all",
            Permission::ConversationsAssign => "conversations.assign",
            Permission::ConversationsResolve => "conversations.resolve",
            Permission::MessagesSend => "messages.send",
            Permission::NotesCreate => "notes.create",
            Permission::AnalyticsRead => "analytics.read",
            Permission::BillingRead => "billing.read",
            Permission::BillingManage => "billing.manage",
        }
    }
}

impl fmt::Display for Permission {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl Role {
    /// The ADR-0002 matrix.
    pub const fn grants(self, permission: Permission) -> bool {
        use Permission as P;
        use Role as R;
        match permission {
            P::WorkspaceRead | P::MembersRead => true,
            P::WorkspaceManage
            | P::MembersInvite
            | P::MembersManage
            | P::AuditRead
            | P::ChannelsManage => matches!(self, R::Owner | R::Admin),
            P::ChannelsRead
            | P::ContactsRead
            | P::ContactsWrite
            | P::ConversationsRead
            | P::ConversationsResolve
            | P::MessagesSend
            | P::NotesCreate => matches!(self, R::Owner | R::Admin | R::Supervisor | R::Agent),
            P::ConversationsReadAll | P::ConversationsAssign => {
                matches!(self, R::Owner | R::Admin | R::Supervisor)
            }
            P::AnalyticsRead => matches!(self, R::Owner | R::Admin | R::Supervisor | R::Analyst),
            P::BillingRead | P::BillingManage => matches!(self, R::Owner | R::BillingManager),
        }
    }

    /// Every permission this role grants, in catalogue order.
    pub fn permissions(self) -> Vec<Permission> {
        Permission::ALL
            .into_iter()
            .filter(|p| self.grants(*p))
            .collect()
    }

    /// Roles this role may give to someone, or take away from them
    /// (ADR-0002 §3): owners any, administrators any but owner, others none.
    pub fn grantable_roles(self) -> Vec<Role> {
        Role::ALL
            .into_iter()
            .filter(|r| self.can_grant(*r))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ADR-0002 table, row by row: O A S Ag An B.
    const MATRIX: [(&str, [u8; 6]); 19] = [
        ("workspace.read", [1, 1, 1, 1, 1, 1]),
        ("workspace.manage", [1, 1, 0, 0, 0, 0]),
        ("members.read", [1, 1, 1, 1, 1, 1]),
        ("members.invite", [1, 1, 0, 0, 0, 0]),
        ("members.manage", [1, 1, 0, 0, 0, 0]),
        ("audit.read", [1, 1, 0, 0, 0, 0]),
        ("channels.read", [1, 1, 1, 1, 0, 0]),
        ("channels.manage", [1, 1, 0, 0, 0, 0]),
        ("contacts.read", [1, 1, 1, 1, 0, 0]),
        ("contacts.write", [1, 1, 1, 1, 0, 0]),
        ("conversations.read", [1, 1, 1, 1, 0, 0]),
        ("conversations.read_all", [1, 1, 1, 0, 0, 0]),
        ("conversations.assign", [1, 1, 1, 0, 0, 0]),
        ("conversations.resolve", [1, 1, 1, 1, 0, 0]),
        ("messages.send", [1, 1, 1, 1, 0, 0]),
        ("notes.create", [1, 1, 1, 1, 0, 0]),
        ("analytics.read", [1, 1, 1, 0, 1, 0]),
        ("billing.read", [1, 0, 0, 0, 0, 1]),
        ("billing.manage", [1, 0, 0, 0, 0, 1]),
    ];

    #[test]
    fn matrix_matches_adr_0002() {
        for (i, (code, row)) in MATRIX.iter().enumerate() {
            let permission = Permission::ALL[i];
            assert_eq!(permission.code(), *code, "catalogue order");
            for (role, expected) in Role::ALL.into_iter().zip(row) {
                assert_eq!(role.grants(permission), *expected == 1, "{role} / {code}");
            }
        }
    }

    #[test]
    fn codes_are_unique_and_serialize_as_codes() {
        let mut codes: Vec<_> = Permission::ALL.iter().map(|p| p.code()).collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), Permission::ALL.len());
        for p in Permission::ALL {
            assert_eq!(serde_json::to_value(p).unwrap(), p.code());
        }
    }

    #[test]
    fn grantable_roles_follow_the_hierarchy() {
        assert_eq!(Role::Owner.grantable_roles(), Role::ALL.to_vec());
        assert!(!Role::Admin.grantable_roles().contains(&Role::Owner));
        assert_eq!(Role::Admin.grantable_roles().len(), 5);
        assert!(Role::Supervisor.grantable_roles().is_empty());
    }
}
