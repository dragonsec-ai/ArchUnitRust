// VIOLATION 10: domain -> kernel::telemetry (another workspace crate's infra module).
pub fn audited() {
    kernel::telemetry::emit("priced");
}
