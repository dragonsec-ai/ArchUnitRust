#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Money {
    pub cents: i64,
}
impl Money {
    pub fn new(cents: i64) -> Self {
        Money { cents }
    }
}
