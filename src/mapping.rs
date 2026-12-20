use crate::common::{finish, nonempty_string, numeric_equal, parse_mapping_value, read_named_file};
use crate::model::{Mapping, StepEntity};
use crate::priora::{
    load_priora_bundle_from_dir, load_priora_bundle_from_files, LoadedPrioraBundle,
};
use crate::reqif::parse_reqif_spec_objects;
use crate::step::parse_step_entities;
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
    let entities = parse_step_entities(&step_text);
    for part in &mapping.parts {
        check_part_chain(
            &entities,
            part,
            &mapping.assembly.step_product_definition_entity,
            &mut errors,
        );
    }
    for analysis in &mapping.analyses {
        match read_named_file(base_dir, &analysis.input_file) {
            Ok(text) if text.contains(&analysis.analysis_case_id) => {}
            Ok(_) => errors.push(format!(
                "analysis {} input file {} does not contain the analysis case id",
                analysis.analysis_case_id, analysis.input_file
            )),
            Err(error) => errors.push(error),
        }
        if analysis.result_files.is_empty() {
            errors.push(format!(
                "analysis {} names no result files",
                analysis.analysis_case_id
            ));
        }
        let mut found_in_result = false;
        for result_file in &analysis.result_files {
            match read_named_file(base_dir, result_file) {
                Ok(text) => {
                    if text.contains(&analysis.analysis_case_id) {
                        found_in_result = true;
                    }
                }
                Err(error) => errors.push(error),
            }
        }
        if !analysis.result_files.is_empty() && !found_in_result {
            errors.push(format!(
                "no result file of analysis {} contains the analysis case id",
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
    if let Err(error) = validate_priora_mapping(&mapping, base_dir, None) {
        errors.extend(error.lines().map(str::to_string));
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
    if !mapping.part_references_priora.is_empty() {
        let Some(snapshot) = mapping.priora_snapshot.as_ref() else {
            errors.push("mapping defines part_references_priora without priora_snapshot".into());
            return finish(errors);
        };
        if snapshot.snapshot_id.is_empty() {
            errors.push("priora_snapshot has an empty snapshot_id".into());
        }
        for link in &mapping.part_references_priora {
            if !part_ids.contains(link.step_product_id.as_str()) {
                errors.push(format!(
                    "part_references_priora references unknown part {}",
                    link.step_product_id
                ));
            }
            if link.priora_snapshot_id != snapshot.snapshot_id {
                errors.push(format!(
                    "part_references_priora snapshot_id mismatch: expected {}, got {}",
                    snapshot.snapshot_id, link.priora_snapshot_id
                ));
            }
            if link.priora_node_id.is_empty() {
                errors.push("part_references_priora has an empty priora_node_id".into());
            }
        }
    }
    finish(errors)
}

pub(crate) fn load_and_validate_priora_bundle(
    mapping: &Mapping,
    base_dir: &Path,
    priora_bundle_dir: Option<&Path>,
) -> Result<Option<LoadedPrioraBundle>, String> {
    let Some(snapshot) = mapping.priora_snapshot.as_ref() else {
        if !mapping.part_references_priora.is_empty() {
            return Err(
                "mapping defines part_references_priora without priora_snapshot".to_string(),
            );
        }
        return Ok(None);
    };

    let bundle = match priora_bundle_dir {
        Some(dir) => load_priora_bundle_from_dir(dir)?,
        None => load_priora_bundle_from_files(
            &base_dir.join(&snapshot.manifest_file),
            &snapshot.manifest_file,
            &base_dir.join(&snapshot.attribution_file),
            &snapshot.attribution_file,
        )?,
    };

    let mut errors = Vec::new();
    if bundle.manifest.snapshot_id != snapshot.snapshot_id {
        errors.push(format!(
            "Priora snapshot_id mismatch: mapping expects {}, bundle manifest has {}",
            snapshot.snapshot_id, bundle.manifest.snapshot_id
        ));
    }
    if priora_bundle_dir.is_none() {
        if let Some(expected) = snapshot.manifest_sha256.as_deref() {
            if bundle.manifest_source.sha256 != expected {
                errors.push(format!(
                    "Priora manifest sha256 mismatch for {}: mapping has {expected}, file has {}",
                    snapshot.manifest_file, bundle.manifest_source.sha256
                ));
            }
        }
        if let Some(expected) = snapshot.attribution_sha256.as_deref() {
            if bundle.attribution_source.sha256 != expected {
                errors.push(format!(
                    "Priora attribution sha256 mismatch for {}: mapping has {expected}, file has {}",
                    snapshot.attribution_file, bundle.attribution_source.sha256
                ));
            }
        }
    }

    let part_ids: BTreeSet<&str> = mapping
        .parts
        .iter()
        .map(|part| part.step_product_id.as_str())
        .collect();
    for link in &mapping.part_references_priora {
        if !part_ids.contains(link.step_product_id.as_str()) {
            errors.push(format!(
                "part_references_priora references unknown part {}",
                link.step_product_id
            ));
        }
        if link.priora_snapshot_id != snapshot.snapshot_id {
            errors.push(format!(
                "part_references_priora snapshot_id mismatch: expected {}, got {}",
                snapshot.snapshot_id, link.priora_snapshot_id
            ));
        }
        if !bundle.sources_by_id.contains_key(&link.priora_node_id) {
            errors.push(format!(
                "part_references_priora references unknown Priora node_id {} in snapshot {}",
                link.priora_node_id, bundle.manifest.snapshot_id
            ));
        }
    }

    finish(errors)?;
    Ok(Some(bundle))
}

pub fn validate_priora_mapping(
    mapping: &Mapping,
    base_dir: &Path,
    priora_bundle_dir: Option<&Path>,
) -> Result<(), String> {
    load_and_validate_priora_bundle(mapping, base_dir, priora_bundle_dir).map(|_| ())
}

fn arg(entity: &StepEntity, index: usize) -> &str {
    entity
        .arguments
        .get(index)
        .map(|value| value.trim())
        .unwrap_or("")
}

/// Check PRODUCT -> PRODUCT_DEFINITION_FORMATION -> PRODUCT_DEFINITION ->
/// NEXT_ASSEMBLY_USAGE_OCCURRENCE for one mapped part, where the usage
/// occurrence relates the part definition to the assembly definition.
fn check_part_chain(
    entities: &[StepEntity],
    part: &crate::model::PartMapping,
    assembly_definition: &str,
    errors: &mut Vec<String>,
) {
    let find = |name: &str, kind: &str| {
        entities
            .iter()
            .find(|entity| entity.instance_name == name && entity.kind == kind)
    };
    let label = &part.step_product_id;
    let Some(product) = find(&part.step_product_entity, "PRODUCT") else {
        errors.push(format!(
            "part {label}: {} is not a PRODUCT entity",
            part.step_product_entity
        ));
        return;
    };
    if arg(product, 0).trim_matches('\'') != label.as_str() {
        errors.push(format!(
            "part {label}: PRODUCT {} has a different id",
            part.step_product_entity
        ));
    }
    let Some(definition) = find(&part.step_product_definition_entity, "PRODUCT_DEFINITION") else {
        errors.push(format!(
            "part {label}: {} is not a PRODUCT_DEFINITION entity",
            part.step_product_definition_entity
        ));
        return;
    };
    let formation_name = arg(definition, 2);
    let formation_links_product = entities.iter().any(|entity| {
        entity.instance_name == formation_name
            && entity.kind == "PRODUCT_DEFINITION_FORMATION"
            && arg(entity, 2) == part.step_product_entity
    });
    if !formation_links_product {
        errors.push(format!(
            "part {label}: {} is not linked through a PRODUCT_DEFINITION_FORMATION to {}",
            part.step_product_definition_entity, part.step_product_entity
        ));
    }
    let Some(usage) = find(
        &part.step_assembly_usage_entity,
        "NEXT_ASSEMBLY_USAGE_OCCURRENCE",
    ) else {
        errors.push(format!(
            "part {label}: {} is not a NEXT_ASSEMBLY_USAGE_OCCURRENCE entity",
            part.step_assembly_usage_entity
        ));
        return;
    };
    if arg(usage, 3) != assembly_definition || arg(usage, 4) != part.step_product_definition_entity
    {
        errors.push(format!(
            "part {label}: {} does not link assembly definition {assembly_definition} to {}",
            part.step_assembly_usage_entity, part.step_product_definition_entity
        ));
    }
}
