use super::*;

pub fn weight() -> u32 {
    SEED + super::gamma::BASE
}

pub const BASE: u32 = 1;

pub fn report() -> String {
    format!("{} {}", super::delta::weight(), super::epsilon::weight())
}

pub fn neighbours() -> Vec<u32> {
    vec![super::zeta::weight(), super::eta::weight(), super::theta::weight()]
}

pub fn check() {
    assert!(super::alpha::weight() > 0);
}
