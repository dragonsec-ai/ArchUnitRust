// CLEAN (C7): domain -> kernel::money and std::collections are allowed.
use kernel::money::Money;
use std::collections::HashMap;

pub fn price_with_tax(m: Money) -> Money {
    let mut rates: HashMap<&str, i64> = HashMap::new();
    rates.insert("default", 20);
    Money::new(m.cents + m.cents * rates["default"] / 100)
}
