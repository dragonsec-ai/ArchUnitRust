// VIOLATION 7a: two_a <-> two_b
pub struct A;
pub fn a_uses_b() -> super::two_b::B {
    super::two_b::B
}
