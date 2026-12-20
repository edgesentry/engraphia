use crate::common::{finish, nonempty_string, numeric_equal, parse_mapping_value, read_named_file};
use crate::reqif::parse_reqif_spec_objects;
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::Path;

fn entity_line_at_start<'a>(text: &'a str, entity: &str) -> Option<&'a str> {
    let prefix = format!("{entity}=");
    text.lines().find(|line| line.starts_with(&prefix))
}

pub fn validate_mapping_identifiers(mapping_value: &Value, base_dir: &Path) -> Result<(), String> {
    let mapping = parse_mapping_value(mapping_value)?;
    let step_text = read_named_file(base_dir, &mapping.files.step)?;
    let reqif_text = read_named_file(base_dir, &mapping.files.reqif)?;
    let input_text = read_named_file(base_dir, &mapping.files.calculix_input)?;
    let frd_text = read_named_file(base_dir, &mapping.files.calculix_result_frd)?;
    let reqif_objects = parse_reqif_spec_objects(&reqif_text);
    let mut errors = Vec::new();
    let mut products: Vec<(&str, &str, &str, Option<&str>)> = vec![(
        mapping.assembly.step_product_id.as_str(),
        mapping.assembly.step_product_entity.as_str(),
        mapping.assembly.step_product_definition_entity.as_str(),
        None,
    )];
    for part in &mapping.parts {
        products.push((
            part.step_product_id.as_str(),
            part.step_product_entity.as_str(),
            part.step_product_definition_entity.as_str(),
            Some(part.step_assembly_usage_entity.as_str()),
        ));
    }
    for (product_id, product_entity, definition_entity, usage_entity) in products {
        if !step_text.contains(product_id) {
            errors.push(format!(
                "STEP file does not contain PRODUCT id {product_id}"
            ));
        }
        let product_line = entity_line_at_start(&step_text, product_entity);
        if product_line.is_none() {
            errors.push(format!(
                "STEP file has no line starting with {product_entity}="
            ));
        }
        if !product_line.is_some_and(|line| line.contains(product_id)) {
            errors.push(format!(
                "STEP PRODUCT entity line {product_entity} does not contain {product_id}"
            ));
        }
        if entity_line_at_start(&step_text, definition_entity).is_none() {
            errors.push(format!(
                "STEP file has no line starting with {definition_entity}="
            ));
        }
        let missing_usage_entity =
            usage_entity.filter(|entity| entity_line_at_start(&step_text, entity).is_none());
        if let Some(usage_entity) = missing_usage_entity {
            errors.push(format!(
                "STEP file has no line starting with {usage_entity}="
            ));
        }
    }
    for requirement in &mapping.requirements {
        let identifier = requirement.reqif_spec_object_identifier.as_str();
        let object = reqif_objects
            .iter()
            .find(|object| object.identifier == identifier);
        if object.is_none() {
            errors.push(format!(
                "ReqIF file has no SPEC-OBJECT IDENTIFIER {identifier}"
            ));
        }
        if let Some(expected_threshold) = requirement.threshold_value {
            let Some(attribute) = requirement.threshold_attribute.as_deref() else {
                errors.push(format!(
                    "requirement {identifier} has a threshold value but no threshold attribute"
                ));
                continue;
            };
            let threshold_is_present = object.is_some_and(|object| {
                object.real_values.iter().any(|value| {
                    value.definition_name.as_deref() == Some(attribute)
                        && value
                            .numeric_value
                            .is_some_and(|actual| numeric_equal(actual, expected_threshold))
                })
            });
            if !threshold_is_present {
                errors.push(format!(
                    "ReqIF requirement {identifier} has no THE-VALUE numerically equal to {expected_threshold}"
                ));
            }
        }
    }
    let part_ids: BTreeSet<&str> = mapping
        .parts
        .iter()
        .map(|part| part.step_product_id.as_str())
        .collect();
    for analysis in &mapping.analyses {
        if !input_text.contains(&analysis.analysis_case_id) {
            errors.push(format!(
                "CalculiX input does not contain analysis case id {}",
                analysis.analysis_case_id
            ));
        }
        if !frd_text.contains(&analysis.analysis_case_id) {
            errors.push(format!(
                "CalculiX .frd does not contain analysis case id {}",
                analysis.analysis_case_id
            ));
        }
        if !part_ids.contains(analysis.analyzed_part_step_product_id.as_str()) {
            errors.push(format!(
                "analyzed part {} is not one of the mapped parts",
                analysis.analyzed_part_step_product_id
            ));
        }
    }
    finish(errors)
}

pub fn validate_mapping_links(mapping_value: &Value) -> Result<(), String> {
    let mapping = parse_mapping_value(mapping_value)?;
    let mut errors = Vec::new();
    if nonempty_string(mapping_value, "source").is_none() {
        errors.push("mapping has no non-empty source".to_string());
    }
    if nonempty_string(mapping_value, "license").is_none() {
        errors.push("mapping has no non-empty license".to_string());
    }
    if mapping.requirement_applies_to_part.is_empty() {
        errors.push("mapping has no requirement_applies_to_part entries".to_string());
    }
    if mapping.analysis_verifies_requirement.is_empty() {
        errors.push("mapping has no analysis_verifies_requirement entries".to_string());
    }
    let requirement_ids: BTreeSet<&str> = mapping
        .requirements
        .iter()
        .map(|requirement| requirement.reqif_spec_object_identifier.as_str())
        .collect();
    let part_ids: BTreeSet<&str> = mapping
        .parts
        .iter()
        .map(|part| part.step_product_id.as_str())
        .collect();
    let analysis_ids: BTreeSet<&str> = mapping
        .analyses
        .iter()
        .map(|analysis| analysis.analysis_case_id.as_str())
        .collect();
    for link in &mapping.requirement_applies_to_part {
        if !requirement_ids.contains(link.reqif_spec_object_identifier.as_str()) {
            errors.push(format!(
                "requirement_applies_to_part references unknown requirement {}",
                link.reqif_spec_object_identifier
            ));
        }
        if !part_ids.contains(link.step_product_id.as_str()) {
            errors.push(format!(
                "requirement_applies_to_part references unknown part {}",
                link.step_product_id
            ));
        }
    }
    for link in &mapping.analysis_verifies_requirement {
        if !analysis_ids.contains(link.analysis_case_id.as_str()) {
            errors.push(format!(
                "analysis_verifies_requirement references unknown analysis {}",
                link.analysis_case_id
            ));
        }
        if !requirement_ids.contains(link.reqif_spec_object_identifier.as_str()) {
            errors.push(format!(
                "analysis_verifies_requirement references unknown requirement {}",
                link.reqif_spec_object_identifier
            ));
        }
        if !matches!(link.expected_verdict.as_str(), "pass" | "fail") {
            errors.push(format!(
                "analysis_verifies_requirement for {} has invalid expected verdict {}",
                link.reqif_spec_object_identifier, link.expected_verdict
            ));
        }
    }
    finish(errors)
}
