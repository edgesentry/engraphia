use ontographia_adapters::load_ontology_from_path;
use ontographia_core::com::{CanonicalOntology, Datatype};
use std::path::{Path, PathBuf};

pub const ENGINEERING_ONTOLOGY_PATH: &str = "ontology/engineering.linkml.yaml";
pub const ENGINEERING_CLASSES: [&str; 10] = [
    "Assembly",
    "Part",
    "PartAttribute",
    "Requirement",
    "Analysis",
    "BoundaryCondition",
    "InspectionCharacteristic",
    "InspectionPlan",
    "InspectionResult",
    "PrioraNode",
];
pub const ENGINEERING_RELATIONSHIPS: [(&str, &str, &str); 12] = [
    ("has_part", "Assembly", "Part"),
    ("has_attribute", "Part", "PartAttribute"),
    ("applies_to", "Requirement", "Part"),
    ("analyzes", "Analysis", "Part"),
    ("verifies", "Analysis", "Requirement"),
    ("has_boundary_condition", "Analysis", "BoundaryCondition"),
    (
        "plans_characteristic",
        "InspectionPlan",
        "InspectionCharacteristic",
    ),
    ("measures_part", "InspectionResult", "Part"),
    ("executes_plan", "InspectionResult", "InspectionPlan"),
    (
        "verifies_characteristic",
        "InspectionResult",
        "InspectionCharacteristic",
    ),
    ("verifies_requirement", "InspectionResult", "Requirement"),
    ("references_priora", "Part", "PrioraNode"),
];
pub const RELATIONSHIP_PROVENANCE_PROPERTIES: [&str; 3] =
    ["source_file", "source_identifier", "source_sha256"];

pub fn engineering_ontology_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(ENGINEERING_ONTOLOGY_PATH)
}

pub fn load_engineering_ontology() -> Result<CanonicalOntology, String> {
    load_engineering_ontology_from_path(engineering_ontology_path())
}

pub fn load_engineering_ontology_from_path(
    path: impl AsRef<Path>,
) -> Result<CanonicalOntology, String> {
    let path = path.as_ref();
    let ontology = load_ontology_from_path(path)
        .map_err(|error| format!("cannot load {}: {error}", path.display()))?;
    validate_engineering_ontology(&ontology)?;
    Ok(ontology)
}

pub fn validate_engineering_ontology(ontology: &CanonicalOntology) -> Result<(), String> {
    ontology
        .validate_structure()
        .map_err(|error| format!("engineering ontology is structurally invalid: {error}"))?;
    let mut errors = Vec::new();
    for class_name in ENGINEERING_CLASSES {
        if ontology.resolve_class(class_name).is_none() {
            errors.push(format!("missing class {class_name}"));
        }
    }
    for (relationship, from_class, to_class) in ENGINEERING_RELATIONSHIPS {
        let Some(definition) = ontology.resolve_relationship(relationship) else {
            errors.push(format!("missing relationship {relationship}"));
            continue;
        };
        if definition.from_class.as_deref() != Some(from_class)
            || definition.to_class.as_deref() != Some(to_class)
        {
            errors.push(format!(
                "relationship {relationship} does not join {from_class} to {to_class}"
            ));
        }
        for property in RELATIONSHIP_PROVENANCE_PROPERTIES {
            let Some(definition_property) = definition
                .properties
                .iter()
                .find(|candidate| candidate.name == property)
            else {
                errors.push(format!(
                    "relationship {relationship} misses property {property}"
                ));
                continue;
            };
            if definition_property.datatype != Datatype::String || !definition_property.required {
                errors.push(format!(
                    "relationship {relationship} property {property} is not a required string"
                ));
            }
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}
