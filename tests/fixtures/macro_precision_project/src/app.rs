macro_rules! cfg_if_like {
    ($($item:item)*) => {
        $($item)*
    };
}

cfg_if_like! {
    use crate::backend::{db::Pool};
    use crate::backend::db;
}

pub fn pool() -> Pool {
    db::Pool
}
