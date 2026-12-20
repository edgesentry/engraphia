mod calculix;
mod common;
mod io;
mod manifest;
mod mapping;
mod model;
mod reqif;
mod step;

pub const RELATIVE_TOLERANCE: f64 = 1e-12;

pub use calculix::{
    evaluate_analysis_verdicts, maximum_tip_displacement_magnitude, parse_tip_displacements,
    validate_analysis_results, within_relative_tolerance,
};
pub use io::{read_json_value, read_manifest, read_mapping, sha256_file, sha256_hex_bytes};
pub use manifest::{
    validate_manifest, validate_manifest_file_presence, validate_manifest_metadata,
    validate_manifest_sample_coverage, validate_manifest_sha256,
};
pub use mapping::{validate_mapping_identifiers, validate_mapping_links};
pub use model::{
    AnalysisEvaluation, AnalysisMapping, AnalysisRequirementLink, AssemblyMapping, Manifest,
    ManifestFile, Mapping, MappingFiles, PartMapping, ReqIfRealValue, ReqIfSpecObject,
    ReqIfStringValue, RequirementMapping, RequirementPartLink, StepEntity, TipDisplacement,
};
pub use reqif::{parse_reqif_spec_objects, validate_reqif_document};
pub use step::{parse_step_entities, validate_step_document};
