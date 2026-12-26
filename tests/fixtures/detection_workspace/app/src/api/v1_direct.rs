// VIOLATION 1: direct `use` of infra from api.
use crate::infra::db::connect;

pub fn handler() -> bool {
    connect().is_open()
}
