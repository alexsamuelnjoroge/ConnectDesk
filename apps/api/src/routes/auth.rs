//! `/api/v1/auth/*`: sign-up, login, logout and the current user.

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::IntoResponse;
use connectdesk_application::auth::{IssuedSession, LoginInput, Me, SignupInput};
use serde::Deserialize;
use utoipa::ToSchema;

use super::{Data, MeDto};
use crate::AppState;
use crate::error::{ApiResult, Problem};
use crate::extract::{ApiJson, Authenticated, Client, session_token};
use crate::session_cookie;

#[derive(Deserialize, ToSchema)]
pub struct SignupRequest {
    #[schema(example = "Wanjiru Kamau")]
    pub display_name: String,
    #[schema(example = "wanjiru@duka.co.ke")]
    pub email: String,
    /// 12 to 128 characters.
    pub password: String,
    #[schema(example = "Duka Ltd")]
    pub workspace_name: String,
}

#[derive(Deserialize, ToSchema)]
pub struct LoginRequest {
    pub email: String,
    pub password: String,
}

/// Session cookie plus the `Me` body.
pub(crate) fn logged_in(
    state: &AppState,
    status: StatusCode,
    session: IssuedSession,
    me: Me,
) -> ApiResult<impl IntoResponse + use<>> {
    let cookie = session_cookie::set(&session.token, session.max_age, state.web.cookie_secure)?;
    let mut headers = HeaderMap::new();
    headers.insert(header::SET_COOKIE, cookie);
    Ok((status, headers, axum::Json(Data::new(MeDto::from(me)))))
}

/// Ends the session the request carries, if any (used before logging in
/// again, so an old session cookie never lingers).
pub(crate) async fn end_existing_session(state: &AppState, headers: &HeaderMap) {
    if let Some(token) = session_token(headers)
        && let Err(e) = state.auth.logout(&token).await
    {
        tracing::warn!(error = %e, "failed to end previous session");
    }
}

/// Create an account and a workspace, and log in.
#[utoipa::path(
    post,
    path = "/api/v1/auth/signup",
    tag = "auth",
    request_body = SignupRequest,
    responses(
        (status = 201, description = "Account and workspace created; session cookie set", body = Data<MeDto>),
        (status = 409, description = "Email already registered (`email_taken`)", body = Problem),
        (status = 422, description = "Invalid fields (`validation_failed`)", body = Problem),
    )
)]
pub async fn signup(
    State(state): State<AppState>,
    headers: HeaderMap,
    Client(client): Client,
    ApiJson(body): ApiJson<SignupRequest>,
) -> ApiResult<impl IntoResponse> {
    end_existing_session(&state, &headers).await;
    let (session, me) = state
        .auth
        .signup(
            SignupInput {
                display_name: body.display_name,
                email: body.email,
                password: body.password,
                workspace_name: body.workspace_name,
            },
            client,
        )
        .await?;
    logged_in(&state, StatusCode::CREATED, session, me)
}

/// Log in with email and password.
#[utoipa::path(
    post,
    path = "/api/v1/auth/login",
    tag = "auth",
    request_body = LoginRequest,
    responses(
        (status = 200, description = "Logged in; session cookie set", body = Data<MeDto>),
        (status = 401, description = "Wrong email or password, or too many attempts (`invalid_credentials`)", body = Problem),
    )
)]
pub async fn login(
    State(state): State<AppState>,
    headers: HeaderMap,
    Client(client): Client,
    ApiJson(body): ApiJson<LoginRequest>,
) -> ApiResult<impl IntoResponse> {
    end_existing_session(&state, &headers).await;
    let (session, me) = state
        .auth
        .login(
            LoginInput {
                email: body.email,
                password: body.password,
            },
            client,
        )
        .await?;
    logged_in(&state, StatusCode::OK, session, me)
}

/// Log out: ends the session and clears the cookie. Always succeeds.
#[utoipa::path(
    post,
    path = "/api/v1/auth/logout",
    tag = "auth",
    responses((status = 204, description = "Logged out"))
)]
pub async fn logout(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    end_existing_session(&state, &headers).await;
    let mut response_headers = HeaderMap::new();
    response_headers.insert(
        header::SET_COOKIE,
        session_cookie::clear(state.web.cookie_secure)?,
    );
    Ok((StatusCode::NO_CONTENT, response_headers))
}

/// The signed-in user and their workspaces.
#[utoipa::path(
    get,
    path = "/api/v1/auth/me",
    tag = "auth",
    responses(
        (status = 200, description = "Current user", body = Data<MeDto>),
        (status = 401, description = "Not logged in (`unauthenticated`)", body = Problem),
    )
)]
pub async fn me(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> ApiResult<axum::Json<Data<MeDto>>> {
    let me = state.auth.me(&principal).await?;
    Ok(axum::Json(Data::new(me.into())))
}
