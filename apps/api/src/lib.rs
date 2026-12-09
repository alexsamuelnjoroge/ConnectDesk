//! ConnectDesk HTTP API: routes, OpenAPI document and middleware.

pub mod health;

use axum::{Json, Router, routing::get};
use tower_http::trace::TraceLayer;
use utoipa::OpenApi;

/// The OpenAPI 3.1 document, generated from the handlers' annotations.
#[derive(OpenApi)]
#[openapi(
    info(title = "ConnectDesk API", description = "ConnectDesk business communications API"),
    paths(health::health),
    tags((name = "ops", description = "Operational endpoints"))
)]
pub struct ApiDoc;

/// Builds the application router.
pub fn router() -> Router {
    Router::new()
        .route("/health", get(health::health))
        .route("/api/v1/openapi.json", get(openapi_json))
        .layer(TraceLayer::new_for_http())
}

async fn openapi_json() -> Json<utoipa::openapi::OpenApi> {
    Json(ApiDoc::openapi())
}
