//! HTTP error responses as RFC 9457 problem details
//! (`application/problem+json`).

use axum::Json;
use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use connectdesk_application::AppError;
use connectdesk_domain::validation::FieldError;
use serde::Serialize;
use utoipa::ToSchema;

/// Problem details body. `code` is a stable, machine-readable identifier;
/// `title` and `detail` are for humans and may change.
#[derive(Debug, Serialize, ToSchema)]
pub struct Problem {
    /// Always `about:blank`; use `code` to tell problems apart.
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub title: &'static str,
    pub status: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// e.g. `validation_failed`, `invalid_credentials`, `email_taken`.
    pub code: &'static str,
    /// Per-field messages, present for `validation_failed`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<ProblemField>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ProblemField {
    pub field: String,
    pub message: String,
}

#[derive(Debug)]
pub enum ApiError {
    App(AppError),
    /// Request body was not valid JSON for the endpoint.
    BadBody(String),
    /// The query string was not valid for the endpoint.
    BadQuery(String),
    /// State-changing request from a different origin (CSRF protection).
    ForeignOrigin,
}

impl From<AppError> for ApiError {
    fn from(err: AppError) -> Self {
        ApiError::App(err)
    }
}

impl From<QueryRejection> for ApiError {
    fn from(rejection: QueryRejection) -> Self {
        ApiError::BadQuery(rejection.body_text())
    }
}

impl From<JsonRejection> for ApiError {
    fn from(rejection: JsonRejection) -> Self {
        ApiError::BadBody(rejection.body_text())
    }
}

fn problem(status: StatusCode, code: &'static str, title: &'static str) -> Problem {
    Problem {
        kind: "about:blank",
        title,
        status: status.as_u16(),
        detail: None,
        code,
        errors: Vec::new(),
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let retry_after = match &self {
            ApiError::App(AppError::RateLimited { retry_after }) => Some(*retry_after),
            _ => None,
        };
        let body = match self {
            ApiError::App(AppError::Validation(errors)) => Problem {
                errors: errors
                    .into_iter()
                    .map(|FieldError { field, message }| ProblemField {
                        field: field.to_owned(),
                        message,
                    })
                    .collect(),
                ..problem(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "validation_failed",
                    "Some fields are invalid.",
                )
            },
            ApiError::App(AppError::InvalidCredentials) => problem(
                StatusCode::UNAUTHORIZED,
                "invalid_credentials",
                "Invalid email or password.",
            ),
            ApiError::App(AppError::Unauthenticated) => problem(
                StatusCode::UNAUTHORIZED,
                "unauthenticated",
                "You need to log in.",
            ),
            ApiError::App(AppError::NoActiveWorkspace) => problem(
                StatusCode::FORBIDDEN,
                "no_active_workspace",
                "Choose a workspace first.",
            ),
            ApiError::App(AppError::Forbidden { code, message }) => Problem {
                detail: Some(message),
                ..problem(StatusCode::FORBIDDEN, code, "Not allowed.")
            },
            ApiError::App(AppError::NotFound) => {
                problem(StatusCode::NOT_FOUND, "not_found", "Not found.")
            }
            ApiError::App(AppError::Conflict { code, message }) => Problem {
                detail: Some(message),
                ..problem(StatusCode::CONFLICT, code, "Conflict.")
            },
            ApiError::App(AppError::InvalidToken) => problem(
                StatusCode::BAD_REQUEST,
                "invalid_token",
                "This link is invalid or has expired.",
            ),
            ApiError::App(AppError::RateLimited { .. }) => problem(
                StatusCode::TOO_MANY_REQUESTS,
                "rate_limited",
                "Too many requests. Try again shortly.",
            ),
            ApiError::App(AppError::Internal(details)) => {
                tracing::error!(error = %details, "internal error");
                problem(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal_error",
                    "Something went wrong on our side.",
                )
            }
            ApiError::BadBody(details) => Problem {
                detail: Some(details),
                ..problem(
                    StatusCode::BAD_REQUEST,
                    "invalid_body",
                    "The request body is not valid.",
                )
            },
            ApiError::BadQuery(details) => Problem {
                detail: Some(details),
                ..problem(
                    StatusCode::BAD_REQUEST,
                    "invalid_query",
                    "The query parameters are not valid.",
                )
            },
            ApiError::ForeignOrigin => problem(
                StatusCode::FORBIDDEN,
                "foreign_origin",
                "Request origin is not allowed.",
            ),
        };

        let status = StatusCode::from_u16(body.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        let mut response = (status, Json(body)).into_response();
        response.headers_mut().insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/problem+json"),
        );
        if let Some(wait) = retry_after {
            // Whole seconds, rounded up, at least 1.
            let secs = wait.as_secs() + u64::from(wait.subsec_nanos() > 0);
            response
                .headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from(secs.max(1)));
        }
        response
    }
}

pub type ApiResult<T> = Result<T, ApiError>;
