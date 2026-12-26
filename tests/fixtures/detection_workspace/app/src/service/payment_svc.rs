// VIOLATION 11a (naming): service files must be named *_service.rs.
use crate::domain::Order;

pub fn pay(order: &Order) -> bool {
    order.is_valid()
}
