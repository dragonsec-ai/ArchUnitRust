// VIOLATION 5: domain -> storage, where storage is a Rust-2018 module (storage.rs + storage/).
use crate::storage::SqlStore;

pub fn save() -> bool {
    SqlStore::open().is_ok()
}
