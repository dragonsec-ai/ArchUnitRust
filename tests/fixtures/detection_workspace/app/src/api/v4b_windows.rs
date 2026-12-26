// VIOLATION 4b: plain #[cfg(windows)] module (inactive on macOS/Linux).
use crate::infra::db::connect;

pub fn handler_win() -> bool {
    connect().is_open()
}
