//! ConnectDesk HTTP API: routes, OpenAPI document and middleware.

pub mod client_ip;
pub mod csrf;
pub mod error;
pub mod extract;
pub mod health;
pub mod pagination;
pub mod rate_limit;
pub mod routes;
pub mod session_cookie;

use axum::routing::{delete, get, patch, post};
use axum::{Json, Router, middleware};
use connectdesk_application::auth::{AuthService, AuthSettings};
use connectdesk_application::emails::AppLinks;
use connectdesk_infrastructure::mail::Mailer;
use rate_limit::{Policy, RateLimiter, RateLimits};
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
    /// Proxies whose `X-Forwarded-For` is believed (see [`client_ip`]).
    pub trusted_proxies: Vec<std::net::IpAddr>,
}

impl WebSettings {
    /// Local development: web app on http://localhost:3000.
    pub fn local() -> Self {
        Self {
            app_origin: "http://localhost:3000".into(),
            cookie_secure: false,
            trusted_proxies: vec![
                std::net::Ipv4Addr::LOCALHOST.into(),
                std::net::Ipv6Addr::LOCALHOST.into(),
            ],
        }
    }
}

/// Shared state handed to every handler.
#[derive(Clone)]
pub struct AppState {
    pub db: PgPool,
    pub auth: AuthService,
    pub web: WebSettings,
    pub limiter: RateLimiter,
}

impl AppState {
    pub fn new(db: PgPool, auth_settings: AuthSettings, web: WebSettings, mailer: Mailer) -> Self {
        let links = AppLinks::new(web.app_origin.clone());
        Self {
            auth: AuthService::new(db.clone(), auth_settings, mailer, links),
            db,
            web,
            limiter: RateLimiter::new(RateLimits::default()),
        }
    }

    /// Replaces the default per-IP rate limits.
    pub fn with_rate_limits(mut self, limits: RateLimits) -> Self {
        self.limiter = RateLimiter::new(limits);
        self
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
        routes::invitations::create_invitation,
        routes::invitations::list_invitations,
        routes::invitations::revoke_invitation,
        routes::invitations::preview_invitation,
        routes::invitations::accept_invitation,
        routes::members::list_members,
        routes::members::change_member_role,
        routes::members::deactivate_member,
        routes::members::reactivate_member,
        routes::audit::list_audit_events,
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
    let limited = |policy: Policy| {
        middleware::from_fn_with_state((state.limiter.clone(), policy), rate_limit::limit)
    };
    let api_v1 = Router::new()
        .route(
            "/auth/signup",
            post(routes::auth::signup).layer(limited(Policy::Signup)),
        )
        .route(
            "/auth/login",
            post(routes::auth::login).layer(limited(Policy::Login)),
        )
        .route("/auth/logout", post(routes::auth::logout))
        .route("/auth/me", get(routes::auth::me))
        .route(
            "/auth/verify-email",
            post(routes::account::verify_email).layer(limited(Policy::TokenRedeem)),
        )
        .route(
            "/auth/verify-email/resend",
            post(routes::account::resend_verification).layer(limited(Policy::EmailRequest)),
        )
        .route(
            "/auth/password-reset",
            post(routes::account::request_password_reset).layer(limited(Policy::EmailRequest)),
        )
        .route(
            "/auth/password-reset/confirm",
            post(routes::account::reset_password).layer(limited(Policy::TokenRedeem)),
        )
        .route("/session/workspace", post(routes::workspace::switch))
        .route("/workspace", get(routes::workspace::current))
        .route(
            "/invitations",
            post(routes::invitations::create_invitation)
                .layer(limited(Policy::Invite))
                .get(routes::invitations::list_invitations),
        )
        .route(
            "/invitations/{id}",
            delete(routes::invitations::revoke_invitation),
        )
        .route(
            "/invitations/preview",
            post(routes::invitations::preview_invitation).layer(limited(Policy::TokenRedeem)),
        )
        .route(
            "/invitations/accept",
            post(routes::invitations::accept_invitation).layer(limited(Policy::TokenRedeem)),
        )
        .route("/members", get(routes::members::list_members))
        .route("/members/{id}", patch(routes::members::change_member_role))
        .route(
            "/members/{id}/deactivate",
            post(routes::members::deactivate_member),
        )
        .route(
            "/members/{id}/reactivate",
            post(routes::members::reactivate_member),
        )
        .route("/audit-events", get(routes::audit::list_audit_events))
        .route("/openapi.json", get(openapi_json))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            csrf::require_same_origin,
        ));

    Router::new()
        .route("/health", get(health::health))
        .route("/health/ready", get(health::ready))
        .nest("/api/v1", api_v1)
        .layer(middleware::from_fn_with_state(
            std::sync::Arc::<[std::net::IpAddr]>::from(state.web.trusted_proxies.clone()),
            client_ip::record,
        ))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

async fn openapi_json() -> Json<utoipa::openapi::OpenApi> {
    Json(ApiDoc::openapi())
}
