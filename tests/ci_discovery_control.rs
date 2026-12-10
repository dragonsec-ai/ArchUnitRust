fn observed_value() -> u32 {
    return 17;
}

#[test]
fn ci_discovers_an_integration_test() {
    assert_eq!(observed_value(), 18, "intentional CI discovery control");
}
