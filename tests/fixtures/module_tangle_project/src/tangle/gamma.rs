use super::*;

pub fn weight() -> u32 {
    SEED + super::delta::BASE
}

pub const BASE: u32 = 2;

pub fn report() -> String {
    format!("{} {}", super::epsilon::weight(), super::zeta::weight())
}

pub fn neighbours() -> Vec<u32> {
    vec![super::eta::weight(), super::theta::weight(), super::alpha::weight()]
}

pub fn check() {
    assert!(super::beta::weight() > 0);
}
