use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    pub manifest_version: u64,
    pub license: String,
    pub mapping_file: String,
    pub files: Vec<ManifestFile>,
    pub calculix_generation: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManifestFile {
    pub path: String,
    pub format: String,
    pub source: String,
    pub license: String,
    pub sha256: String,
    pub generated_by: Option<String>,
    pub calculix_version: Option<String>,
    pub generated_from: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Mapping {
    pub source: String,
    pub license: String,
    pub description: String,
    pub files: MappingFiles,
    pub assembly: AssemblyMapping,
    pub parts: Vec<PartMapping>,
    pub requirements: Vec<RequirementMapping>,
    pub analyses: Vec<AnalysisMapping>,
    pub requirement_applies_to_part: Vec<RequirementPartLink>,
    pub analysis_verifies_requirement: Vec<AnalysisRequirementLink>,
    #[serde(default)]
    pub inspection_links: Vec<InspectionLink>,
    #[serde(default)]
    pub pmi_definition_links: Vec<PmiDefinitionLink>,
    #[serde(default)]
    pub priora_snapshot: Option<PrioraSnapshotMapping>,
    #[serde(default)]
    pub part_references_priora: Vec<PartPrioraLink>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PmiDefinitionLink {
    pub qif_document_qpid: String,
    pub qif_characteristic_definition_id: String,
    #[serde(default)]
    pub qif_characteristic_nominal_id: Option<String>,
    pub step_product_id: String,
    pub reqif_spec_object_identifier: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrioraSnapshotMapping {
    pub manifest_file: String,
    pub attribution_file: String,
    pub snapshot_id: String,
    #[serde(default)]
    pub manifest_sha256: Option<String>,
    #[serde(default)]
    pub attribution_sha256: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PartPrioraLink {
    pub step_product_id: String,
    pub priora_snapshot_id: String,
    pub priora_node_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MappingFiles {
    pub step: String,
    pub reqif: String,
    #[serde(default)]
    pub calculix_input: Option<String>,
    #[serde(default)]
    pub calculix_result_dat: Option<String>,
    #[serde(default)]
    pub calculix_result_frd: Option<String>,
    #[serde(default)]
    pub qif: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssemblyMapping {
    pub step_product_id: String,
    pub step_product_entity: String,
    pub step_product_definition_entity: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PartMapping {
    pub step_product_id: String,
    pub step_product_entity: String,
    pub step_product_definition_entity: String,
    pub step_assembly_usage_entity: String,
    pub material: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RequirementMapping {
    pub reqif_spec_object_identifier: String,
    pub text_attribute: String,
    pub threshold_attribute: Option<String>,
    pub threshold_value: Option<f64>,
    pub threshold_unit: Option<String>,
    #[serde(default)]
    pub threshold_operator: Option<String>,
    #[serde(default)]
    pub threshold_min: Option<f64>,
    #[serde(default)]
    pub threshold_max: Option<f64>,
    pub comparison: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnalysisMapping {
    pub analysis_case_id: String,
    pub input_file: String,
    pub result_files: Vec<String>,
    #[serde(default)]
    pub analyzed_part_step_product_id: String,
    pub metric: String,
    pub metric_source_file: String,
    pub metric_block: String,
    pub displacement_unit: String,
    #[serde(default = "default_stress_unit")]
    pub stress_unit: String,
    pub boundary_conditions: BTreeMap<String, String>,
    pub expected_max_displacement_magnitude_mm: f64,
}

fn default_stress_unit() -> String {
    "MPa".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RequirementPartLink {
    pub reqif_spec_object_identifier: String,
    pub step_product_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnalysisRequirementLink {
    pub analysis_case_id: String,
    pub reqif_spec_object_identifier: String,
    pub expected_verdict: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InspectionLink {
    pub qif_result_qpid: String,
    pub qif_plan_qpid: String,
    pub qif_characteristic_qpid: String,
    pub step_product_id: String,
    pub reqif_spec_object_identifier: String,
    pub expected_verdict: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepEntity {
    pub instance_name: String,
    pub kind: String,
    pub arguments: Vec<String>,
    pub line: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReqIfStringValue {
    pub value: String,
    pub definition_ref: String,
    pub definition_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReqIfRealValue {
    pub text: String,
    pub numeric_value: Option<f64>,
    pub definition_ref: String,
    pub definition_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReqIfSpecObject {
    pub identifier: String,
    pub string_values: Vec<ReqIfStringValue>,
    pub real_values: Vec<ReqIfRealValue>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TipDisplacement {
    pub node: u64,
    pub vx: f64,
    pub vy: f64,
    pub vz: f64,
}

impl TipDisplacement {
    pub fn magnitude(self) -> f64 {
        (self.vx * self.vx + self.vy * self.vy + self.vz * self.vz).sqrt()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct AnalysisEvaluation {
    pub analysis_case_id: String,
    pub reqif_spec_object_identifier: String,
    pub measured_value: f64,
    pub measured_unit: String,
    pub expected_maximum_magnitude_mm: f64,
    pub threshold_value: f64,
    pub threshold_unit: String,
    pub threshold_operator: String,
    pub actual_verdict: String,
    pub expected_verdict: String,
}
