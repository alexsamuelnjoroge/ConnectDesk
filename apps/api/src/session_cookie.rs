//! The session cookie (ADR-0001 decision 4): `HttpOnly`, `SameSite=Lax`,
//! `Path=/`, and `Secure` whenever the app is served over https.

use std::time::Duration;

use axum::http::HeaderValue;
use connectdesk_application::AppError;

pub const SESSION_COOKIE: &str = "cd_session";

fn build(value: &str, max_age_secs: u64, secure: bool) -> Result<HeaderValue, AppError> {
    let secure = if secure { "; Secure" } else { "" };
    HeaderValue::from_str(&format!(
        "{SESSION_COOKIE}={value}; Path=/; Max-Age={max_age_secs}; HttpOnly; SameSite=Lax{secure}"
    ))
    .map_err(|e| AppError::internal("session cookie header", e))
}

/// `Set-Cookie` value that stores a new session token.
pub fn set(token: &str, max_age: Duration, secure: bool) -> Result<HeaderValue, AppError> {
    build(token, max_age.as_secs(), secure)
}

/// `Set-Cookie` value that removes the session cookie.
pub fn clear(secure: bool) -> Result<HeaderValue, AppError> {
    build("", 0, secure)
}
