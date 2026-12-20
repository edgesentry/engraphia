use crate::common::{finish, parse_mapping_value};
use crate::model::StepEntity;
use serde_json::Value;
use std::collections::BTreeSet;

fn split_step_arguments(input: &str) -> Vec<String> {
    let mut arguments = Vec::new();
    let mut current = String::new();
    let mut depth = 0usize;
    let mut in_string = false;
    let mut chars = input.chars().peekable();
    while let Some(character) = chars.next() {
        if character == '\'' {
            current.push(character);
            if in_string && chars.peek() == Some(&'\'') {
                if let Some(escaped) = chars.next() {
                    current.push(escaped);
                }
            } else {
                in_string = !in_string;
            }
            continue;
        }
        if !in_string {
            match character {
                '(' => depth += 1,
                ')' => depth = depth.saturating_sub(1),
                ',' if depth == 0 => {
                    arguments.push(current.trim().to_string());
                    current.clear();
                    continue;
                }
                _ => {}
            }
        }
        current.push(character);
    }
    arguments.push(current.trim().to_string());
    arguments
}

fn parse_step_entity_line(line: &str) -> Option<StepEntity> {
    let trimmed = line.trim_start();
    if !trimmed.starts_with('#') {
        return None;
    }
    let equals = trimmed.find('=')?;
    let instance_name = trimmed[..equals].trim().to_string();
    if instance_name.len() < 2 || !instance_name[1..].chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let remainder = trimmed[equals + 1..].trim();
    let open = remainder.find('(')?;
    let kind = remainder[..open].trim().to_string();
    if kind.is_empty() || !kind.chars().all(|c| c.is_ascii_uppercase() || c == '_') {
        return None;
    }
    let close = remainder.rfind(')')?;
    if close <= open {
        return None;
    }
    Some(StepEntity {
        instance_name,
        kind,
        arguments: split_step_arguments(&remainder[open + 1..close]),
        line: trimmed.to_string(),
    })
}

pub fn parse_step_entities(text: &str) -> Vec<StepEntity> {
    text.lines().filter_map(parse_step_entity_line).collect()
}

fn step_argument_text(argument: &str) -> &str {
    let trimmed = argument.trim();
    trimmed
        .strip_prefix('\'')
        .and_then(|inner| inner.strip_suffix('\''))
        .unwrap_or(trimmed)
}

pub fn validate_step_document(text: &str, mapping_value: &Value) -> Result<(), String> {
    let mapping = parse_mapping_value(mapping_value)?;
    let mut errors = Vec::new();
    if !text.starts_with("ISO-10303-21;") {
        errors.push("STEP file does not start with ISO-10303-21;".to_string());
    }
    let schema_is_ap242 = text
        .lines()
        .any(|line| line.contains("FILE_SCHEMA") && line.contains("AP242"));
    if !schema_is_ap242 {
        errors.push("STEP FILE_SCHEMA does not contain AP242".to_string());
    }
    for keyword in [
        "PRODUCT",
        "PRODUCT_DEFINITION_FORMATION",
        "PRODUCT_DEFINITION",
        "NEXT_ASSEMBLY_USAGE_OCCURRENCE",
    ] {
        if !text.contains(keyword) {
            errors.push(format!("STEP file does not contain {keyword}"));
        }
    }
    let entities = parse_step_entities(text);
    let product = entities.iter().find(|entity| {
        entity.instance_name == mapping.assembly.step_product_entity && entity.kind == "PRODUCT"
    });
    if let Some(product) = product {
        if product
            .arguments
            .first()
            .map(|argument| step_argument_text(argument))
            != Some(mapping.assembly.step_product_id.as_str())
        {
            errors.push(format!(
                "assembly PRODUCT {} does not contain id {}",
                mapping.assembly.step_product_entity, mapping.assembly.step_product_id
            ));
        }
    } else {
        errors.push(format!(
            "assembly PRODUCT entity {} is missing",
            mapping.assembly.step_product_entity
        ));
    }
    let definition = entities.iter().find(|entity| {
        entity.instance_name == mapping.assembly.step_product_definition_entity
            && entity.kind == "PRODUCT_DEFINITION"
    });
    if let Some(definition) = definition {
        let formation_name = definition
            .arguments
            .get(2)
            .map(String::as_str)
            .unwrap_or("");
        let formation = entities.iter().find(|entity| {
            entity.instance_name == formation_name && entity.kind == "PRODUCT_DEFINITION_FORMATION"
        });
        let formation_belongs_to_product = formation.is_some_and(|entity| {
            entity.arguments.get(2).map(String::as_str)
                == Some(mapping.assembly.step_product_entity.as_str())
        });
        if !formation_belongs_to_product {
            errors.push(format!(
                "{} is not linked through a formation to {}",
                mapping.assembly.step_product_definition_entity,
                mapping.assembly.step_product_entity
            ));
        }
    } else {
        errors.push(format!(
            "assembly PRODUCT_DEFINITION entity {} is missing",
            mapping.assembly.step_product_definition_entity
        ));
    }
    let related_definitions: BTreeSet<&str> = entities
        .iter()
        .filter(|entity| {
            entity.kind == "NEXT_ASSEMBLY_USAGE_OCCURRENCE"
                && entity.arguments.get(3).map(String::as_str)
                    == Some(mapping.assembly.step_product_definition_entity.as_str())
        })
        .filter_map(|entity| entity.arguments.get(4).map(String::as_str))
        .collect();
    if related_definitions.len() < 2 {
        errors.push(format!(
            "assembly {} has {} distinct related part definitions; at least 2 are required",
            mapping.assembly.step_product_id,
            related_definitions.len()
        ));
    }
    let part_definition_names: BTreeSet<&str> = mapping
        .parts
        .iter()
        .map(|part| part.step_product_definition_entity.as_str())
        .collect();
    let has_part_property = entities.iter().any(|entity| {
        entity.kind == "PROPERTY_DEFINITION"
            && entity
                .arguments
                .get(2)
                .is_some_and(|target| part_definition_names.contains(target.trim()))
    });
    let has_descriptive_item = entities
        .iter()
        .any(|entity| entity.kind == "DESCRIPTIVE_REPRESENTATION_ITEM");
    if !has_part_property || !has_descriptive_item {
        errors.push("STEP part attributes are missing".to_string());
    }
    finish(errors)
}
