//! Use cases: input validation, permission checks and transactions.

pub mod account;
pub mod auth;
pub mod emails;
pub mod error;

pub use error::{AppError, AppResult};
