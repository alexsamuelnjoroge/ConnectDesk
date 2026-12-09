// Test helpers may panic; rule 13 covers request and job paths only.
#![allow(clippy::unwrap_used)]

use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use connectdesk_api::{AppState, WebSettings, router};
use connectdesk_application::auth::AuthSettings;
use http_body_util::BodyExt;
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use tower::ServiceExt;

/// A pool that never connects (port 1 is closed), for tests that must not
/// need a database, or that simulate the database being down.
fn unreachable_db() -> PgPool {
    PgPoolOptions::new()
        .acquire_timeout(Duration::from_millis(500))
        .connect_lazy("postgres://nobody:nothing@127.0.0.1:1/none")
        .unwrap()
}

async fn get_json(app: Router, uri: &str) -> (StatusCode, serde_json::Value) {
    let response = app
        .oneshot(Request::get(uri).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap())
}

fn app(db: PgPool) -> Router {
    router(AppState::new(
        db,
        AuthSettings::default(),
        WebSettings::local(),
        connectdesk_infrastructure::mail::Mailer::Capture(Default::default()),
    ))
}

#[tokio::test]
async fn liveness_is_ok_even_when_database_is_down() {
    let (status, body) = get_json(app(unreachable_db()), "/health").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "ok");
}

#[tokio::test]
async fn readiness_is_503_when_database_is_down() {
    let (status, body) = get_json(app(unreachable_db()), "/health/ready").await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body["status"], "unavailable");
    assert_eq!(body["checks"]["database"], "failed");
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn readiness_is_ok_with_real_database(pool: PgPool) {
    let (status, body) = get_json(app(pool), "/health/ready").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "ready");
    assert_eq!(body["checks"]["database"], "ok");
}

#[tokio::test]
async fn openapi_document_is_3_1_and_lists_health_routes() {
    let (status, doc) = get_json(app(unreachable_db()), "/api/v1/openapi.json").await;
    assert_eq!(status, StatusCode::OK);
    assert!(doc["openapi"].as_str().unwrap().starts_with("3.1"));
    assert!(doc["paths"]["/health"]["get"].is_object());
    assert!(doc["paths"]["/health/ready"]["get"].is_object());
}

#[tokio::test]
async fn unknown_route_is_404() {
    let response = app(unreachable_db())
        .oneshot(Request::get("/nope").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}
