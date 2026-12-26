// CLEAN: service -> domain is allowed.
use crate::domain::Order;
use kernel::money::Money;

pub fn place_order(cents: i64) -> bool {
    Order::new(Money::new(cents)).is_valid()
}
