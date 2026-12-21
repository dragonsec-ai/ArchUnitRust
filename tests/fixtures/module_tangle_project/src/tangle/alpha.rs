use super::*;

pub fn weight() -> u32 {
    SEED + super::beta::BASE
}

pub const BASE: u32 = 0;

pub fn report() -> String {
    format!("{} {}", super::gamma::weight(), super::delta::weight())
}

pub fn neighbours() -> Vec<u32> {
    vec![super::epsilon::weight(), super::zeta::weight(), super::eta::weight()]
}

pub fn check() {
    assert!(super::theta::weight() > 0);
}
