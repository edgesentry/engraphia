mod common;

use engraphia::{
    parse_reqif_spec_objects, parse_step_entities, read_mapping, validate_mapping_identifiers,
    validate_mapping_links, validate_reqif_document, validate_step_document,
};
use serde_json::json;

fn check_committed_mapping(result: Result<(), String>, name: &str) {
    if let Err(error) = result {
        panic!("{name} rejected the committed mapping or samples:\n{error}");
    }
}

#[test]
fn mapping_identifiers_and_links_are_present_in_samples() {
    let root = common::root();
    let mapping = common::mapping_value();
    let typed_mapping =
        read_mapping(&root.join("samples/mapping.json")).expect("typed mapping should parse");
    assert_eq!(typed_mapping.parts.len(), 2);
    assert_eq!(typed_mapping.requirements.len(), 3);
    assert_eq!(typed_mapping.analyses.len(), 1);
    check_committed_mapping(
        validate_mapping_identifiers(&mapping, &root),
        "identifier check",
    );
    check_committed_mapping(validate_mapping_links(&mapping), "mapping link check");
}

#[test]
fn step_document_has_ap242_assembly_structure_and_attributes() {
    let mapping = common::mapping_value();
    let step = common::sample_text("samples/step/bracket_assembly.step");
    check_committed_mapping(
        validate_step_document(&step, &mapping),
        "STEP structure check",
    );
    let entities = parse_step_entities(&step);
    assert!(entities
        .iter()
        .any(|entity| entity.instance_name == "#40"
            && entity.kind == "NEXT_ASSEMBLY_USAGE_OCCURRENCE"));
    assert!(entities
        .iter()
        .any(|entity| entity.instance_name == "#41"
            && entity.kind == "NEXT_ASSEMBLY_USAGE_OCCURRENCE"));
}

#[test]
fn reqif_document_has_three_textual_requirements_and_two_thresholds() {
    let reqif = common::sample_text("samples/reqif/bracket_requirements.reqif");
    check_committed_mapping(validate_reqif_document(&reqif), "ReqIF structure check");
    let objects = parse_reqif_spec_objects(&reqif);
    assert_eq!(objects.len(), 3);
    assert_eq!(objects[0].identifier, "ENG-REQ-001");
    assert_eq!(objects[1].identifier, "ENG-REQ-002");
    assert_eq!(objects[2].identifier, "ENG-REQ-003");
}

#[test]
fn absent_step_product_id_is_rejected() {
    let root = common::root();
    let mut mapping = common::mapping_value();
    mapping["parts"][0]["step_product_id"] = json!("ENG-NO-SUCH-PART");
    let error = common::check_error(validate_mapping_identifiers(&mapping, &root));
    assert!(error.contains("ENG-NO-SUCH-PART"));
}

#[test]
fn absent_step_entity_instance_is_rejected() {
    let root = common::root();
    let mut mapping = common::mapping_value();
    mapping["parts"][0]["step_product_entity"] = json!("#999");
    let error = common::check_error(validate_mapping_identifiers(&mapping, &root));
    assert!(error.contains("#999"));
}

#[test]
fn absent_assembly_usage_entity_instance_is_rejected() {
    let root = common::root();
    let mut mapping = common::mapping_value();
    mapping["parts"][0]["step_assembly_usage_entity"] = json!("#998");
    let error = common::check_error(validate_mapping_identifiers(&mapping, &root));
    assert!(error.contains("#998"));
}

#[test]
fn absent_reqif_identifier_is_rejected() {
    let root = common::root();
    let mut mapping = common::mapping_value();
    mapping["requirements"][0]["reqif_spec_object_identifier"] = json!("ENG-REQ-MISSING");
    let error = common::check_error(validate_mapping_identifiers(&mapping, &root));
    assert!(error.contains("ENG-REQ-MISSING"));
}

#[test]
fn absent_analysis_case_id_is_rejected() {
    let root = common::root();
    let mut mapping = common::mapping_value();
    mapping["analyses"][0]["analysis_case_id"] = json!("ENG-CCX-MISSING");
    let error = common::check_error(validate_mapping_identifiers(&mapping, &root));
    assert!(error.contains("ENG-CCX-MISSING"));
}

#[test]
fn threshold_not_present_in_reqif_is_rejected() {
    let root = common::root();
    let mut mapping = common::mapping_value();
    mapping["requirements"][0]["threshold_value"] = json!(0.3);
    let error = common::check_error(validate_mapping_identifiers(&mapping, &root));
    assert!(error.contains("THE-VALUE"));
}

#[test]
fn analyzed_part_must_be_a_mapped_part() {
    let root = common::root();
    let mut mapping = common::mapping_value();
    mapping["analyses"][0]["analyzed_part_step_product_id"] = json!("ENG-NOT-A-PART");
    let error = common::check_error(validate_mapping_identifiers(&mapping, &root));
    assert!(error.contains("ENG-NOT-A-PART"));
}

#[test]
fn part_definition_linked_to_another_product_is_rejected() {
    let root = common::root();
    let mut mapping = common::mapping_value();
    // #32 is the PRODUCT_DEFINITION of ENG-RIB, not of ENG-PLATE.
    mapping["parts"][0]["step_product_definition_entity"] = json!("#32");
    let error = common::check_error(validate_mapping_identifiers(&mapping, &root));
    assert!(error.contains("PRODUCT_DEFINITION_FORMATION"), "{error}");
}

#[test]
fn assembly_usage_pointing_to_another_part_is_rejected() {
    let root = common::root();
    let mut mapping = common::mapping_value();
    // #41 relates the assembly to the rib definition #32, not to the plate.
    mapping["parts"][0]["step_assembly_usage_entity"] = json!("#41");
    let error = common::check_error(validate_mapping_identifiers(&mapping, &root));
    assert!(
        error.contains("does not link assembly definition"),
        "{error}"
    );
}

#[test]
fn part_product_entity_of_wrong_kind_is_rejected() {
    let root = common::root();
    let mut mapping = common::mapping_value();
    // #21 is a PRODUCT_DEFINITION_FORMATION, not a PRODUCT.
    mapping["parts"][0]["step_product_entity"] = json!("#21");
    let error = common::check_error(validate_mapping_identifiers(&mapping, &root));
    assert!(error.contains("is not a PRODUCT entity"), "{error}");
}

#[test]
fn analysis_input_file_without_case_id_is_rejected() {
    let root = common::root();
    let mut mapping = common::mapping_value();
    mapping["analyses"][0]["input_file"] = json!("samples/reqif/bracket_requirements.reqif");
    let error = common::check_error(validate_mapping_identifiers(&mapping, &root));
    assert!(error.contains("input file"), "{error}");
}

#[test]
fn analysis_result_files_without_case_id_are_rejected() {
    let root = common::root();
    let mut mapping = common::mapping_value();
    // The .dat file does not carry the analysis case id; only the .frd does.
    mapping["analyses"][0]["result_files"] = json!(["samples/calculix/plate.dat"]);
    let error = common::check_error(validate_mapping_identifiers(&mapping, &root));
    assert!(error.contains("no result file"), "{error}");
}

#[test]
fn analysis_missing_result_file_is_rejected() {
    let root = common::root();
    let mut mapping = common::mapping_value();
    mapping["analyses"][0]["result_files"] = json!(["samples/calculix/not_present.frd"]);
    let error = common::check_error(validate_mapping_identifiers(&mapping, &root));
    assert!(error.contains("not_present.frd"), "{error}");
}
