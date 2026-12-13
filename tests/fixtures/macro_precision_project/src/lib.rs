#[macro_use]
mod macros;

pub mod a;
pub mod app;
pub mod backend;
pub mod db;
pub mod gen;
pub mod ident;
pub mod ui;
pub mod util;
pub mod yoke_impls;
pub mod zerovec;

pub fn root() -> u32 {
    outer!()
}
