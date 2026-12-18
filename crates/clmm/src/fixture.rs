//! Loads recorded account fixtures for tests.

use base64::Engine;

/// The bytes of a base64 account field in a fixture file under `crates/clmm/fixtures`.
pub fn account(json: &serde_json::Value, pointer: &str) -> Vec<u8> {
    let text = json
        .pointer(pointer)
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("fixture has no {pointer}"));
    base64::engine::general_purpose::STANDARD
        .decode(text)
        .expect("fixture base64")
}

/// Parses a fixture file by name.
pub fn load(name: &str) -> serde_json::Value {
    let path = format!("{}/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(&path).expect("fixture file"))
        .expect("fixture json")
}
