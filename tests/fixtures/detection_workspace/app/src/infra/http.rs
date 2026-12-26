// CLEAN: infra may use reqwest and kernel telemetry.
pub fn client() -> reqwest::Client {
    kernel::telemetry::emit("client");
    reqwest::Client::new()
}
