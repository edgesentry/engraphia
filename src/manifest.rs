use crate::common::{finish, nonempty_string};
use crate::io::{read_json_value, sha256_file};
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

fn manifest_files(manifest: &Value) -> Result<&[Value], String> {
    manifest
        .get("files")
        .and_then(Value::as_array)
        .map(|files| files.as_slice())
        .ok_or_else(|| "manifest has no files array".to_string())
}

pub fn validate_manifest_file_presence(manifest: &Value, base_dir: &Path) -> Result<(), String> {
    let files = manifest_files(manifest)?;
    let mut errors = Vec::new();
    for (index, entry) in files.iter().enumerate() {
        match nonempty_string(entry, "path") {
            Some(relative_path) if base_dir.join(relative_path).is_file() => {}
            Some(relative_path) => errors.push(format!(
                "manifest files[{index}] path {relative_path} does not exist"
            )),
            None => errors.push(format!("manifest files[{index}] has no non-empty path")),
        }
    }
    finish(errors)
}

pub fn validate_manifest_sha256(manifest: &Value, base_dir: &Path) -> Result<(), String> {
    let files = manifest_files(manifest)?;
    let mut errors = Vec::new();
    for (index, entry) in files.iter().enumerate() {
        let Some(relative_path) = nonempty_string(entry, "path") else {
            errors.push(format!("manifest files[{index}] has no non-empty path"));
            continue;
        };
        let Some(expected) = nonempty_string(entry, "sha256") else {
            errors.push(format!(
                "manifest entry {relative_path} has no non-empty sha256"
            ));
            continue;
        };
        match sha256_file(&base_dir.join(relative_path)) {
            Ok(actual) if actual == expected => {}
            Ok(actual) => errors.push(format!(
                "sha256 mismatch for {relative_path}: manifest has {expected}, file has {actual}"
            )),
            Err(error) => errors.push(format!("cannot hash {relative_path}: {error}")),
        }
    }
    finish(errors)
}

pub fn validate_manifest_metadata(manifest: &Value, base_dir: &Path) -> Result<(), String> {
    let files = manifest_files(manifest)?;
    let mut errors = Vec::new();
    if nonempty_string(manifest, "license") != Some("Apache-2.0") {
        errors.push("manifest license is not Apache-2.0".to_string());
    }
    let mapping_file = nonempty_string(manifest, "mapping_file");
    if mapping_file != Some("samples/mapping.json") {
        errors.push("manifest mapping_file is not samples/mapping.json".to_string());
    }
    for (index, entry) in files.iter().enumerate() {
        let label = nonempty_string(entry, "path")
            .map(str::to_string)
            .unwrap_or_else(|| format!("files[{index}]"));
        let is_public =
            nonempty_string(entry, "path").is_some_and(|path| path.starts_with("samples/public/"));
        let source = nonempty_string(entry, "source");
        let source_ok = matches!(
            source,
            Some("self-made") | Some("self-generated") | Some("priora-snapshot-excerpt")
        ) || (is_public && source.is_some_and(|s| s.starts_with("https://")));
        if !source_ok {
            errors.push(format!(
                "manifest entry {label} has missing or invalid source"
            ));
        }
        let license = nonempty_string(entry, "license");
        let license_ok = license == Some("Apache-2.0")
            || (is_public && matches!(license, Some("LicenseRef-NIST-PD") | Some("BSL-1.0")));
        if !license_ok {
            errors.push(format!(
                "manifest entry {label} has missing or invalid license"
            ));
        }
        if source == Some("self-generated") && nonempty_string(entry, "calculix_version").is_none()
        {
            errors.push(format!(
                "self-generated manifest entry {label} has no calculix_version"
            ));
        }
    }
    if let Some(relative_path) = mapping_file {
        let mapping_path = base_dir.join(relative_path);
        match read_json_value(&mapping_path) {
            Ok(mapping) => {
                if nonempty_string(&mapping, "source").is_none() {
                    errors.push(format!(
                        "mapping file {relative_path} has no non-empty source"
                    ));
                }
                if nonempty_string(&mapping, "license").is_none() {
                    errors.push(format!(
                        "mapping file {relative_path} has no non-empty license"
                    ));
                }
            }
            Err(error) => errors.push(error),
        }
    }
    finish(errors)
}

fn collect_sample_files(
    directory: &Path,
    samples_root: &Path,
    output: &mut BTreeSet<String>,
) -> Result<(), String> {
    let entries = fs::read_dir(directory)
        .map_err(|error| format!("cannot read directory {}: {error}", directory.display()))?;
    for entry in entries {
        let entry = entry.map_err(|error| format!("cannot read directory entry: {error}"))?;
        let path = entry.path();
        let file_type = entry
            .file_type()
            .map_err(|error| format!("cannot inspect {}: {error}", path.display()))?;
        if file_type.is_dir() {
            collect_sample_files(&path, samples_root, output)?;
        } else if file_type.is_file() {
            let relative = path
                .strip_prefix(samples_root)
                .map_err(|error| format!("cannot relativize {}: {error}", path.display()))?;
            output.insert(format!(
                "samples/{}",
                relative.to_string_lossy().replace('\\', "/")
            ));
        }
    }
    Ok(())
}

pub fn validate_manifest_sample_coverage(manifest: &Value, base_dir: &Path) -> Result<(), String> {
    let files = manifest_files(manifest)?;
    let samples_root = base_dir.join("samples");
    let mut actual_files = BTreeSet::new();
    collect_sample_files(&samples_root, &samples_root, &mut actual_files)?;
    actual_files.remove("samples/manifest.json");
    let listed_files: BTreeSet<String> = files
        .iter()
        .filter_map(|entry| nonempty_string(entry, "path"))
        .filter(|path| path.starts_with("samples/"))
        .map(str::to_string)
        .collect();
    let errors: Vec<String> = actual_files
        .difference(&listed_files)
        .map(|path| format!("file {path} under samples/ is not listed in the manifest"))
        .collect();
    finish(errors)
}

pub fn validate_manifest(manifest: &Value, base_dir: &Path) -> Result<(), String> {
    let mut errors = Vec::new();
    for result in [
        validate_manifest_file_presence(manifest, base_dir),
        validate_manifest_sha256(manifest, base_dir),
        validate_manifest_metadata(manifest, base_dir),
        validate_manifest_sample_coverage(manifest, base_dir),
    ] {
        if let Err(message) = result {
            errors.extend(message.lines().map(str::to_string));
        }
    }
    finish(errors)
}
