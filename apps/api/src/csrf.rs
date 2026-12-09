//! CSRF protection (ADR-0001 decision 6): on top of `SameSite=Lax`, every
//! state-changing request must carry an `Origin` header equal to the web
//! app's origin. Applied to `/api/v1` only; provider webhooks will live
//! elsewhere and are verified by signature instead.

use axum::extract::{Request, State};
use axum::http::{Method, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use crate::AppState;
use crate::error::ApiError;

pub async fn require_same_origin(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    let safe = matches!(
        *request.method(),
        Method::GET | Method::HEAD | Method::OPTIONS
    );
    if !safe {
        let origin = request
            .headers()
            .get(header::ORIGIN)
            .and_then(|v| v.to_str().ok());
        if origin != Some(state.web.app_origin.as_str()) {
            tracing::warn!(?origin, method = %request.method(), "rejected cross-origin request");
            return ApiError::ForeignOrigin.into_response();
        }
    }
    next.run(request).await
}
