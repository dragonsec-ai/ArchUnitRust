use super::*;

pub fn weight() -> u32 {
    SEED + super::eta::BASE
}

pub const BASE: u32 = 5;

pub fn report() -> String {
    format!("{} {}", super::theta::weight(), super::alpha::weight())
}

pub fn neighbours() -> Vec<u32> {
    vec![super::beta::weight(), super::gamma::weight(), super::delta::weight()]
}

pub fn check() {
    assert!(super::epsilon::weight() > 0);
}
