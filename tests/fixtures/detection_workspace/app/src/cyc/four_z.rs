// VIOLATION 7b: four_w -> four_x -> four_y -> four_z -> four_w
use super::four_w::W;
pub struct Z;
pub fn next() -> Option<W> {
    None
}
