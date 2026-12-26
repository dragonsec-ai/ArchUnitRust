use std::collections::HashMap;
use std::fs;

pub fn load_rates() -> String {
    std::fs::read_to_string("rates.txt").unwrap_or_default()
}

pub fn load_more() -> String {
    fs::read_to_string("more.txt").unwrap_or_default()
}

pub fn index() -> HashMap<String, u32> {
    HashMap::new()
}
