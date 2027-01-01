// No `mod` declaration and no macro declares this file, so rustc never compiles it.
use crate::db::connect;

pub fn legacy() {
    connect();
}
