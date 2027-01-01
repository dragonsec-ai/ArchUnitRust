// VIOLATION 14: relative path through super::super.
use super::super::infra::db::connect;

pub fn handler() -> bool {
    connect().is_open()
}
