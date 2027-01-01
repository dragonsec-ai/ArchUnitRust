// CLEAN (6): production code only uses domain; the infra import lives in #[cfg(test)] code.
use crate::domain::Order;
use kernel::money::Money;

pub fn total(cents: i64) -> i64 {
    Order::new(Money::new(cents)).amount.cents
}

#[cfg(test)]
mod tests {
    use crate::infra::db::connect;

    #[test]
    fn works_against_a_real_connection() {
        assert!(connect().is_open());
        assert_eq!(super::total(5), 5);
    }
}
