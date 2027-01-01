// VIOLATION 9a: domain uses std::fs.
pub fn load_rates() -> String {
    std::fs::read_to_string("rates.txt").unwrap_or_default()
}
