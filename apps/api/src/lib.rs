//! ConnectDesk HTTP API: routes, OpenAPI document and middleware.

pub mod csrf;
pub mod error;
pub mod extract;
pub mod health;
pub mod routes;
pub mod session_cookie;

use axum::routing::{delete, get, post};
use axum::{Json, Router, middleware};
use connectdesk_application::auth::{AuthService, AuthSettings};
use connectdesk_application::emails::AppLinks;
use connectdesk_infrastructure::mail::Mailer;
use sqlx::PgPool;
use tower_http::trace::TraceLayer;
use utoipa::OpenApi;

/// Settings that depend on where the web app is served.
#[derive(Debug, Clone)]
pub struct WebSettings {
    /// Origin allowed to make state-changing requests (CSRF check).
    pub app_origin: String,
    /// Whether the session cookie is marked `Secure`.
    pub cookie_secure: bool,
}

impl WebSettings {
    /// Local development: web app on http://localhost:3000.
    pub fn local() -> Self {
        Self {
            app_origin: "http://localhost:3000".into(),
            cookie_secure: false,
        }
    }
}

/// Shared state handed to every handler.
#[derive(Clone)]
pub struct AppState {
    pub db: PgPool,
    pub auth: AuthService,
    pub web: WebSettings,
}

impl AppState {
    pub fn new(db: PgPool, auth_settings: AuthSettings, web: WebSettings, mailer: Mailer) -> Self {
        let links = AppLinks::new(web.app_origin.clone());
        Self {
            auth: AuthService::new(db.clone(), auth_settings, mailer, links),
            db,
            web,
        }
    }
}

/// The OpenAPI 3.1 document, generated from the handlers' annotations.
#[derive(OpenApi)]
#[openapi(
    info(
        title = "ConnectDesk API",
        description = "ConnectDesk business communications API",
        license(name = "Proprietary")
    ),
    paths(
        health::health,
        health::ready,
        routes::auth::signup,
        routes::auth::login,
        routes::auth::logout,
        routes::auth::me,
        routes::account::verify_email,
        routes::account::resend_verification,
        routes::account::request_password_reset,
        routes::account::reset_password,
        routes::workspace::switch,
        routes::workspace::current,
        routes::invitations::create,
        routes::invitations::list,
        routes::invitations::revoke,
        routes::invitations::preview,
        routes::invitations::accept,
        routes::invitations::members,
    ),
    tags(
        (name = "ops", description = "Operational endpoints"),
        (name = "auth", description = "Accounts, login and sessions"),
        (name = "workspace", description = "The active workspace, its members and invitations")
    )
)]
pub struct ApiDoc;

/// Builds the application router.
pub fn router(state: AppState) -> Router {
    let api_v1 = Router::new()
        .route("/auth/signup", post(routes::auth::signup))
        .route("/auth/login", post(routes::auth::login))
        .route("/auth/logout", post(routes::auth::logout))
        .route("/auth/me", get(routes::auth::me))
        .route("/auth/verify-email", post(routes::account::verify_email))
        .route(
            "/auth/verify-email/resend",
            post(routes::account::resend_verification),
        )
        .route(
            "/auth/password-reset",
            post(routes::account::request_password_reset),
        )
        .route(
            "/auth/password-reset/confirm",
            post(routes::account::reset_password),
        )
        .route("/session/workspace", post(routes::workspace::switch))
        .route("/workspace", get(routes::workspace::current))
        .route(
            "/invitations",
            post(routes::invitations::create).get(routes::invitations::list),
        )
        .route("/invitations/{id}", delete(routes::invitations::revoke))
        .route("/invitations/preview", post(routes::invitations::preview))
        .route("/invitations/accept", post(routes::invitations::accept))
        .route("/members", get(routes::invitations::members))
        .route("/openapi.json", get(openapi_json))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            csrf::require_same_origin,
        ));

    Router::new()
        .route("/health", get(health::health))
        .route("/health/ready", get(health::ready))
        .nest("/api/v1", api_v1)
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

async fn openapi_json() -> Json<utoipa::openapi::OpenApi> {
    Json(ApiDoc::openapi())
}
