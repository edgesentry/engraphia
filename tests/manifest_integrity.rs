mod common;

use engraphia::{
    read_manifest, validate_manifest, validate_manifest_file_presence, validate_manifest_metadata,
    validate_manifest_sample_coverage, validate_manifest_sha256,
};
use serde_json::json;

fn check_committed_manifest(result: Result<(), String>, name: &str) {
    if let Err(error) = result {
        panic!("{name} rejected the committed manifest:\n{error}");
    }
}

#[test]
fn committed_manifest_passes_integrity_checks() {
    let root = common::root();
    let manifest = common::manifest_value();
    let typed_manifest =
        read_manifest(&root.join("samples/manifest.json")).expect("typed manifest should parse");
    assert_eq!(typed_manifest.mapping_file, "samples/mapping.json");
    assert_eq!(typed_manifest.files.len(), 14);
    check_committed_manifest(
        validate_manifest_file_presence(&manifest, &root),
        "file presence check",
    );
    check_committed_manifest(validate_manifest_sha256(&manifest, &root), "sha256 check");
    check_committed_manifest(
        validate_manifest_metadata(&manifest, &root),
        "metadata check",
    );
    check_committed_manifest(
        validate_manifest_sample_coverage(&manifest, &root),
        "sample coverage check",
    );
    check_committed_manifest(
        validate_manifest(&manifest, &root),
        "combined manifest check",
    );
}

#[test]
fn missing_listed_sample_is_rejected() {
    let root = common::root();
    let mut manifest = common::manifest_value();
    manifest["files"][0]["path"] = json!("samples/step/not_present.step");
    let error = common::check_error(validate_manifest_file_presence(&manifest, &root));
    assert!(error.contains("not_present.step"));
}

#[test]
fn sha256_difference_is_rejected() {
    let root = common::root();
    let mut manifest = common::manifest_value();
    manifest["files"][0]["sha256"] = json!("0".repeat(64));
    let error = common::check_error(validate_manifest_sha256(&manifest, &root));
    assert!(error.contains("sha256 mismatch"));
}

#[test]
fn missing_source_is_rejected() {
    let root = common::root();
    let mut manifest = common::manifest_value();
    manifest["files"][0]
        .as_object_mut()
        .expect("file entry should be an object")
        .remove("source");
    let error = common::check_error(validate_manifest_metadata(&manifest, &root));
    assert!(error.contains("source"));
}

#[test]
fn missing_license_is_rejected() {
    let root = common::root();
    let mut manifest = common::manifest_value();
    manifest["files"][0]
        .as_object_mut()
        .expect("file entry should be an object")
        .remove("license");
    let error = common::check_error(validate_manifest_metadata(&manifest, &root));
    assert!(error.contains("license"));
}

#[test]
fn missing_calculix_version_for_generated_file_is_rejected() {
    let root = common::root();
    let mut manifest = common::manifest_value();
    let generated_index = manifest["files"]
        .as_array()
        .expect("files should be an array")
        .iter()
        .position(|entry| entry["source"] == "self-generated")
        .expect("a self-generated entry should exist");
    manifest["files"][generated_index]
        .as_object_mut()
        .expect("file entry should be an object")
        .remove("calculix_version");
    let error = common::check_error(validate_manifest_metadata(&manifest, &root));
    assert!(error.contains("calculix_version"));
}

#[test]
fn unlisted_sample_file_is_rejected() {
    let root = common::root();
    let mut manifest = common::manifest_value();
    manifest["files"]
        .as_array_mut()
        .expect("files should be an array")
        .remove(0);
    let error = common::check_error(validate_manifest_sample_coverage(&manifest, &root));
    assert!(error.contains("not listed"));
}
