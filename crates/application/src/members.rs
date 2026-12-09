//! Changing members: role, deactivation, reactivation (ADR-0002 §3).
//!
//! Rules:
//! - needs `members.manage`, and the role hierarchy: administrators can't
//!   change owners or make anyone an owner;
//! - nobody changes their own membership here;
//! - the workspace always keeps an active owner.

use connectdesk_domain::identity::Role;
use connectdesk_domain::permissions::Permission;
use connectdesk_infrastructure::invitations::{self as repo, LockedMembership};
use serde_json::json;
use uuid::Uuid;

use crate::audit::Audit;
use crate::auth::{AuthService, TenantContext, parse_role};
use crate::error::{AppError, AppResult};
use crate::invitations::Member;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Change {
    Role(Role),
    Deactivate,
    Reactivate,
}

impl AuthService {
    pub async fn change_member_role(
        &self,
        ctx: &TenantContext,
        membership_id: Uuid,
        role: Role,
    ) -> AppResult<Member> {
        self.change_member(ctx, membership_id, Change::Role(role))
            .await
    }

    /// The member loses access to the workspace at once; their other
    /// workspaces are untouched.
    pub async fn deactivate_member(
        &self,
        ctx: &TenantContext,
        membership_id: Uuid,
    ) -> AppResult<Member> {
        self.change_member(ctx, membership_id, Change::Deactivate)
            .await
    }

    pub async fn reactivate_member(
        &self,
        ctx: &TenantContext,
        membership_id: Uuid,
    ) -> AppResult<Member> {
        self.change_member(ctx, membership_id, Change::Reactivate)
            .await
    }

    async fn change_member(
        &self,
        ctx: &TenantContext,
        membership_id: Uuid,
        change: Change,
    ) -> AppResult<Member> {
        ctx.require(Permission::MembersManage)?;
        if let Change::Role(role) = change {
            ctx.require_can_grant(role)?;
        }
        if membership_id == ctx.membership_id() {
            return Err(AppError::Forbidden {
                code: "cannot_change_self",
                message: "You can't change your own membership. Ask another owner or \
                          administrator."
                    .into(),
            });
        }

        let mut tx = self.pool.begin().await?;
        let locked = repo::lock_for_member_change(
            &mut tx,
            ctx.tenant_id(),
            &[membership_id, ctx.membership_id()],
        )
        .await?;
        let find = |id: Uuid| locked.iter().find(|m| m.id == id);

        // The context was built before the locks: re-check the actor, who may
        // have been demoted or deactivated a moment ago.
        let actor = find(ctx.membership_id()).ok_or(AppError::NoActiveWorkspace)?;
        if actor.status != "active" || parse_role(&actor.role)? != ctx.role() {
            return Err(AppError::Forbidden {
                code: "forbidden",
                message: "Your role in this workspace just changed. Reload and try again.".into(),
            });
        }
        let target = find(membership_id).ok_or(AppError::NotFound)?.clone();
        let target_role = parse_role(&target.role)?;
        ctx.require_can_grant(target_role)?;

        let active = target.status == "active";
        let effect = match change {
            Change::Role(role) if role == target_role => None,
            Change::Deactivate if !active => None,
            Change::Reactivate if active => None,
            other => Some(other),
        };
        let Some(effect) = effect else {
            // Already as asked: succeed without a change or an audit record.
            return self.load_member(ctx, membership_id).await;
        };

        let removes_an_owner = active
            && target_role == Role::Owner
            && matches!(effect, Change::Deactivate | Change::Role(_));
        if removes_an_owner && active_owners(&locked) <= 1 {
            return Err(AppError::Conflict {
                code: "last_owner",
                message: "A workspace needs at least one owner. Make someone else an owner \
                          first."
                    .into(),
            });
        }

        let audit = Audit::from(ctx);
        let tenant_id = ctx.tenant_id();
        match effect {
            Change::Role(role) => {
                repo::set_membership_role(&mut tx, tenant_id, membership_id, role.as_str()).await?;
                audit
                    .record(
                        &mut tx,
                        "member.role_changed",
                        ("membership", membership_id),
                        json!({
                            "user_id": target.user_id,
                            "from": target_role.as_str(),
                            "to": role.as_str(),
                        }),
                    )
                    .await?;
            }
            Change::Deactivate => {
                repo::set_membership_status(&mut tx, tenant_id, membership_id, "deactivated")
                    .await?;
                repo::unset_sessions_tenant(&mut tx, tenant_id, target.user_id).await?;
                audit
                    .record(
                        &mut tx,
                        "member.deactivated",
                        ("membership", membership_id),
                        json!({ "user_id": target.user_id, "role": target_role.as_str() }),
                    )
                    .await?;
            }
            Change::Reactivate => {
                repo::set_membership_status(&mut tx, tenant_id, membership_id, "active").await?;
                audit
                    .record(
                        &mut tx,
                        "member.reactivated",
                        ("membership", membership_id),
                        json!({ "user_id": target.user_id, "role": target_role.as_str() }),
                    )
                    .await?;
            }
        }
        tx.commit().await?;
        tracing::info!(
            %tenant_id,
            actor = %ctx.user_id(),
            %membership_id,
            ?effect,
            "member changed"
        );
        self.load_member(ctx, membership_id).await
    }

    async fn load_member(&self, ctx: &TenantContext, membership_id: Uuid) -> AppResult<Member> {
        let mut conn = self.pool.acquire().await?;
        let m = repo::member(&mut conn, ctx.tenant_id(), membership_id)
            .await?
            .ok_or(AppError::NotFound)?;
        Ok(Member {
            membership_id: m.membership_id,
            user_id: m.user_id,
            display_name: m.display_name,
            email: m.email,
            role: parse_role(&m.role)?,
            active: m.status == "active",
            joined_at: m.joined_at,
        })
    }
}

fn active_owners(locked: &[LockedMembership]) -> usize {
    locked
        .iter()
        .filter(|m| m.role == Role::Owner.as_str() && m.status == "active")
        .count()
}
