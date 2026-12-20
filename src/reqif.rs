use crate::common::finish;
use crate::model::{ReqIfRealValue, ReqIfSpecObject, ReqIfStringValue};
use std::collections::BTreeMap;

/// Read attribute NAME from an opening tag. The name must start after ASCII
/// whitespace, so FOO-IDENTIFIER does not match a lookup for IDENTIFIER.
fn xml_attribute(tag: &str, name: &str) -> Option<String> {
    let needle = format!("{name}=\"");
    let mut offset = 0;
    while let Some(relative) = tag[offset..].find(&needle) {
        let start = offset + relative;
        let preceded_by_space = tag[..start]
            .chars()
            .next_back()
            .is_some_and(|c| c.is_ascii_whitespace());
        if preceded_by_space {
            let remainder = &tag[start + needle.len()..];
            let end = remainder.find('"')?;
            return Some(remainder[..end].to_string());
        }
        offset = start + needle.len();
    }
    None
}

fn xml_element_text(text: &str, tag_name: &str) -> Option<String> {
    let open = format!("<{tag_name}>");
    let close = format!("</{tag_name}>");
    let start = text.find(&open)? + open.len();
    let end = text[start..].find(&close)? + start;
    Some(text[start..end].trim().to_string())
}

fn scan_attribute_definitions(xml: &str, tag_name: &str) -> BTreeMap<String, String> {
    let needle = format!("<{tag_name} ");
    let mut definitions = BTreeMap::new();
    let mut cursor = 0;
    while let Some(relative_start) = xml[cursor..].find(&needle) {
        let start = cursor + relative_start;
        let Some(tag_end) = xml[start..].find('>') else {
            break;
        };
        let open_tag = &xml[start..start + tag_end];
        if let (Some(identifier), Some(long_name)) = (
            xml_attribute(open_tag, "IDENTIFIER"),
            xml_attribute(open_tag, "LONG-NAME"),
        ) {
            definitions.insert(identifier, long_name);
        }
        cursor = start + tag_end + 1;
    }
    definitions
}

fn raw_attribute_values(block: &str, value_tag: &str, ref_tag: &str) -> Vec<(String, String)> {
    let needle = format!("<{value_tag} ");
    let close_tag = format!("</{value_tag}>");
    let mut values = Vec::new();
    let mut cursor = 0;
    while let Some(relative_start) = block[cursor..].find(&needle) {
        let start = cursor + relative_start;
        let Some(relative_end) = block[start..].find(&close_tag) else {
            break;
        };
        let end = start + relative_end + close_tag.len();
        let segment = &block[start..end];
        let Some(open_end) = segment.find('>') else {
            break;
        };
        let value = xml_attribute(&segment[..open_end], "THE-VALUE").unwrap_or_default();
        let definition_ref = xml_element_text(segment, ref_tag).unwrap_or_default();
        values.push((value, definition_ref));
        cursor = end;
    }
    values
}

pub fn parse_reqif_spec_objects(xml: &str) -> Vec<ReqIfSpecObject> {
    let string_definitions = scan_attribute_definitions(xml, "ATTRIBUTE-DEFINITION-STRING");
    let real_definitions = scan_attribute_definitions(xml, "ATTRIBUTE-DEFINITION-REAL");
    let mut objects = Vec::new();
    let mut cursor = 0;
    while let Some(relative_start) = xml[cursor..].find("<SPEC-OBJECT ") {
        let start = cursor + relative_start;
        let Some(relative_end) = xml[start..].find("</SPEC-OBJECT>") else {
            break;
        };
        let end = start + relative_end + "</SPEC-OBJECT>".len();
        let block = &xml[start..end];
        let open_end = block.find('>').unwrap_or(block.len());
        let identifier = xml_attribute(&block[..open_end], "IDENTIFIER").unwrap_or_default();
        let string_values = raw_attribute_values(
            block,
            "ATTRIBUTE-VALUE-STRING",
            "ATTRIBUTE-DEFINITION-STRING-REF",
        )
        .into_iter()
        .map(|(value, definition_ref)| ReqIfStringValue {
            value,
            definition_name: string_definitions.get(&definition_ref).cloned(),
            definition_ref,
        })
        .collect();
        let real_values = raw_attribute_values(
            block,
            "ATTRIBUTE-VALUE-REAL",
            "ATTRIBUTE-DEFINITION-REAL-REF",
        )
        .into_iter()
        .map(|(text, definition_ref)| ReqIfRealValue {
            numeric_value: text.parse::<f64>().ok(),
            text,
            definition_name: real_definitions.get(&definition_ref).cloned(),
            definition_ref,
        })
        .collect();
        objects.push(ReqIfSpecObject {
            identifier,
            string_values,
            real_values,
        });
        cursor = end;
    }
    objects
}

pub fn validate_reqif_document(xml: &str) -> Result<(), String> {
    let objects = parse_reqif_spec_objects(xml);
    let mut errors = Vec::new();
    if objects.len() < 3 {
        errors.push(format!(
            "ReqIF has {} SPEC-OBJECT elements; at least 3 are required",
            objects.len()
        ));
    }
    for (index, object) in objects.iter().enumerate() {
        if object.identifier.is_empty() {
            errors.push(format!("SPEC-OBJECT {index} has no IDENTIFIER"));
        }
        let has_text = object.string_values.iter().any(|value| {
            value.definition_name.as_deref() == Some("ReqIF.Text") && !value.value.trim().is_empty()
        });
        if !has_text {
            errors.push(format!(
                "SPEC-OBJECT {} has no non-empty ReqIF.Text string value",
                object.identifier
            ));
        }
    }
    let threshold_count = objects
        .iter()
        .filter(|object| {
            object.real_values.iter().any(|value| {
                value.definition_name.as_deref() == Some("MaxDisplacementMm")
                    && value.numeric_value.is_some()
            })
        })
        .count();
    if threshold_count < 2 {
        errors.push(format!(
            "ReqIF has {threshold_count} requirements with numeric MaxDisplacementMm; at least 2 are required"
        ));
    }
    finish(errors)
}

#[cfg(test)]
mod tests {
    use super::xml_attribute;

    #[test]
    fn attribute_lookup_requires_whitespace_before_name() {
        let tag =
            "<SPEC-OBJECT FOO-IDENTIFIER=\"WRONG\" IDENTIFIER=\"ENG-REQ-001\" LONG-NAME=\"x\"";
        assert_eq!(
            xml_attribute(tag, "IDENTIFIER").as_deref(),
            Some("ENG-REQ-001")
        );
        assert_eq!(xml_attribute(tag, "LONG-NAME").as_deref(), Some("x"));
        let only_suffixed = "<SPEC-OBJECT FOO-IDENTIFIER=\"WRONG\">";
        assert_eq!(xml_attribute(only_suffixed, "IDENTIFIER"), None);
    }
}
