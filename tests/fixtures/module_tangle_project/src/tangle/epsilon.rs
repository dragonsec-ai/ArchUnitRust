use super::*;

pub fn weight() -> u32 {
    SEED + super::zeta::BASE
}

pub const BASE: u32 = 4;

pub fn report() -> String {
    format!("{} {}", super::eta::weight(), super::theta::weight())
}

pub fn neighbours() -> Vec<u32> {
    vec![super::alpha::weight(), super::beta::weight(), super::gamma::weight()]
}

pub fn check() {
    assert!(super::delta::weight() > 0);
}
