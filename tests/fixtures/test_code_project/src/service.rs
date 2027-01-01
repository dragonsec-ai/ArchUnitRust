use crate::domain::Order;

pub struct Service;

impl Service {
    pub fn place(order: Order) -> Order {
        order
    }

    #[cfg(test)]
    fn fake() {
        crate::infra::connect();
    }
}

#[test]
fn standalone() {
    crate::infra::connect();
}

#[cfg(test)]
mod tests {
    use crate::infra::connect;

    #[test]
    fn places() {
        connect();
    }
}

#[cfg(all(test, not(miri)))]
mod more_tests;

cfg_if! {
    if #[cfg(test)] {
        mod branch_tests;
    }
}

#[cfg(test)]
cfg_if! {
    if #[cfg(unix)] {
        mod unix_tests;
    }
}
