//! Sign-up, login, logout, sessions and tenant context (ADR-0001).

use std::fmt;
use std::net::IpAddr;
use std::time::Duration;

use connectdesk_domain::identity::{Email, Name, Password, Role};
use connectdesk_domain::permissions::Permission;
use connectdesk_domain::validation::Validator;
use connectdesk_infrastructure::audit::Actor;
use connectdesk_infrastructure::identity::{self as repo, TokenPurpose};
use connectdesk_infrastructure::mail::Mailer;
use connectdesk_infrastructure::security::{self, OpaqueToken, SecurityError, Verification};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::audit::Audit;
use crate::emails::{self, AppLinks};
use crate::error::{AppError, AppResult};

// ------------------------------------------------------------- settings

#[derive(Debug, Clone)]
pub struct AuthSettings {
    /// A session unused for this long is dead.
    pub session_idle_timeout: Duration,
    /// A session older than this is dead, however active.
    pub session_absolute_lifetime: Duration,
    /// `last_seen_at` is refreshed at most this often.
    pub session_touch_interval: Duration,
    /// Failed logins for one email within `lockout_window` before refusing.
    pub lockout_threshold: i64,
    pub lockout_window: Duration,
    /// How long an email-verification link works.
    pub verify_email_token_lifetime: Duration,
    /// How long a password-reset link works.
    pub reset_password_token_lifetime: Duration,
    /// Minimum gap between two verification or reset emails to one user.
    pub email_resend_interval: Duration,
    /// How long an invitation link works.
    pub invitation_lifetime: Duration,
}

impl Default for AuthSettings {
    /// Values accepted in ADR-0001.
    fn default() -> Self {
        Self {
            session_idle_timeout: Duration::from_secs(7 * 24 * 3600),
            session_absolute_lifetime: Duration::from_secs(30 * 24 * 3600),
            session_touch_interval: Duration::from_secs(60),
            lockout_threshold: 10,
            lockout_window: Duration::from_secs(15 * 60),
            verify_email_token_lifetime: Duration::from_secs(48 * 3600),
            reset_password_token_lifetime: Duration::from_secs(3600),
            email_resend_interval: Duration::from_secs(60),
            invitation_lifetime: Duration::from_secs(7 * 24 * 3600),
        }
    }
}

// ---------------------------------------------------------------- inputs

/// Where a request came from, recorded on sessions and login failures.
#[derive(Debug, Clone, Default)]
pub struct ClientMeta {
    pub ip: Option<IpAddr>,
    pub user_agent: Option<String>,
}

pub struct SignupInput {
    pub display_name: String,
    pub email: String,
    pub password: String,
    pub workspace_name: String,
}

pub struct LoginInput {
    pub email: String,
    pub password: String,
}

impl fmt::Debug for SignupInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SignupInput")
            .field("display_name", &self.display_name)
            .field("email", &self.email)
            .field("password", &"<redacted>")
            .field("workspace_name", &self.workspace_name)
            .finish()
    }
}

impl fmt::Debug for LoginInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LoginInput")
            .field("email", &self.email)
            .field("password", &"<redacted>")
            .finish()
    }
}

// --------------------------------------------------------------- outputs

/// A new session token, to be sent to the browser exactly once.
pub struct IssuedSession {
    pub token: String,
    pub max_age: Duration,
}

impl fmt::Debug for IssuedSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IssuedSession")
            .field("token", &"<redacted>")
            .field("max_age", &self.max_age)
            .finish()
    }
}

/// A request with a valid session.
#[derive(Debug, Clone, Copy)]
pub struct Principal {
    pub user_id: Uuid,
    pub session_id: Uuid,
    active_tenant_id: Option<Uuid>,
}

/// "This user, acting in this workspace, with this role." The only source
/// of a tenant id for handlers (CLAUDE.md rule 1). It can only be built by
/// [`AuthService::tenant_context`], after the membership has been checked.
#[derive(Debug, Clone, Copy)]
pub struct TenantContext {
    tenant_id: Uuid,
    user_id: Uuid,
    membership_id: Uuid,
    role: Role,
    client_ip: Option<IpAddr>,
}

impl TenantContext {
    pub fn tenant_id(&self) -> Uuid {
        self.tenant_id
    }
    pub fn user_id(&self) -> Uuid {
        self.user_id
    }
    pub fn membership_id(&self) -> Uuid {
        self.membership_id
    }
    pub fn role(&self) -> Role {
        self.role
    }
    /// Where the request came from, for the audit log.
    pub fn client_ip(&self) -> Option<IpAddr> {
        self.client_ip
    }

    /// Fails with `forbidden` unless the member's role grants `permission`
    /// (ADR-0002). Call first in every use case that touches tenant data.
    pub fn require(&self, permission: Permission) -> AppResult<()> {
        if self.role.grants(permission) {
            return Ok(());
        }
        tracing::info!(
            tenant_id = %self.tenant_id,
            user_id = %self.user_id,
            role = %self.role,
            %permission,
            "permission denied"
        );
        Err(AppError::Forbidden {
            code: "forbidden",
            message: "Your role doesn't allow this.".into(),
        })
    }

    /// Fails with `forbidden` unless the member may give (or take away)
    /// `role`: the role hierarchy of ADR-0002 §3.
    pub fn require_can_grant(&self, role: Role) -> AppResult<()> {
        if self.role.can_grant(role) {
            return Ok(());
        }
        Err(AppError::Forbidden {
            code: "forbidden",
            message: format!("Your role can't give or change the {} role.", role.label()),
        })
    }
}

#[derive(Debug, Clone)]
pub struct MeUser {
    pub id: Uuid,
    pub email: String,
    pub display_name: String,
    pub email_verified: bool,
}

#[derive(Debug, Clone)]
pub struct WorkspaceSummary {
    pub id: Uuid,
    pub name: String,
    pub role: Role,
}

/// The signed-in user and their workspaces.
#[derive(Debug, Clone)]
pub struct Me {
    pub user: MeUser,
    pub active_workspace: Option<WorkspaceSummary>,
    pub workspaces: Vec<WorkspaceSummary>,
}

#[derive(Debug, Clone)]
pub struct WorkspaceDetails {
    pub id: Uuid,
    pub name: String,
    pub time_zone: String,
}

// --------------------------------------------------------------- service

#[derive(Clone)]
pub struct AuthService {
    pub(crate) pool: PgPool,
    pub(crate) settings: AuthSettings,
    pub(crate) mailer: Mailer,
    pub(crate) links: AppLinks,
}

impl AuthService {
    pub fn new(pool: PgPool, settings: AuthSettings, mailer: Mailer, links: AppLinks) -> Self {
        Self {
            pool,
            settings,
            mailer,
            links,
        }
    }

    pub fn settings(&self) -> &AuthSettings {
        &self.settings
    }

    /// Creates a user, their workspace and an owner membership in one
    /// transaction, and logs them in.
    pub async fn signup(
        &self,
        input: SignupInput,
        client: ClientMeta,
    ) -> AppResult<(IssuedSession, Me)> {
        let mut v = Validator::new();
        let display_name = v.check(Name::parse("display_name", &input.display_name));
        let email = v.check(Email::parse("email", &input.email));
        let password = v.check(Password::parse("password", &input.password, email.as_ref()));
        let workspace_name = v.check(Name::parse("workspace_name", &input.workspace_name));
        v.finish()?;
        let (Some(display_name), Some(email), Some(password), Some(workspace_name)) =
            (display_name, email, password, workspace_name)
        else {
            return Err(AppError::Internal(
                "validator passed with missing values".into(),
            ));
        };

        let password_hash = blocking(move || security::hash_password(password.expose())).await?;

        let user_id = repo::new_id();
        let tenant_id = repo::new_id();
        let mut tx = self.pool.begin().await?;

        repo::insert_user(
            &mut tx,
            user_id,
            email.as_str(),
            &password_hash,
            display_name.as_str(),
        )
        .await
        .map_err(|e| {
            if is_unique_violation(&e) {
                AppError::Conflict {
                    code: "email_taken",
                    message: "An account with this email already exists. Log in instead.".into(),
                }
            } else {
                e.into()
            }
        })?;
        repo::insert_workspace(&mut tx, tenant_id, workspace_name.as_str()).await?;
        repo::insert_membership(
            &mut tx,
            repo::new_id(),
            tenant_id,
            user_id,
            Role::Owner.as_str(),
        )
        .await?;
        let session = self
            .create_session(&mut tx, user_id, Some(tenant_id), &client)
            .await?;
        Audit {
            tenant_id,
            actor: Actor::User(user_id),
            ip: client.ip,
        }
        .record(
            &mut tx,
            "workspace.created",
            ("workspace", tenant_id),
            serde_json::json!({ "name": workspace_name.as_str() }),
        )
        .await?;
        let verify_token = self
            .issue_user_token(&mut tx, user_id, TokenPurpose::VerifyEmail)
            .await?;
        let me = load_me(&mut tx, user_id, Some(tenant_id)).await?;
        tx.commit().await?;

        tracing::info!(%user_id, %tenant_id, "signup: user and workspace created");
        self.mailer.dispatch(emails::verify_email(
            &me.user.email,
            &me.user.display_name,
            &self.links.verify_email(&verify_token),
        ));
        Ok((session, me))
    }

    /// Checks credentials and starts a session. Every failure, including an
    /// unknown email or a locked account, looks the same and takes about
    /// the same time.
    pub async fn login(
        &self,
        input: LoginInput,
        client: ClientMeta,
    ) -> AppResult<(IssuedSession, Me)> {
        let email =
            Email::parse("email", &input.email).map_err(|e| AppError::Validation(vec![e]))?;
        // Bound hashing work; such passwords can never be valid anyway.
        if input.password.is_empty() || input.password.chars().count() > Password::MAX_CHARS {
            return Err(AppError::InvalidCredentials);
        }

        let mut conn = self.pool.acquire().await?;
        let failures = repo::recent_login_failures(
            &mut conn,
            email.as_str(),
            self.settings.lockout_window.as_secs_f64(),
        )
        .await?;
        let locked = failures >= self.settings.lockout_threshold;
        let user = repo::find_user_for_login(&mut conn, email.as_str()).await?;

        let password = input.password;
        let verification = match (&user, locked) {
            (Some(u), false) => {
                let stored = u.password_hash.clone();
                let pw = password.clone();
                blocking(move || security::verify_password(&pw, &stored)).await?
            }
            _ => {
                let pw = password.clone();
                blocking(move || {
                    security::verify_password_dummy(&pw);
                    Ok(Verification {
                        valid: false,
                        needs_rehash: false,
                    })
                })
                .await?
            }
        };

        let user = match user {
            Some(u) if verification.valid => u,
            _ => {
                repo::record_login_failure(&mut conn, email.as_str(), client.ip).await?;
                if locked {
                    tracing::warn!("login refused: too many recent failures for this email");
                }
                return Err(AppError::InvalidCredentials);
            }
        };

        repo::clear_login_failures(&mut conn, email.as_str()).await?;
        if verification.needs_rehash {
            match blocking(move || security::hash_password(&password)).await {
                Ok(hash) => repo::update_password_hash(&mut conn, user.id, &hash).await?,
                Err(e) => tracing::warn!(error = %e, "login: password rehash failed"),
            }
        }

        let tenant_id = repo::user_workspaces(&mut conn, user.id)
            .await?
            .first()
            .map(|w| w.id);
        let session = self
            .create_session(&mut conn, user.id, tenant_id, &client)
            .await?;
        let me = load_me(&mut conn, user.id, tenant_id).await?;
        tracing::info!(user_id = %user.id, "login succeeded");
        Ok((session, me))
    }

    /// Ends the session the token belongs to. Unknown tokens are ignored.
    pub async fn logout(&self, token: &str) -> AppResult<()> {
        if let Some(hash) = security::hash_presented_token(token) {
            let mut conn = self.pool.acquire().await?;
            repo::delete_session(&mut conn, &hash).await?;
        }
        Ok(())
    }

    /// Resolves a session token presented by a client.
    pub async fn authenticate(&self, token: &str) -> AppResult<Principal> {
        let hash = security::hash_presented_token(token).ok_or(AppError::Unauthenticated)?;
        let mut conn = self.pool.acquire().await?;
        let session = repo::find_live_session(
            &mut conn,
            &hash,
            self.settings.session_idle_timeout.as_secs_f64(),
            self.settings.session_touch_interval.as_secs_f64(),
        )
        .await?
        .ok_or(AppError::Unauthenticated)?;

        if session.needs_touch
            && let Err(e) = repo::touch_session(&mut conn, session.id).await
        {
            // Not fatal: the request can proceed; the next one retries.
            tracing::warn!(error = %e, "failed to refresh session last_seen_at");
        }
        Ok(Principal {
            user_id: session.user_id,
            session_id: session.id,
            active_tenant_id: session.active_tenant_id,
        })
    }

    /// Turns a session into a tenant context, after checking that the user
    /// still has an active membership in the session's workspace.
    pub async fn tenant_context(
        &self,
        principal: &Principal,
        client_ip: Option<IpAddr>,
    ) -> AppResult<TenantContext> {
        let tenant_id = principal
            .active_tenant_id
            .ok_or(AppError::NoActiveWorkspace)?;
        let mut conn = self.pool.acquire().await?;
        let membership = repo::active_membership(&mut conn, tenant_id, principal.user_id)
            .await?
            .ok_or(AppError::NoActiveWorkspace)?;
        Ok(TenantContext {
            tenant_id,
            user_id: principal.user_id,
            membership_id: membership.id,
            role: parse_role(&membership.role)?,
            client_ip,
        })
    }

    pub async fn me(&self, principal: &Principal) -> AppResult<Me> {
        let mut conn = self.pool.acquire().await?;
        load_me(&mut conn, principal.user_id, principal.active_tenant_id).await
    }

    /// Makes `workspace_id` the session's active workspace. A workspace the
    /// user is not an active member of is reported as not found.
    pub async fn switch_workspace(
        &self,
        principal: &Principal,
        workspace_id: Uuid,
    ) -> AppResult<Me> {
        let mut conn = self.pool.acquire().await?;
        repo::active_membership(&mut conn, workspace_id, principal.user_id)
            .await?
            .ok_or(AppError::NotFound)?;
        repo::set_session_tenant(&mut conn, principal.session_id, workspace_id).await?;
        load_me(&mut conn, principal.user_id, Some(workspace_id)).await
    }

    pub async fn current_workspace(&self, ctx: &TenantContext) -> AppResult<WorkspaceDetails> {
        ctx.require(Permission::WorkspaceRead)?;
        let mut conn = self.pool.acquire().await?;
        let w = repo::workspace(&mut conn, ctx.tenant_id())
            .await?
            .ok_or(AppError::NotFound)?;
        Ok(WorkspaceDetails {
            id: w.id,
            name: w.name,
            time_zone: w.time_zone,
        })
    }

    /// Deletes dead sessions and stale login-failure records.
    pub async fn cleanup(&self) -> AppResult<(u64, u64)> {
        let mut conn = self.pool.acquire().await?;
        let sessions =
            repo::delete_dead_sessions(&mut conn, self.settings.session_idle_timeout.as_secs_f64())
                .await?;
        let failures =
            repo::delete_old_login_failures(&mut conn, self.settings.lockout_window.as_secs_f64())
                .await?;
        Ok((sessions, failures))
    }

    /// Stores a new single-use token and returns its secret, for a link.
    pub(crate) async fn issue_user_token(
        &self,
        conn: &mut PgConnection,
        user_id: Uuid,
        purpose: TokenPurpose,
    ) -> AppResult<String> {
        let lifetime = match purpose {
            TokenPurpose::VerifyEmail => self.settings.verify_email_token_lifetime,
            TokenPurpose::ResetPassword => self.settings.reset_password_token_lifetime,
        };
        let token = OpaqueToken::generate().map_err(|e| AppError::internal("user token", e))?;
        repo::insert_user_token(conn, user_id, purpose, &token.hash, lifetime.as_secs_f64())
            .await?;
        Ok(token.secret)
    }

    pub(crate) async fn create_session(
        &self,
        conn: &mut PgConnection,
        user_id: Uuid,
        active_tenant_id: Option<Uuid>,
        client: &ClientMeta,
    ) -> AppResult<IssuedSession> {
        let token = OpaqueToken::generate().map_err(|e| AppError::internal("session token", e))?;
        let user_agent = client
            .user_agent
            .as_deref()
            .map(|ua| truncate_chars(ua, 512));
        repo::insert_session(
            conn,
            repo::NewSessionRow {
                id: repo::new_id(),
                user_id,
                token_hash: &token.hash,
                active_tenant_id,
                absolute_lifetime_secs: self.settings.session_absolute_lifetime.as_secs_f64(),
                ip: client.ip,
                user_agent,
            },
        )
        .await?;
        Ok(IssuedSession {
            token: token.secret,
            max_age: self.settings.session_absolute_lifetime,
        })
    }
}

// --------------------------------------------------------------- helpers

pub(crate) async fn load_me(
    conn: &mut PgConnection,
    user_id: Uuid,
    active_tenant_id: Option<Uuid>,
) -> AppResult<Me> {
    let profile = repo::user_profile(conn, user_id)
        .await?
        .ok_or(AppError::Unauthenticated)?;
    let workspaces = repo::user_workspaces(conn, user_id)
        .await?
        .into_iter()
        .map(|w| {
            Ok(WorkspaceSummary {
                id: w.id,
                name: w.name,
                role: parse_role(&w.role)?,
            })
        })
        .collect::<AppResult<Vec<_>>>()?;
    let active_workspace = active_tenant_id
        .and_then(|id| workspaces.iter().find(|w| w.id == id))
        .cloned();
    Ok(Me {
        user: MeUser {
            id: profile.id,
            email: profile.email,
            display_name: profile.display_name,
            email_verified: profile.email_verified,
        },
        active_workspace,
        workspaces,
    })
}

pub(crate) fn parse_role(raw: &str) -> AppResult<Role> {
    raw.parse()
        .map_err(|e| AppError::internal("role stored in database", e))
}

pub(crate) fn is_unique_violation(err: &sqlx::Error) -> bool {
    err.as_database_error()
        .is_some_and(|e| e.is_unique_violation())
}

fn truncate_chars(s: &str, max: usize) -> &str {
    match s.char_indices().nth(max) {
        Some((idx, _)) => &s[..idx],
        None => s,
    }
}

/// Runs CPU-heavy security work off the async runtime.
pub(crate) async fn blocking<T, F>(f: F) -> AppResult<T>
where
    F: FnOnce() -> Result<T, SecurityError> + Send + 'static,
    T: Send + 'static,
{
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| AppError::internal("blocking task", e))?
        .map_err(|e| AppError::internal("security", e))
}

#[cfg(test)]
mod tests {
    use super::truncate_chars;

    #[test]
    fn truncates_on_character_boundaries() {
        assert_eq!(truncate_chars("abc", 5), "abc");
        assert_eq!(truncate_chars("abcdef", 3), "abc");
        assert_eq!(truncate_chars("ñññ", 2), "ññ");
    }
}
