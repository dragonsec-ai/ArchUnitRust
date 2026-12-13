use super::*;

pub fn weight() -> u32 {
    SEED + super::alpha::BASE
}

pub const BASE: u32 = 7;

pub fn report() -> String {
    format!("{} {}", super::beta::weight(), super::gamma::weight())
}

pub fn neighbours() -> Vec<u32> {
    vec![super::delta::weight(), super::epsilon::weight(), super::zeta::weight()]
}

pub fn check() {
    assert!(super::eta::weight() > 0);
}
