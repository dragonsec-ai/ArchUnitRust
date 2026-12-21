use super::*;

pub fn weight() -> u32 {
    SEED + super::epsilon::BASE
}

pub const BASE: u32 = 3;

pub fn report() -> String {
    format!("{} {}", super::zeta::weight(), super::eta::weight())
}

pub fn neighbours() -> Vec<u32> {
    vec![super::theta::weight(), super::alpha::weight(), super::beta::weight()]
}

pub fn check() {
    assert!(super::gamma::weight() > 0);
}
