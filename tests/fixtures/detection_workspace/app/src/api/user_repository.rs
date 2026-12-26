// VIOLATION 11b (location): a *Repository type outside infra.
pub struct UserRepository;

impl UserRepository {
    pub fn find(&self, id: u32) -> Option<u32> {
        Some(id)
    }
}
