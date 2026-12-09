//! Email verification and password reset, through single-use emailed
//! tokens (ADR-0001: only a SHA-256 hash of each token is stored).

use std::fmt;

use connectdesk_domain::identity::{Email, Password};
use connectdesk_infrastructure::identity::{self as repo, TokenPurpose};
use connectdesk_infrastructure::security;

use crate::auth::{AuthService, Principal, blocking};
use crate::emails;
use crate::error::{AppError, AppResult};

pub struct PasswordResetInput {
    pub token: String,
    pub new_password: String,
}

impl fmt::Debug for PasswordResetInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PasswordResetInput")
            .field("token", &"<redacted>")
            .field("new_password", &"<redacted>")
            .finish()
    }
}

impl AuthService {
    /// Redeems an email-verification link. Works without a session, so the
    /// link can be opened on another device.
    pub async fn verify_email(&self, token: &str) -> AppResult<()> {
        let hash = security::hash_presented_token(token).ok_or(AppError::InvalidToken)?;
        let mut tx = self.pool.begin().await?;
        let user_id = repo::consume_user_token(&mut tx, &hash, TokenPurpose::VerifyEmail)
            .await?
            .ok_or(AppError::InvalidToken)?;
        repo::mark_email_verified(&mut tx, user_id).await?;
        repo::retire_user_tokens(&mut tx, user_id, TokenPurpose::VerifyEmail).await?;
        tx.commit().await?;
        tracing::info!(%user_id, "email verified");
        Ok(())
    }

    /// Sends a fresh verification email to the signed-in user. Does nothing
    /// if the email is already verified.
    pub async fn resend_verification(&self, principal: &Principal) -> AppResult<()> {
        let mut conn = self.pool.acquire().await?;
        let user = repo::user_profile(&mut conn, principal.user_id)
            .await?
            .ok_or(AppError::Unauthenticated)?;
        if user.email_verified {
            return Ok(());
        }
        let interval = self.settings.email_resend_interval;
        if repo::user_token_issued_recently(
            &mut conn,
            user.id,
            TokenPurpose::VerifyEmail,
            interval.as_secs_f64(),
        )
        .await?
        {
            return Err(AppError::RateLimited {
                retry_after: interval,
            });
        }
        let token = self
            .issue_user_token(&mut conn, user.id, TokenPurpose::VerifyEmail)
            .await?;
        self.mailer.dispatch(emails::verify_email(
            &user.email,
            &user.display_name,
            &self.links.verify_email(&token),
        ));
        Ok(())
    }

    /// Emails a reset link if the address belongs to an account. Succeeds
    /// either way, in about the same time, so it reveals nothing about
    /// which emails are registered.
    pub async fn request_password_reset(&self, email: &str) -> AppResult<()> {
        let email = Email::parse("email", email).map_err(|e| AppError::Validation(vec![e]))?;
        let mut tx = self.pool.begin().await?;
        let Some(user) = repo::find_user_by_email(&mut tx, email.as_str()).await? else {
            return Ok(());
        };
        if repo::user_token_issued_recently(
            &mut tx,
            user.id,
            TokenPurpose::ResetPassword,
            self.settings.email_resend_interval.as_secs_f64(),
        )
        .await?
        {
            // Silently skip: an error here would confirm the account exists.
            return Ok(());
        }
        // Only the newest link works.
        repo::retire_user_tokens(&mut tx, user.id, TokenPurpose::ResetPassword).await?;
        let token = self
            .issue_user_token(&mut tx, user.id, TokenPurpose::ResetPassword)
            .await?;
        tx.commit().await?;
        tracing::info!(user_id = %user.id, "password reset requested");
        self.mailer.dispatch(emails::reset_password(
            &user.email,
            &user.display_name,
            &self.links.reset_password(&token),
        ));
        Ok(())
    }

    /// Sets a new password from a reset link. Signs the user out everywhere,
    /// lifts any login lockout and, since the link proved they can read the
    /// mailbox, marks the email verified.
    pub async fn reset_password(&self, input: PasswordResetInput) -> AppResult<()> {
        let hash = security::hash_presented_token(&input.token).ok_or(AppError::InvalidToken)?;
        let mut tx = self.pool.begin().await?;
        // Consumed inside the transaction: if anything below fails, the
        // rollback leaves the link usable.
        let user_id = repo::consume_user_token(&mut tx, &hash, TokenPurpose::ResetPassword)
            .await?
            .ok_or(AppError::InvalidToken)?;
        let user = repo::user_profile(&mut tx, user_id)
            .await?
            .ok_or(AppError::InvalidToken)?;
        let email = Email::parse("email", &user.email)
            .map_err(|e| AppError::internal("stored email", e.message))?;
        let password = Password::parse("new_password", &input.new_password, Some(&email))
            .map_err(|e| AppError::Validation(vec![e]))?;

        let password_hash = blocking(move || security::hash_password(password.expose())).await?;
        repo::update_password_hash(&mut tx, user_id, &password_hash).await?;
        repo::retire_user_tokens(&mut tx, user_id, TokenPurpose::ResetPassword).await?;
        repo::mark_email_verified(&mut tx, user_id).await?;
        repo::clear_login_failures(&mut tx, email.as_str()).await?;
        let sessions = repo::delete_user_sessions(&mut tx, user_id).await?;
        tx.commit().await?;

        tracing::info!(%user_id, sessions, "password reset; all sessions ended");
        self.mailer.dispatch(emails::password_changed(
            &user.email,
            &user.display_name,
            &self.links.forgot_password(),
        ));
        Ok(())
    }
}
