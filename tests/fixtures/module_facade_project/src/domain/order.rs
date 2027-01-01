use super::DomainError;
use crate::Version;

pub struct Order(pub Version);

pub fn validate(_order: &Order) -> Result<(), DomainError> {
    Ok(())
}
