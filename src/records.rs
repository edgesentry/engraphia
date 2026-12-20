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
    pub max_displacement_mm: Option<f64>,
    pub source: SourceFileProvenance,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CalculixAnalysisRecord {
    pub analysis_case_id: String,
    pub boundary_conditions: Vec<CalculixBoundaryCondition>,
    pub maximum_displacement_mm: f64,
    pub maximum_stress_component_mpa: f64,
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
