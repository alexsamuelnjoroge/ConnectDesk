//! I/O adapters: PostgreSQL access and security primitives
//! (later also storage, outbox and job queue).

pub mod audit;
pub mod db;
pub mod identity;
pub mod invitations;
pub mod mail;
pub mod security;
