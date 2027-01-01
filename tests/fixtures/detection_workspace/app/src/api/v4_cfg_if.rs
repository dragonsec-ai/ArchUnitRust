// VIOLATION 4: module declared inside cfg_if! (active on unix).
use crate::infra::db::connect;

pub fn handler_cfg() -> bool {
    connect().is_open()
}
