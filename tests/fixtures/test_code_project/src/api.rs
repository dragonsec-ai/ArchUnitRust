// Code under `any(test, ..)` also compiles without `test`, so it is production code.
#[cfg(any(test, feature = "testing"))]
pub fn hook() {
    crate::infra::connect();
}
