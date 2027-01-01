// VIOLATION 9b: domain uses an HTTP client crate.
use reqwest::Client;

pub fn client() -> Client {
    Client::new()
}
