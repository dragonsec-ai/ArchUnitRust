use super::*;

pub fn weight() -> u32 {
    SEED + super::theta::BASE
}

pub const BASE: u32 = 6;

pub fn report() -> String {
    format!("{} {}", super::alpha::weight(), super::beta::weight())
}

pub fn neighbours() -> Vec<u32> {
    vec![super::gamma::weight(), super::delta::weight(), super::epsilon::weight()]
}

pub fn check() {
    assert!(super::zeta::weight() > 0);
}
