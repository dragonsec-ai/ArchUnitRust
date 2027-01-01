pub struct SqlStore;

impl SqlStore {
    pub fn open() -> Result<Self, String> {
        Ok(SqlStore)
    }
}
