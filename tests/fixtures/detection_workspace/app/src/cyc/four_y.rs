// VIOLATION 7b: four_w -> four_x -> four_y -> four_z -> four_w
use super::four_z::Z;
pub struct Y;
pub fn next() -> Option<Z> {
    None
}
