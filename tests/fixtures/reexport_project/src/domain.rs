mod new;

pub struct Order;

impl Order {
    pub fn new() -> Self {
        new::audit();
        Order
    }
}
