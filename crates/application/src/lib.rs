//! Use cases: input validation, permission checks and transactions.

pub mod account;
pub mod audit;
pub mod auth;
pub mod emails;
pub mod error;
pub mod invitations;

pub use error::{AppError, AppResult};
