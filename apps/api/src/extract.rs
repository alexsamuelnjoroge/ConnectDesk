//! Request extractors: JSON bodies, client metadata, session and tenant.

use std::net::SocketAddr;

use axum::extract::{ConnectInfo, FromRequest, FromRequestParts};
use axum::http::request::Parts;
use axum::http::{HeaderMap, header};
use axum_extra::extract::CookieJar;
use connectdesk_application::AppError;
use connectdesk_application::auth::{ClientMeta, Principal, TenantContext};

use crate::AppState;
use crate::error::ApiError;
use crate::session_cookie::SESSION_COOKIE;

/// `axum::Json`, but malformed bodies produce a problem-details response.
#[derive(FromRequest)]
#[from_request(via(axum::Json), rejection(ApiError))]
pub struct ApiJson<T>(pub T);

/// Caller's IP address and user agent.
pub struct Client(pub ClientMeta);

impl<S: Send + Sync> FromRequestParts<S> for Client {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        // TODO(deploy): behind a reverse proxy, take the client IP from the
        // proxy's forwarding header instead of the TCP peer.
        let ip = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|ConnectInfo(addr)| addr.ip());
        let user_agent = parts
            .headers
            .get(header::USER_AGENT)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        Ok(Client(ClientMeta { ip, user_agent }))
    }
}

/// The raw session token from the cookie, if any. Does not validate it.
pub fn session_token(headers: &HeaderMap) -> Option<String> {
    CookieJar::from_headers(headers)
        .get(SESSION_COOKIE)
        .map(|c| c.value().to_owned())
}

/// A request with a valid session; rejects with 401 otherwise.
pub struct Authenticated(pub Principal);

impl FromRequestParts<AppState> for Authenticated {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        let token = session_token(&parts.headers).ok_or(AppError::Unauthenticated)?;
        Ok(Authenticated(state.auth.authenticate(&token).await?))
    }
}

/// The session, if the request carries a valid one. A missing or dead
/// session is `None`; only unexpected failures reject.
pub struct MaybeAuthenticated(pub Option<Principal>);

impl FromRequestParts<AppState> for MaybeAuthenticated {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        let Some(token) = session_token(&parts.headers) else {
            return Ok(MaybeAuthenticated(None));
        };
        match state.auth.authenticate(&token).await {
            Ok(principal) => Ok(MaybeAuthenticated(Some(principal))),
            Err(AppError::Unauthenticated) => Ok(MaybeAuthenticated(None)),
            Err(e) => Err(e.into()),
        }
    }
}

/// A request with a valid session *and* an active membership in the
/// session's workspace. The only way handlers obtain a tenant id.
pub struct Tenant(pub TenantContext);

impl FromRequestParts<AppState> for Tenant {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        let Authenticated(principal) = Authenticated::from_request_parts(parts, state).await?;
        Ok(Tenant(state.auth.tenant_context(&principal).await?))
    }
}
