use crate::io::sha256_file;
use crate::records::SourceFileProvenance;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

pub const PRIORA_BUNDLE_FORMAT: &str = "priora-static-bundle";
pub const PRIORA_BUNDLE_FORMAT_VERSION: &str = "1";
pub const PRIORA_ATTRIBUTION_FORMAT: &str = "priora-attribution";
pub const PRIORA_ATTRIBUTION_VERSION: &str = "1";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrioraBundleManifest {
    pub format: String,
    pub format_version: String,
    pub snapshot_id: String,
    #[serde(default)]
    pub node_counts: BTreeMap<String, u64>,
    #[serde(default)]
    pub edge_counts: BTreeMap<String, u64>,
    #[serde(default)]
    pub tables: BTreeMap<String, Value>,
    #[serde(default)]
    pub excerpt: Option<bool>,
    #[serde(default)]
    pub source_manifest_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrioraCatalog {
    pub name: String,
    pub source_url: String,
    pub license: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrioraSourceRecord {
    pub id: String,
    pub kind: String,
    pub source_url: String,
    pub license: String,
    #[serde(default)]
    pub license_raw: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrioraAttribution {
    pub format: String,
    pub version: String,
    #[serde(default)]
    pub catalogs: Vec<PrioraCatalog>,
    pub sources: Vec<PrioraSourceRecord>,
}

#[derive(Debug, Clone)]
pub struct LoadedPrioraBundle {
    pub manifest: PrioraBundleManifest,
    pub attribution: PrioraAttribution,
    pub sources_by_id: BTreeMap<String, PrioraSourceRecord>,
    pub manifest_source: SourceFileProvenance,
    pub attribution_source: SourceFileProvenance,
}

fn is_valid_snapshot_id(snapshot_id: &str) -> bool {
    !snapshot_id.is_empty()
        && !snapshot_id.starts_with('.')
        && snapshot_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

fn is_valid_https_url(url: &str) -> bool {
    url.starts_with("https://")
        && url.len() > "https://".len()
        && !url
            .bytes()
            .any(|byte| byte.is_ascii_whitespace() || byte.is_ascii_control())
}

fn read_json_typed<T: for<'de> Deserialize<'de>>(path: &Path, label: &str) -> Result<T, String> {
    if !path.is_file() {
        return Err(format!("missing Priora {label} file: {}", path.display()));
    }
    let raw = fs::read_to_string(path)
        .map_err(|error| format!("cannot read Priora {label} {}: {error}", path.display()))?;
    serde_json::from_str(&raw)
        .map_err(|error| format!("invalid Priora {label} JSON {}: {error}", path.display()))
}

pub fn load_priora_bundle_from_dir(dir: &Path) -> Result<LoadedPrioraBundle, String> {
    let manifest_path = dir.join("manifest.json");
    let attribution_path = dir.join("attribution.json");
    let manifest_label = manifest_path.display().to_string();
    let attribution_label = attribution_path.display().to_string();
    load_priora_bundle_from_files(
        &manifest_path,
        &manifest_label,
        &attribution_path,
        &attribution_label,
    )
}

pub fn load_priora_bundle_from_files(
    manifest_path: &Path,
    manifest_label: &str,
    attribution_path: &Path,
    attribution_label: &str,
) -> Result<LoadedPrioraBundle, String> {
    let manifest: PrioraBundleManifest = read_json_typed(manifest_path, "manifest")?;
    if manifest.format != PRIORA_BUNDLE_FORMAT {
        return Err(format!(
            "Priora manifest {} has format {:?}, expected {:?}",
            manifest_path.display(),
            manifest.format,
            PRIORA_BUNDLE_FORMAT
        ));
    }
    if manifest.format_version != PRIORA_BUNDLE_FORMAT_VERSION {
        return Err(format!(
            "Priora manifest {} has format_version {:?}, expected {:?}",
            manifest_path.display(),
            manifest.format_version,
            PRIORA_BUNDLE_FORMAT_VERSION
        ));
    }
    if !is_valid_snapshot_id(&manifest.snapshot_id) {
        return Err(format!(
            "Priora manifest {} has invalid snapshot_id {:?}",
            manifest_path.display(),
            manifest.snapshot_id
        ));
    }

    let attribution: PrioraAttribution = read_json_typed(attribution_path, "attribution")?;
    if attribution.format != PRIORA_ATTRIBUTION_FORMAT {
        return Err(format!(
            "Priora attribution {} has format {:?}, expected {:?}",
            attribution_path.display(),
            attribution.format,
            PRIORA_ATTRIBUTION_FORMAT
        ));
    }
    if attribution.version != PRIORA_ATTRIBUTION_VERSION {
        return Err(format!(
            "Priora attribution {} has version {:?}, expected {:?}",
            attribution_path.display(),
            attribution.version,
            PRIORA_ATTRIBUTION_VERSION
        ));
    }

    let mut sources_by_id = BTreeMap::new();
    for (index, record) in attribution.sources.iter().enumerate() {
        if record.id.is_empty() {
            return Err(format!(
                "Priora attribution sources[{index}] has an empty id"
            ));
        }
        if record.kind.is_empty() {
            return Err(format!(
                "Priora attribution source {:?} has an empty kind",
                record.id
            ));
        }
        if !is_valid_https_url(&record.source_url) {
            return Err(format!(
                "Priora attribution source {:?} has invalid https source_url {:?}",
                record.id, record.source_url
            ));
        }
        if record.license.is_empty() {
            return Err(format!(
                "Priora attribution source {:?} has an empty license",
                record.id
            ));
        }
        if sources_by_id.contains_key(&record.id) {
            return Err(format!(
                "Priora attribution contains duplicate source id {:?}",
                record.id
            ));
        }
        sources_by_id.insert(record.id.clone(), record.clone());
    }

    let manifest_sha256 = sha256_file(manifest_path)?;
    let attribution_sha256 = sha256_file(attribution_path)?;

    Ok(LoadedPrioraBundle {
        manifest,
        attribution,
        sources_by_id,
        manifest_source: SourceFileProvenance {
            file_name: manifest_label.to_string(),
            sha256: manifest_sha256,
        },
        attribution_source: SourceFileProvenance {
            file_name: attribution_label.to_string(),
            sha256: attribution_sha256,
        },
    })
}
