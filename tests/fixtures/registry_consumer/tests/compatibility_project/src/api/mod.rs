pub struct Handler;

impl Handler {
    pub fn status(&self) -> u32 {
        crate::persistence::schema()
    }
}
