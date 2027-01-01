// A stand-in for the macro of the `cfg_if` crate.
macro_rules! cfg_if {
    (if #[cfg($meta:meta)] { $($item:item)* }) => {
        $( #[cfg($meta)] $item )*
    };
}

// A macro whose transcriber declares a module, as serde's `crate_root!` does, makes this crate
// read a file that no `mod` declaration reaches as the module its location names.
#[allow(unused_macros)]
macro_rules! declare_module {
    ($name:ident) => {
        pub mod $name;
    };
}

pub mod api;
pub mod domain;
pub mod fixtures;
pub mod infra;
pub mod service;
