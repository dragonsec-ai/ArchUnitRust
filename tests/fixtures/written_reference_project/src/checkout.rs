pub fn total() -> u32 {
    42
}

pub fn pay() -> u32 {
    crate::billing::charge(total())
}
