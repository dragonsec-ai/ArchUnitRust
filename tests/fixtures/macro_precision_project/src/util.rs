pub fn helper() {}

pub fn record(event: &str) -> usize {
    event.len()
}

pub fn checked() {
    assert_eq!(crate::gen::value(), 1);
}
