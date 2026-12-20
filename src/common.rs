use crate::model::Mapping;
use serde_json::Value;
use std::fs;
use std::path::Path;

pub(crate) fn finish(errors: Vec<String>) -> Result<(), String> {
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}

pub(crate) fn nonempty_string<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
}

pub(crate) fn parse_mapping_value(mapping: &Value) -> Result<Mapping, String> {
    serde_json::from_value(mapping.clone())
        .map_err(|error| format!("mapping JSON does not match the expected shape: {error}"))
}

pub(crate) fn read_named_file(base_dir: &Path, relative_path: &str) -> Result<String, String> {
    fs::read_to_string(base_dir.join(relative_path))
        .map_err(|error| format!("cannot read {relative_path}: {error}"))
}

pub(crate) fn numeric_equal(left: f64, right: f64) -> bool {
    let scale = left.abs().max(right.abs()).max(f64::MIN_POSITIVE);
    (left - right).abs() <= crate::RELATIVE_TOLERANCE * scale
}
