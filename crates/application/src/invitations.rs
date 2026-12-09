//! Inviting staff to a workspace, and accepting invitations.
//!
//! Owners and administrators invite by email; an invitation carries a role
//! and a single-use link that expires (ADR-0001). Accepting either creates
//! the account (the link proves the mailbox, so the email starts verified)
//! or, for an existing account, requires being logged in as it.

use std::fmt;

use chrono::{DateTime, Utc};
use connectdesk_domain::identity::{Email, Name, Password, Role};
use connectdesk_domain::permissions::Permission;
use connectdesk_domain::validation::Validator;
use connectdesk_infrastructure::audit::Actor;
use connectdesk_infrastructure::identity as repo;
use connectdesk_infrastructure::invitations as invites;
use connectdesk_infrastructure::security::{self, OpaqueToken};
use uuid::Uuid;

use crate::audit::Audit;
use crate::auth::{
    AuthService, ClientMeta, IssuedSession, Me, Principal, TenantContext, blocking,
    is_unique_violation, load_me, parse_role,
};
use crate::emails;
use crate::error::{AppError, AppResult};

// ---------------------------------------------------------------- types

#[derive(Debug, Clone)]
pub struct InviteInput {
    pub email: String,
    pub role: Role,
}

#[derive(Debug, Clone)]
pub struct Invitation {
    pub id: Uuid,
    pub email: String,
    pub role: Role,
    pub invited_by_name: Option<String>,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
}

/// What the invitee sees before accepting.
#[derive(Debug, Clone)]
pub struct InvitationPreview {
    pub workspace_name: String,
    pub email: String,
    pub role: Role,
    pub invited_by_name: Option<String>,
    pub expires_at: DateTime<Utc>,
    /// True: log in as `email` to accept. False: choose a name and password.
    pub account_exists: bool,
}

pub struct AcceptInput {
    pub token: String,
    /// Required when no account exists for the invited email.
    pub display_name: Option<String>,
    /// Required when no account exists for the invited email.
    pub password: Option<String>,
}

impl fmt::Debug for AcceptInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AcceptInput")
            .field("token", &"<redacted>")
            .field("display_name", &self.display_name)
            .field("password", &self.password.as_ref().map(|_| "<redacted>"))
            .finish()
    }
}

#[derive(Debug)]
pub struct AcceptedInvitation {
    /// A new session, when accepting created the account.
    pub session: Option<IssuedSession>,
    pub me: Me,
}

#[derive(Debug, Clone)]
pub struct Member {
    pub membership_id: Uuid,
    pub user_id: Uuid,
    pub display_name: String,
    pub email: String,
    pub role: Role,
    pub active: bool,
    pub joined_at: DateTime<Utc>,
}

// -------------------------------------------------------------- service

impl AuthService {
    /// Invites someone to the workspace by email. Re-inviting an email
    /// replaces its open invitation (and its link).
    pub async fn invite(&self, ctx: &TenantContext, input: InviteInput) -> AppResult<Invitation> {
        require_can_invite_as(ctx, input.role)?;
        let email =
            Email::parse("email", &input.email).map_err(|e| AppError::Validation(vec![e]))?;

        let mut tx = self.pool.begin().await?;
        let inviter = repo::user_profile(&mut tx, ctx.user_id())
            .await?
            .ok_or(AppError::Unauthenticated)?;
        if !inviter.email_verified {
            return Err(AppError::Forbidden {
                code: "email_unverified",
                message: "Confirm your email address before inviting people.".into(),
            });
        }
        if invites::is_active_member_email(&mut tx, ctx.tenant_id(), email.as_str()).await? {
            return Err(AppError::Conflict {
                code: "already_member",
                message: "This person is already a member of the workspace.".into(),
            });
        }
        let workspace = repo::workspace(&mut tx, ctx.tenant_id())
            .await?
            .ok_or(AppError::NotFound)?;

        invites::revoke_open_invitation_for_email(&mut tx, ctx.tenant_id(), email.as_str()).await?;
        let token =
            OpaqueToken::generate().map_err(|e| AppError::internal("invitation token", e))?;
        let row = invites::insert_invitation(
            &mut tx,
            invites::NewInvitation {
                id: repo::new_id(),
                tenant_id: ctx.tenant_id(),
                email: email.as_str(),
                role: input.role.as_str(),
                token_hash: &token.hash,
                invited_by: ctx.user_id(),
                lifetime_secs: self.settings.invitation_lifetime.as_secs_f64(),
            },
        )
        .await?;
        Audit::from(ctx)
            .record(
                &mut tx,
                "invitation.created",
                ("invitation", row.id),
                serde_json::json!({ "email": row.email, "role": input.role.as_str() }),
            )
            .await?;
        tx.commit().await?;

        tracing::info!(
            tenant_id = %ctx.tenant_id(),
            actor = %ctx.user_id(),
            invitation_id = %row.id,
            role = %input.role,
            "invitation created"
        );
        self.mailer.dispatch(emails::invitation(
            &row.email,
            &inviter.display_name,
            &workspace.name,
            input.role.label(),
            &self.links.accept_invitation(&token.secret),
        ));
        invitation(row)
    }

    /// Open invitations (including expired ones), newest first.
    pub async fn list_invitations(&self, ctx: &TenantContext) -> AppResult<Vec<Invitation>> {
        ctx.require(Permission::MembersInvite)?;
        let mut conn = self.pool.acquire().await?;
        invites::list_open_invitations(&mut conn, ctx.tenant_id())
            .await?
            .into_iter()
            .map(invitation)
            .collect()
    }

    /// Revokes an open invitation. An unknown id, another workspace's
    /// invitation and an already closed one all look like not found.
    pub async fn revoke_invitation(
        &self,
        ctx: &TenantContext,
        invitation_id: Uuid,
    ) -> AppResult<()> {
        ctx.require(Permission::MembersInvite)?;
        let mut tx = self.pool.begin().await?;
        let open = invites::open_invitation(&mut tx, ctx.tenant_id(), invitation_id)
            .await?
            .ok_or(AppError::NotFound)?;
        require_can_invite_as(ctx, parse_role(&open.role)?)?;
        if !invites::revoke_invitation(&mut tx, ctx.tenant_id(), invitation_id).await? {
            return Err(AppError::NotFound);
        }
        Audit::from(ctx)
            .record(
                &mut tx,
                "invitation.revoked",
                ("invitation", invitation_id),
                serde_json::json!({ "email": open.email, "role": open.role }),
            )
            .await?;
        tx.commit().await?;
        tracing::info!(
            tenant_id = %ctx.tenant_id(),
            actor = %ctx.user_id(),
            %invitation_id,
            "invitation revoked"
        );
        Ok(())
    }

    /// Shows an open invitation to whoever holds its link.
    pub async fn preview_invitation(&self, token: &str) -> AppResult<InvitationPreview> {
        let hash = security::hash_presented_token(token).ok_or(AppError::InvalidToken)?;
        let mut conn = self.pool.acquire().await?;
        let found = invites::find_invitation_by_token(&mut conn, &hash, false)
            .await?
            .filter(|i| i.open)
            .ok_or(AppError::InvalidToken)?;
        let account_exists = repo::find_user_by_email(&mut conn, &found.email)
            .await?
            .is_some();
        Ok(InvitationPreview {
            role: parse_role(&found.role)?,
            workspace_name: found.workspace_name,
            email: found.email,
            invited_by_name: found.invited_by_name,
            expires_at: found.expires_at,
            account_exists,
        })
    }

    /// Accepts an invitation and makes its workspace the active one.
    ///
    /// - No account for the email: creates it from `display_name` and
    ///   `password` (email verified) and starts a new session.
    /// - An account exists: the caller must be logged in as it.
    pub async fn accept_invitation(
        &self,
        principal: Option<Principal>,
        input: AcceptInput,
        client: ClientMeta,
    ) -> AppResult<AcceptedInvitation> {
        let hash = security::hash_presented_token(&input.token).ok_or(AppError::InvalidToken)?;
        let mut tx = self.pool.begin().await?;
        let invite = invites::find_invitation_by_token(&mut tx, &hash, true)
            .await?
            .filter(|i| i.open)
            .ok_or(AppError::InvalidToken)?;
        let role = parse_role(&invite.role)?;

        let (user_id, session) = match repo::find_user_by_email(&mut tx, &invite.email).await? {
            Some(user) => {
                let principal = principal.ok_or(AppError::Unauthenticated)?;
                if principal.user_id != user.id {
                    return Err(AppError::Forbidden {
                        code: "wrong_account",
                        message: format!(
                            "This invitation is for {}. Log in as that account to accept it.",
                            invite.email
                        ),
                    });
                }
                match invites::membership_state(&mut tx, invite.tenant_id, user.id).await? {
                    Some(m) if m.status == "active" => {
                        return Err(AppError::Conflict {
                            code: "already_member",
                            message: "You are already a member of this workspace.".into(),
                        });
                    }
                    Some(m) => {
                        invites::reactivate_membership(
                            &mut tx,
                            invite.tenant_id,
                            m.id,
                            role.as_str(),
                        )
                        .await?;
                    }
                    None => {
                        repo::insert_membership(
                            &mut tx,
                            repo::new_id(),
                            invite.tenant_id,
                            user.id,
                            role.as_str(),
                        )
                        .await?;
                    }
                }
                repo::mark_email_verified(&mut tx, user.id).await?;
                repo::set_session_tenant(&mut tx, principal.session_id, invite.tenant_id).await?;
                (user.id, None)
            }
            None => {
                let user_id = self
                    .create_invited_user(&mut tx, &invite.email, &input)
                    .await?;
                repo::insert_membership(
                    &mut tx,
                    repo::new_id(),
                    invite.tenant_id,
                    user_id,
                    role.as_str(),
                )
                .await?;
                let session = self
                    .create_session(&mut tx, user_id, Some(invite.tenant_id), &client)
                    .await?;
                (user_id, Some(session))
            }
        };
        invites::mark_invitation_accepted(&mut tx, invite.id).await?;
        Audit {
            tenant_id: invite.tenant_id,
            actor: Actor::User(user_id),
            ip: client.ip,
        }
        .record(
            &mut tx,
            "invitation.accepted",
            ("invitation", invite.id),
            serde_json::json!({
                "email": invite.email,
                "role": role.as_str(),
                "new_account": session.is_some(),
            }),
        )
        .await?;
        let me = load_me(&mut tx, user_id, Some(invite.tenant_id)).await?;
        tx.commit().await?;

        tracing::info!(
            tenant_id = %invite.tenant_id,
            %user_id,
            invitation_id = %invite.id,
            %role,
            new_account = session.is_some(),
            "invitation accepted"
        );
        Ok(AcceptedInvitation { session, me })
    }

    /// Everyone in the workspace, active members first.
    pub async fn list_members(&self, ctx: &TenantContext) -> AppResult<Vec<Member>> {
        ctx.require(Permission::MembersRead)?;
        let mut conn = self.pool.acquire().await?;
        invites::list_members(&mut conn, ctx.tenant_id())
            .await?
            .into_iter()
            .map(|m| {
                Ok(Member {
                    membership_id: m.membership_id,
                    user_id: m.user_id,
                    display_name: m.display_name,
                    email: m.email,
                    role: parse_role(&m.role)?,
                    active: m.status == "active",
                    joined_at: m.joined_at,
                })
            })
            .collect()
    }

    async fn create_invited_user(
        &self,
        conn: &mut sqlx::PgConnection,
        email: &str,
        input: &AcceptInput,
    ) -> AppResult<Uuid> {
        let email = Email::parse("email", email)
            .map_err(|e| AppError::internal("invited email", e.message))?;
        let mut v = Validator::new();
        let name = v.check(Name::parse(
            "display_name",
            input.display_name.as_deref().unwrap_or(""),
        ));
        let password = v.check(Password::parse(
            "password",
            input.password.as_deref().unwrap_or(""),
            Some(&email),
        ));
        v.finish()?;
        let (Some(name), Some(password)) = (name, password) else {
            return Err(AppError::Internal(
                "validator passed with missing values".into(),
            ));
        };

        let password_hash = blocking(move || security::hash_password(password.expose())).await?;
        let user_id = repo::new_id();
        repo::insert_user(conn, user_id, email.as_str(), &password_hash, name.as_str())
            .await
            .map_err(|e| {
                if is_unique_violation(&e) {
                    AppError::Conflict {
                        code: "email_taken",
                        message: "An account with this email already exists. Log in instead."
                            .into(),
                    }
                } else {
                    e.into()
                }
            })?;
        repo::mark_email_verified(conn, user_id).await?;
        Ok(user_id)
    }
}

// -------------------------------------------------------------- helpers

/// Inviting needs `members.invite`, and only roles the inviter could grant
/// (ADR-0002 §3).
fn require_can_invite_as(ctx: &TenantContext, role: Role) -> AppResult<()> {
    ctx.require(Permission::MembersInvite)?;
    ctx.require_can_grant(role)
}

fn invitation(row: invites::InvitationRow) -> AppResult<Invitation> {
    Ok(Invitation {
        id: row.id,
        role: parse_role(&row.role)?,
        email: row.email,
        invited_by_name: row.invited_by_name,
        created_at: row.created_at,
        expires_at: row.expires_at,
    })
}
