// VIOLATION 3: infra type reached through the crate-root `pub use` facade.
use crate::Database;

pub fn handler() -> Database {
    Database::default()
}
