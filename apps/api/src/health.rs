//! Health endpoints.
//!
//! - `/health` (liveness): the process is up. Never touches dependencies, so
//!   a database outage does not get the API restarted in a loop.
//! - `/health/ready` (readiness): the API can serve real traffic, which
//!   requires PostgreSQL to answer.

use std::time::Duration;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Serialize;
use utoipa::ToSchema;

use crate::AppState;

/// Upper bound for the readiness database check.
const READY_DB_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug, Serialize, ToSchema)]
pub struct HealthResponse {
    /// Always `"ok"` when the process is serving requests.
    pub status: &'static str,
    /// API build version.
    pub version: &'static str,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ReadinessResponse {
    /// `"ready"` or `"unavailable"`.
    pub status: &'static str,
    /// Result of each dependency check.
    pub checks: ReadinessChecks,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ReadinessChecks {
    /// `"ok"` or `"failed"`. Error details go to the logs, not the response.
    pub database: &'static str,
}

/// Reports that the API process is alive.
#[utoipa::path(
    get,
    path = "/health",
    tag = "ops",
    responses((status = 200, description = "The API is alive", body = HealthResponse))
)]
pub async fn health() -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok",
        version: env!("CARGO_PKG_VERSION"),
    })
}

/// Reports whether the API can serve traffic (PostgreSQL reachable).
#[utoipa::path(
    get,
    path = "/health/ready",
    tag = "ops",
    responses(
        (status = 200, description = "Ready to serve traffic", body = ReadinessResponse),
        (status = 503, description = "A dependency is unavailable", body = ReadinessResponse)
    )
)]
pub async fn ready(State(state): State<AppState>) -> (StatusCode, Json<ReadinessResponse>) {
    let db_ok = match tokio::time::timeout(
        READY_DB_TIMEOUT,
        connectdesk_infrastructure::db::ping(&state.db),
    )
    .await
    {
        Ok(Ok(())) => true,
        Ok(Err(e)) => {
            tracing::warn!(error = %e, "readiness: database check failed");
            false
        }
        Err(_) => {
            tracing::warn!("readiness: database check timed out");
            false
        }
    };

    let (code, status, database) = if db_ok {
        (StatusCode::OK, "ready", "ok")
    } else {
        (StatusCode::SERVICE_UNAVAILABLE, "unavailable", "failed")
    };
    (
        code,
        Json(ReadinessResponse {
            status,
            checks: ReadinessChecks { database },
        }),
    )
}
