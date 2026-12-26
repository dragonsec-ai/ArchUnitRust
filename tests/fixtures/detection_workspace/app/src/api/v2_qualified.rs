// VIOLATION 2: fully qualified call, no `use`.
pub fn handler() -> bool {
    crate::infra::db::connect().is_open()
}
