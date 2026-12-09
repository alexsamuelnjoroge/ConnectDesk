//! Errors returned by use cases. The API layer maps each variant to an
//! HTTP status and a problem-details body.

use connectdesk_domain::validation::FieldError;

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    /// Input failed validation; lists every failing field.
    #[error("validation failed")]
    Validation(Vec<FieldError>),

    /// Login failed. Deliberately says nothing about which part was wrong
    /// or whether the account exists or is locked.
    #[error("invalid credentials")]
    InvalidCredentials,

    /// No valid session.
    #[error("not authenticated")]
    Unauthenticated,

    /// Authenticated, but the session has no workspace selected.
    #[error("no active workspace")]
    NoActiveWorkspace,

    /// Authenticated, but not allowed to do this; `code` is machine-readable.
    #[error("forbidden: {code}")]
    Forbidden { code: &'static str, message: String },

    /// The resource does not exist *or* belongs to another tenant.
    /// The two cases are indistinguishable on purpose.
    #[error("not found")]
    NotFound,

    /// The request conflicts with existing state; `code` is machine-readable.
    #[error("conflict: {code}")]
    Conflict { code: &'static str, message: String },

    /// An emailed link's token is unknown, expired or already used. The
    /// cases are indistinguishable on purpose.
    #[error("invalid or expired token")]
    InvalidToken,

    /// Too many requests; try again after `retry_after`.
    #[error("rate limited")]
    RateLimited { retry_after: std::time::Duration },

    /// Unexpected failure. Details are logged, never shown to clients.
    #[error("internal error: {0}")]
    Internal(String),
}

impl AppError {
    pub fn internal(context: &str, err: impl std::fmt::Display) -> Self {
        AppError::Internal(format!("{context}: {err}"))
    }
}

impl From<sqlx::Error> for AppError {
    fn from(err: sqlx::Error) -> Self {
        AppError::internal("database", err)
    }
}

impl From<Vec<FieldError>> for AppError {
    fn from(errors: Vec<FieldError>) -> Self {
        AppError::Validation(errors)
    }
}

pub type AppResult<T> = Result<T, AppError>;
