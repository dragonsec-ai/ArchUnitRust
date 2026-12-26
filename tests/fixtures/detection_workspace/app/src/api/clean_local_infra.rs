// CLEAN: a module-local `infra` helper, not crate::infra.
mod infra {
    pub fn connect() -> u8 {
        1
    }
}

use self::infra::connect;

pub fn ping() -> u8 {
    connect()
}
