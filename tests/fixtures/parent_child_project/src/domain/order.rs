use super::DomainError;

pub struct Order;

pub fn validate(_order: &Order) -> Result<(), DomainError> {
    Ok(())
}
