// CLEAN (C6): infra -> domain is allowed.
use crate::domain::Order;

#[derive(Default, Debug)]
pub struct Database;

pub struct Connection {
    open: bool,
}

impl Connection {
    pub fn is_open(&self) -> bool {
        self.open
    }
}

pub fn connect() -> Connection {
    Connection { open: true }
}

pub fn store(_order: &Order) {}
