// VIOLATION 17: module alias.
use crate::infra as backend;

pub fn handler() -> bool {
    backend::db::connect().is_open()
}
