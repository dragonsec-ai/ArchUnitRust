// A stand-in for the macro of the `cfg_if` crate.
macro_rules! cfg_if {
    (if #[cfg($meta:meta)] { $($item:item)* }) => {
        $( #[cfg($meta)] $item )*
    };
}

pub mod api;
pub mod domain;
pub mod fixtures;
pub mod infra;
pub mod service;
