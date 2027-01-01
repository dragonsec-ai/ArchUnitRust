use crate::infra::Database;

pub fn store() -> Database {
    Database::connect()
}
