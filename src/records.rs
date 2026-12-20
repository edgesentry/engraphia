use crate::io::sha256_file;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceFileProvenance {
    pub file_name: String,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StepRecords {
    pub assembly: StepAssemblyRecord,
    pub parts: Vec<StepPartRecord>,
    pub part_attributes: Vec<StepPartAttributeRecord>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StepAssemblyRecord {
    pub entity_name: String,
    pub formation_entity_name: String,
    pub definition_entity_name: String,
    pub product_id: String,
    pub name: String,
    pub description: String,
    pub part_links: Vec<StepAssemblyPartLink>,
    pub source: SourceFileProvenance,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepAssemblyPartLink {
    pub usage_entity_name: String,
    pub assembly_definition_entity_name: String,
    pub part_definition_entity_name: String,
    pub part_product_entity_name: String,
    pub part_product_id: String,
    pub source: SourceFileProvenance,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StepPartRecord {
    pub entity_name: String,
    pub formation_entity_name: String,
    pub definition_entity_name: String,
    pub product_id: String,
    pub name: String,
    pub description: String,
    pub source: SourceFileProvenance,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StepPartAttributeRecord {
    pub property_definition_entity_name: String,
    pub representation_item_entity_name: String,
    pub part_definition_entity_name: String,
    pub part_product_entity_name: String,
    pub part_product_id: String,
    pub property_name: String,
    pub attribute_name: String,
    pub value: StepPartAttributeValue,
    pub source: SourceFileProvenance,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum StepPartAttributeValue {
    Descriptive {
        value: String,
    },
    LengthMeasure {
        measure: f64,
        unit_entity_name: String,
        unit_name: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RequirementRecord {
    pub identifier: String,
    pub text: String,
    pub threshold_value: Option<f64>,
    pub threshold_unit: Option<String>,
    pub threshold_operator: Option<String>,
    pub threshold_min: Option<f64>,
    pub threshold_max: Option<f64>,
    pub source: SourceFileProvenance,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CalculixAnalysisRecord {
    pub analysis_case_id: String,
    pub boundary_conditions: Vec<CalculixBoundaryCondition>,
    pub maximum_displacement: f64,
    pub displacement_unit: String,
    pub maximum_stress_component: f64,
    pub stress_unit: String,
    pub analyzed_part_step_product_id: Option<String>,
    pub input_file: SourceFileProvenance,
    pub dat_file: SourceFileProvenance,
    pub frd_file: SourceFileProvenance,
    pub mapping_file: Option<SourceFileProvenance>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum CalculixBoundaryCondition {
    DisplacementRestraint {
        node_set_name: Option<String>,
        nodes: Vec<u64>,
        first_degree_of_freedom: u64,
        last_degree_of_freedom: u64,
    },
    ConcentratedLoad {
        node_set_name: Option<String>,
        nodes: Vec<u64>,
        degree_of_freedom: u64,
        value: f64,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QifRecords {
    pub document_qpid: String,
    pub document_kind: crate::qif::QifDocumentKind,
    pub pmi_definitions: Vec<QifPmiDefinitionRecord>,
    pub characteristics: Vec<QifCharacteristicRecord>,
    pub plans: Vec<QifPlanRecord>,
    pub results: Vec<QifResultRecord>,
    pub source: SourceFileProvenance,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QifPmiDefinitionRecord {
    pub id: String,
    pub definition_id: String,
    pub nominal_id: Option<String>,
    pub document_qpid: String,
    pub kind: String,
    pub name: String,
    pub designator: Option<String>,
    pub target_value: Option<f64>,
    pub target_unit: Option<String>,
    pub tolerance_value: Option<f64>,
    pub tolerance_min: Option<f64>,
    pub tolerance_max: Option<f64>,
    pub tolerance_unit: Option<String>,
    pub defined_as_limit: Option<bool>,
    pub source: SourceFileProvenance,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QifCharacteristicRecord {
    pub id: String,
    pub qpid: String,
    pub name: String,
    pub nominal_value: f64,
    pub nominal_unit: String,
    pub lower_tolerance: Option<f64>,
    pub upper_tolerance: Option<f64>,
    pub source: SourceFileProvenance,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QifPlanRecord {
    pub id: String,
    pub qpid: String,
    pub name: String,
    pub characteristic_item_ids: Vec<String>,
    pub source: SourceFileProvenance,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QifResultRecord {
    pub id: String,
    pub qpid: String,
    pub characteristic_item_id: String,
    pub measured_value: f64,
    pub measured_unit: String,
    pub reported_status: Option<String>,
    pub source: SourceFileProvenance,
}

pub(crate) fn read_text_with_provenance(
    base_dir: &Path,
    relative_path: &str,
) -> Result<(String, SourceFileProvenance), String> {
    let path = base_dir.join(relative_path);
    let text = fs::read_to_string(&path)
        .map_err(|error| format!("cannot read {relative_path}: {error}"))?;
    let sha256 =
        sha256_file(&path).map_err(|error| format!("cannot hash {relative_path}: {error}"))?;
    Ok((
        text,
        SourceFileProvenance {
            file_name: relative_path.to_string(),
            sha256,
        },
    ))
}
