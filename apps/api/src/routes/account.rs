//! `/api/v1/auth/verify-email*` and `/api/v1/auth/password-reset*`.

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::IntoResponse;
use connectdesk_application::account::PasswordResetInput;
use serde::Deserialize;
use utoipa::ToSchema;

use crate::AppState;
use crate::error::{ApiResult, Problem};
use crate::extract::{ApiJson, Authenticated};
use crate::session_cookie;

/// A token from an emailed link (the `#token=` part).
#[derive(Deserialize, ToSchema)]
pub struct TokenRequest {
    pub token: String,
}

#[derive(Deserialize, ToSchema)]
pub struct PasswordResetRequest {
    #[schema(example = "wanjiru@duka.co.ke")]
    pub email: String,
}

#[derive(Deserialize, ToSchema)]
pub struct PasswordResetConfirmRequest {
    pub token: String,
    /// 12 to 128 characters.
    pub new_password: String,
}

/// Confirm an email address with the token from the verification email.
#[utoipa::path(
    post,
    path = "/api/v1/auth/verify-email",
    tag = "auth",
    request_body = TokenRequest,
    responses(
        (status = 204, description = "Email verified"),
        (status = 400, description = "Link invalid, expired or used (`invalid_token`)", body = Problem),
    )
)]
pub async fn verify_email(
    State(state): State<AppState>,
    ApiJson(body): ApiJson<TokenRequest>,
) -> ApiResult<StatusCode> {
    state.auth.verify_email(&body.token).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Send the signed-in user a new verification email.
#[utoipa::path(
    post,
    path = "/api/v1/auth/verify-email/resend",
    tag = "auth",
    responses(
        (status = 204, description = "Email sent, or the address is already verified"),
        (status = 401, description = "Not logged in (`unauthenticated`)", body = Problem),
        (status = 429, description = "Sent too recently (`rate_limited`); see `Retry-After`", body = Problem),
    )
)]
pub async fn resend_verification(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> ApiResult<StatusCode> {
    state.auth.resend_verification(&principal).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Ask for a password-reset email. Always accepted, whether or not the
/// address has an account.
#[utoipa::path(
    post,
    path = "/api/v1/auth/password-reset",
    tag = "auth",
    request_body = PasswordResetRequest,
    responses(
        (status = 202, description = "If the address has an account, a reset link is on its way"),
        (status = 422, description = "Not an email address (`validation_failed`)", body = Problem),
    )
)]
pub async fn request_password_reset(
    State(state): State<AppState>,
    ApiJson(body): ApiJson<PasswordResetRequest>,
) -> ApiResult<StatusCode> {
    state.auth.request_password_reset(&body.email).await?;
    Ok(StatusCode::ACCEPTED)
}

/// Set a new password with the token from the reset email. Ends every
/// session of the account, so the user logs in again.
#[utoipa::path(
    post,
    path = "/api/v1/auth/password-reset/confirm",
    tag = "auth",
    request_body = PasswordResetConfirmRequest,
    responses(
        (status = 204, description = "Password changed; all sessions ended and the cookie cleared"),
        (status = 400, description = "Link invalid, expired or used (`invalid_token`)", body = Problem),
        (status = 422, description = "New password rejected (`validation_failed`)", body = Problem),
    )
)]
pub async fn reset_password(
    State(state): State<AppState>,
    ApiJson(body): ApiJson<PasswordResetConfirmRequest>,
) -> ApiResult<impl IntoResponse> {
    state
        .auth
        .reset_password(PasswordResetInput {
            token: body.token,
            new_password: body.new_password,
        })
        .await?;
    let mut headers = HeaderMap::new();
    headers.insert(
        header::SET_COOKIE,
        session_cookie::clear(state.web.cookie_secure)?,
    );
    Ok((StatusCode::NO_CONTENT, headers))
}
