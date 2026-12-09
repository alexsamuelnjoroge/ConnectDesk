//! Invitations and membership changes. Every query that reads or changes a
//! workspace's data is scoped by `tenant_id`.

use chrono::{DateTime, Utc};
use sqlx::PgConnection;
use uuid::Uuid;

pub struct NewInvitation<'a> {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub email: &'a str,
    pub role: &'a str,
    pub token_hash: &'a [u8; 32],
    pub invited_by: Uuid,
    pub lifetime_secs: f64,
}

/// An open invitation, as listed to the workspace's admins.
#[derive(Debug, Clone)]
pub struct InvitationRow {
    pub id: Uuid,
    pub email: String,
    pub role: String,
    pub invited_by_name: Option<String>,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
}

/// An invitation found by its token, with what the invitee needs to see.
#[derive(Debug, Clone)]
pub struct InvitationByToken {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub workspace_name: String,
    pub email: String,
    pub role: String,
    pub invited_by_name: Option<String>,
    pub expires_at: DateTime<Utc>,
    /// Not accepted, not revoked and not expired.
    pub open: bool,
}

#[derive(Debug, Clone)]
pub struct MemberRow {
    pub membership_id: Uuid,
    pub user_id: Uuid,
    pub display_name: String,
    pub email: String,
    pub role: String,
    pub status: String,
    pub joined_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct MembershipState {
    pub id: Uuid,
    pub status: String,
}

/// Whether the email belongs to an active member of the workspace.
pub async fn is_active_member_email(
    conn: &mut PgConnection,
    tenant_id: Uuid,
    email: &str,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS (
               SELECT 1 FROM memberships m JOIN users u ON u.id = m.user_id
               WHERE m.tenant_id = $1 AND u.email = $2::text::citext AND m.status = 'active'
           ) AS "exists!""#,
        tenant_id,
        email,
    )
    .fetch_one(conn)
    .await
}

/// Revokes the open invitation for this email, if any (before re-inviting).
pub async fn revoke_open_invitation_for_email(
    conn: &mut PgConnection,
    tenant_id: Uuid,
    email: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE invitations SET revoked_at = now()
         WHERE tenant_id = $1 AND email = $2::text::citext
           AND accepted_at IS NULL AND revoked_at IS NULL",
        tenant_id,
        email,
    )
    .execute(conn)
    .await
    .map(|_| ())
}

pub async fn insert_invitation(
    conn: &mut PgConnection,
    new: NewInvitation<'_>,
) -> Result<InvitationRow, sqlx::Error> {
    sqlx::query_as!(
        InvitationRow,
        r#"WITH inserted AS (
               INSERT INTO invitations (id, tenant_id, email, role, token_hash, invited_by, expires_at)
               VALUES ($1, $2, $3::text::citext, $4, $5, $6, now() + make_interval(secs => $7))
               RETURNING id, email, role, invited_by, created_at, expires_at
           )
           SELECT i.id AS "id!", i.email::text AS "email!", i.role AS "role!",
                  u.display_name AS "invited_by_name?", i.created_at AS "created_at!",
                  i.expires_at AS "expires_at!"
           FROM inserted i LEFT JOIN users u ON u.id = i.invited_by"#,
        new.id,
        new.tenant_id,
        new.email,
        new.role,
        new.token_hash.as_slice(),
        new.invited_by,
        new.lifetime_secs,
    )
    .fetch_one(conn)
    .await
}

/// Invitations not yet accepted or revoked, newest first. Expired ones are
/// included so admins can see them and invite again.
pub async fn list_open_invitations(
    conn: &mut PgConnection,
    tenant_id: Uuid,
) -> Result<Vec<InvitationRow>, sqlx::Error> {
    sqlx::query_as!(
        InvitationRow,
        r#"SELECT i.id AS "id!", i.email::text AS "email!", i.role AS "role!",
                  u.display_name AS "invited_by_name?", i.created_at AS "created_at!",
                  i.expires_at AS "expires_at!"
           FROM invitations i LEFT JOIN users u ON u.id = i.invited_by
           WHERE i.tenant_id = $1 AND i.accepted_at IS NULL AND i.revoked_at IS NULL
           ORDER BY i.created_at DESC, i.id DESC"#,
        tenant_id,
    )
    .fetch_all(conn)
    .await
}

#[derive(Debug, Clone)]
pub struct OpenInvitation {
    pub email: String,
    pub role: String,
}

/// An open invitation in this workspace, if there is one.
pub async fn open_invitation(
    conn: &mut PgConnection,
    tenant_id: Uuid,
    invitation_id: Uuid,
) -> Result<Option<OpenInvitation>, sqlx::Error> {
    sqlx::query_as!(
        OpenInvitation,
        r#"SELECT email::text AS "email!", role FROM invitations
         WHERE tenant_id = $1 AND id = $2 AND accepted_at IS NULL AND revoked_at IS NULL"#,
        tenant_id,
        invitation_id,
    )
    .fetch_optional(conn)
    .await
}

/// Revokes an open invitation in this workspace. False if there is none.
pub async fn revoke_invitation(
    conn: &mut PgConnection,
    tenant_id: Uuid,
    invitation_id: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query!(
        "UPDATE invitations SET revoked_at = now()
         WHERE tenant_id = $1 AND id = $2 AND accepted_at IS NULL AND revoked_at IS NULL",
        tenant_id,
        invitation_id,
    )
    .execute(conn)
    .await
    .map(|r| r.rows_affected() == 1)
}

/// Finds an invitation by its token hash. With `lock`, the row stays locked
/// until the transaction ends, so two accepts cannot race.
pub async fn find_invitation_by_token(
    conn: &mut PgConnection,
    token_hash: &[u8; 32],
    lock: bool,
) -> Result<Option<InvitationByToken>, sqlx::Error> {
    if lock {
        sqlx::query_scalar!(
            "SELECT id FROM invitations WHERE token_hash = $1 FOR UPDATE",
            token_hash.as_slice(),
        )
        .fetch_optional(&mut *conn)
        .await?;
    }
    sqlx::query_as!(
        InvitationByToken,
        r#"SELECT i.id AS "id!", i.tenant_id AS "tenant_id!", w.name AS "workspace_name!",
                  i.email::text AS "email!", i.role AS "role!",
                  u.display_name AS "invited_by_name?", i.expires_at AS "expires_at!",
                  (i.accepted_at IS NULL AND i.revoked_at IS NULL AND i.expires_at > now())
                      AS "open!"
           FROM invitations i
           JOIN workspaces w ON w.id = i.tenant_id
           LEFT JOIN users u ON u.id = i.invited_by
           WHERE i.token_hash = $1"#,
        token_hash.as_slice(),
    )
    .fetch_optional(conn)
    .await
}

pub async fn mark_invitation_accepted(
    conn: &mut PgConnection,
    invitation_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE invitations SET accepted_at = now() WHERE id = $1",
        invitation_id,
    )
    .execute(conn)
    .await
    .map(|_| ())
}

/// The user's membership in the workspace, active or not.
pub async fn membership_state(
    conn: &mut PgConnection,
    tenant_id: Uuid,
    user_id: Uuid,
) -> Result<Option<MembershipState>, sqlx::Error> {
    sqlx::query_as!(
        MembershipState,
        "SELECT id, status FROM memberships WHERE tenant_id = $1 AND user_id = $2",
        tenant_id,
        user_id,
    )
    .fetch_optional(conn)
    .await
}

/// Reactivates a deactivated membership with a new role.
pub async fn reactivate_membership(
    conn: &mut PgConnection,
    tenant_id: Uuid,
    membership_id: Uuid,
    role: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE memberships SET status = 'active', role = $3 WHERE tenant_id = $1 AND id = $2",
        tenant_id,
        membership_id,
        role,
    )
    .execute(conn)
    .await
    .map(|_| ())
}

/// Every member of the workspace, active first, then by name.
pub async fn list_members(
    conn: &mut PgConnection,
    tenant_id: Uuid,
) -> Result<Vec<MemberRow>, sqlx::Error> {
    sqlx::query_as!(
        MemberRow,
        r#"SELECT m.id AS "membership_id!", u.id AS "user_id!", u.display_name AS "display_name!",
                  u.email::text AS "email!", m.role AS "role!", m.status AS "status!",
                  m.created_at AS "joined_at!"
           FROM memberships m JOIN users u ON u.id = m.user_id
           WHERE m.tenant_id = $1
           ORDER BY m.status = 'active' DESC, lower(u.display_name), u.id"#,
        tenant_id,
    )
    .fetch_all(conn)
    .await
}

/// A membership as locked for a change.
#[derive(Debug, Clone)]
pub struct LockedMembership {
    pub id: Uuid,
    pub user_id: Uuid,
    pub role: String,
    pub status: String,
}

/// Locks the given memberships and every active owner of the workspace, in
/// id order (a fixed order, so concurrent changes can't deadlock), and
/// returns them. Rows changed by a transaction that committed while this
/// one waited are re-read, so the result reflects the latest state.
pub async fn lock_for_member_change(
    conn: &mut PgConnection,
    tenant_id: Uuid,
    membership_ids: &[Uuid],
) -> Result<Vec<LockedMembership>, sqlx::Error> {
    sqlx::query_as!(
        LockedMembership,
        "SELECT id, user_id, role, status FROM memberships
         WHERE tenant_id = $1
           AND (id = ANY($2) OR (role = 'owner' AND status = 'active'))
         ORDER BY id
         FOR UPDATE",
        tenant_id,
        membership_ids,
    )
    .fetch_all(conn)
    .await
}

pub async fn set_membership_role(
    conn: &mut PgConnection,
    tenant_id: Uuid,
    membership_id: Uuid,
    role: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE memberships SET role = $3 WHERE tenant_id = $1 AND id = $2",
        tenant_id,
        membership_id,
        role,
    )
    .execute(conn)
    .await
    .map(|_| ())
}

pub async fn set_membership_status(
    conn: &mut PgConnection,
    tenant_id: Uuid,
    membership_id: Uuid,
    status: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE memberships SET status = $3 WHERE tenant_id = $1 AND id = $2",
        tenant_id,
        membership_id,
        status,
    )
    .execute(conn)
    .await
    .map(|_| ())
}

/// One member of the workspace.
pub async fn member(
    conn: &mut PgConnection,
    tenant_id: Uuid,
    membership_id: Uuid,
) -> Result<Option<MemberRow>, sqlx::Error> {
    sqlx::query_as!(
        MemberRow,
        r#"SELECT m.id AS "membership_id!", u.id AS "user_id!", u.display_name AS "display_name!",
                  u.email::text AS "email!", m.role AS "role!", m.status AS "status!",
                  m.created_at AS "joined_at!"
           FROM memberships m JOIN users u ON u.id = m.user_id
           WHERE m.tenant_id = $1 AND m.id = $2"#,
        tenant_id,
        membership_id,
    )
    .fetch_optional(conn)
    .await
}

/// Sessions of the user that act in this workspace stop doing so (after
/// the user is deactivated there). Their other workspaces are untouched.
pub async fn unset_sessions_tenant(
    conn: &mut PgConnection,
    tenant_id: Uuid,
    user_id: Uuid,
) -> Result<u64, sqlx::Error> {
    sqlx::query!(
        "UPDATE sessions SET active_tenant_id = NULL
         WHERE user_id = $1 AND active_tenant_id = $2",
        user_id,
        tenant_id,
    )
    .execute(conn)
    .await
    .map(|r| r.rows_affected())
}
