extern crate self as local_crate;

// Reverse the declarations to exercise Rust's order-independent bindings.
use facade as routed_api; // archunit: ignore
use local_crate::api as facade; // archunit: ignore

pub fn model() -> routed_api::Model {
    routed_api::Model
}
