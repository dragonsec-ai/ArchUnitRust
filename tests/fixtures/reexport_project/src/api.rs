use crate::Database;
use crate::domain::Order;

pub fn handle() -> crate::Map<String, String> {
    Database::connect();
    Order::new();
    crate::Map::new()
}
