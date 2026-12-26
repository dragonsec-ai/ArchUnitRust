// VIOLATION 7b: four_w -> four_x -> four_y -> four_z -> four_w
use super::four_y::Y;
pub struct X;
pub fn next() -> Option<Y> {
    None
}
