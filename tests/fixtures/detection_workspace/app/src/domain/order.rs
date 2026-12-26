// CLEAN (C4): child uses its parent's type; parent re-exports the child (not a cycle).
use super::DomainError;
use kernel::money::Money;

#[derive(Debug, Clone)]
pub struct Order {
    pub amount: Money,
}

impl Order {
    pub fn new(amount: Money) -> Self {
        Order { amount }
    }
    pub fn is_valid(&self) -> bool {
        self.amount.cents > 0
    }
    pub fn validate(&self) -> Result<(), DomainError> {
        if self.is_valid() { Ok(()) } else { Err(DomainError("empty".into())) }
    }
}
