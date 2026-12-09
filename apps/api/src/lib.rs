//! ConnectDesk HTTP API: routes, OpenAPI document and middleware.

pub mod health;

use axum::{Json, Router, routing::get};
use sqlx::PgPool;
use tower_http::trace::TraceLayer;
use utoipa::OpenApi;

/// Shared state handed to every handler.
#[derive(Clone)]
pub struct AppState {
    pub db: PgPool,
}

/// The OpenAPI 3.1 document, generated from the handlers' annotations.
#[derive(OpenApi)]
#[openapi(
    info(
        title = "ConnectDesk API",
        description = "ConnectDesk business communications API",
        license(name = "Proprietary")
    ),
    paths(health::health, health::ready),
    tags((name = "ops", description = "Operational endpoints"))
)]
pub struct ApiDoc;

/// Builds the application router.
pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/health", get(health::health))
        .route("/health/ready", get(health::ready))
        .route("/api/v1/openapi.json", get(openapi_json))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

async fn openapi_json() -> Json<utoipa::openapi::OpenApi> {
    Json(ApiDoc::openapi())
}
