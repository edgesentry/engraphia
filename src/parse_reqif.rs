use crate::records::{read_text_with_provenance, RequirementRecord};
use reqrs::model::{AttributeDefinition, AttributeValue};
use reqrs::ReqIfParser;
use std::collections::BTreeMap;
use std::path::Path;

fn attribute_definition_long_name(definition: &AttributeDefinition) -> Option<&str> {
    match definition {
        AttributeDefinition::String(value) => value.common.long_name.as_deref(),
        AttributeDefinition::Boolean(value) => value.common.long_name.as_deref(),
        AttributeDefinition::Integer(value) => value.common.long_name.as_deref(),
        AttributeDefinition::Real(value) => value.common.long_name.as_deref(),
        AttributeDefinition::Date(value) => value.common.long_name.as_deref(),
        AttributeDefinition::Xhtml(value) => value.common.long_name.as_deref(),
        AttributeDefinition::Enumeration(value) => value.common.long_name.as_deref(),
    }
}

pub fn parse_reqif_records(
    base_dir: &Path,
    relative_path: &str,
) -> Result<Vec<RequirementRecord>, String> {
    let (text, source) = read_text_with_provenance(base_dir, relative_path)?;
    let bundle = ReqIfParser::parse_str(&text)
        .map_err(|error| format!("{relative_path}: cannot parse ReqIF XML: {error}"))?;
    let content = bundle
        .core_content
        .as_ref()
        .and_then(|core| core.req_if_content.as_ref())
        .ok_or_else(|| format!("{relative_path}: missing CORE-CONTENT/REQ-IF-CONTENT"))?;
    let objects = content
        .spec_objects
        .as_ref()
        .ok_or_else(|| format!("{relative_path}: missing SPEC-OBJECTS"))?;
    if objects.is_empty() {
        return Err(format!("{relative_path}: SPEC-OBJECTS is empty"));
    }

    let mut records = Vec::new();
    for object in objects {
        let identifier = object.identifier.as_str().to_string();
        let object_type = bundle
            .get_spec_object_type_by_ref(&object.spec_object_type)
            .ok_or_else(|| {
                format!(
                    "{relative_path}: SPEC-OBJECT {identifier} references an unknown SPEC-OBJECT-TYPE"
                )
            })?;
        let mut definition_names = BTreeMap::new();
        if let Some(definitions) = &object_type.common.spec_attributes {
            for definition in definitions {
                if let Some(long_name) = attribute_definition_long_name(definition) {
                    definition_names.insert(
                        definition.identifier().as_str().to_string(),
                        long_name.to_string(),
                    );
                }
            }
        }

        let mut text = None;
        let mut threshold = None;
        for attribute in &object.attributes {
            let definition_name = definition_names
                .get(attribute.definition_ref().as_str())
                .map(String::as_str);
            match (attribute, definition_name) {
                (AttributeValue::String(value), Some("ReqIF.Text")) => {
                    text = Some(value.value.clone());
                }
                (AttributeValue::Real(value), Some("MaxDisplacementMm")) => {
                    threshold = Some(value.value.parse::<f64>().map_err(|error| {
                        format!(
                            "{relative_path}: MaxDisplacementMm of {identifier} is not numeric: {error}"
                        )
                    })?);
                }
                _ => {}
            }
        }
        let text = text
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| {
                format!("{relative_path}: SPEC-OBJECT {identifier} has no ReqIF.Text value")
            })?;
        records.push(RequirementRecord {
            identifier,
            text,
            threshold_value: threshold,
            threshold_unit: None,
            threshold_operator: None,
            threshold_min: None,
            threshold_max: None,
            source: source.clone(),
        });
    }
    Ok(records)
}
