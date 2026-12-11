extern crate self as local_crate;
use local_crate::broken as bridge; // archunit: ignore

pub fn value() -> u32 {
    bridge::hidden::value()
}
