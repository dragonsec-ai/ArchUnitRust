//! Layered sample app: api -> service -> domain; infra and storage implement domain ports.
pub mod api;
pub mod cyc;
pub mod domain;
pub mod features;
pub mod infra;
pub mod service;
pub mod storage;

// Composition-root facade: re-exports an infra type (legitimate here; misused by api::v3_facade).
pub use crate::infra::db::Database;
