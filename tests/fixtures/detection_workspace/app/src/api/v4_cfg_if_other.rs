// Non-unix twin of v4 (inactive on this machine); also a violation.
use crate::infra::db::connect;

pub fn handler_cfg() -> bool {
    connect().is_open()
}
