// CLEAN: crate::infra::db is only mentioned in a doc comment and a string.

/// Unlike `crate::infra::db::connect`, this handler never touches storage.
pub fn describe() -> &'static str {
    "crate::infra::db::connect is not called here"
}
