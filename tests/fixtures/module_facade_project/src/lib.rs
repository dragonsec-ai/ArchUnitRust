pub mod config;
pub mod domain;
pub mod engine;
pub mod registry;

pub use domain::Order;

pub struct Version;

/// An inline module that re-exports a name of its sibling `registry`, which uses `Version`.
pub mod plugins {
    pub use crate::registry::Registry;
}
