#![allow(dead_code)]

use engraphia::read_json_value;
use serde_json::Value;
use std::fs;
use std::path::PathBuf;

pub fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

pub fn manifest_value() -> Value {
    read_json_value(&root().join("samples/manifest.json")).expect("manifest JSON should parse")
}

pub fn mapping_value() -> Value {
    read_json_value(&root().join("samples/mapping.json")).expect("mapping JSON should parse")
}

pub fn sample_text(relative_path: &str) -> String {
    fs::read_to_string(root().join(relative_path))
        .unwrap_or_else(|error| panic!("cannot read {relative_path}: {error}"))
}

pub fn check_error(result: Result<(), String>) -> String {
    match result {
        Ok(()) => panic!("check unexpectedly succeeded"),
        Err(error) => error,
    }
}
