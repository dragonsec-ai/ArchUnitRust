// VIOLATION 7b: four_w -> four_x -> four_y -> four_z -> four_w
use super::four_x::X;
pub struct W;
pub fn next() -> Option<X> {
    None
}
