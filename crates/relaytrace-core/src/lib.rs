//! Core storage, models, and error types for `relaytrace`.

#![forbid(unsafe_code)]

pub mod db;
pub mod error;
pub mod models;

pub use db::Database;
pub use error::CoreError;
pub use models::*;
