//! Minimal QIF (ISO 23952:2020) XML subset parser for Plans, Results, Characteristics, and QPId.
//!
//! Supported subset:
//! - Root `<QIFDocument>` with required `<QPId>` UUID
//! - `<Characteristics>` -> `<CharacteristicDefinitions>` / `<CharacteristicItems>`
//!   with `id`, `<QPId>`, `<Name>`, `<NominalValue>`, `<UnitName>`, optional `<LowerTolerance>` / `<UpperTolerance>`
//! - `<Plan>` -> `<MeasurementPlan>` with `id`, `<QPId>`, `<Name>`, `<CharacteristicItemId>` references
//! - `<Results>` -> `<MeasurementResultsSet>` -> `<MeasurementResults>` -> `<MeasuredCharacteristics>`
//!   -> `<CharacteristicMeasurement>` with `id`, `<QPId>`, `<CharacteristicItemId>`, `<Value>`, `<UnitName>`, optional `<Status>`
//!
//! Missing required elements, invalid UUIDs, duplicate IDs, unresolved references,
//! and unknown UCUM unit codes return explicit errors.

use crate::units::{parse_ucum_unit, UcumUnit};
use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Classification distinguishing PMI-definition-only QIF documents from
/// inspection-results QIF documents.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QifDocumentKind {
    PmiDefinitionsOnly,
    InspectionResults,
}

/// Parsed minimal QIF document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QifDocument {
    pub qpid: String,
    pub document_kind: QifDocumentKind,
    pub pmi_definitions: Vec<crate::qif_pmi::QifPmiDefinition>,
    pub characteristic_definitions: Vec<QifCharacteristicDefinition>,
    pub characteristic_items: Vec<QifCharacteristicItem>,
    pub plans: Vec<QifMeasurementPlan>,
    pub measurements: Vec<QifCharacteristicMeasurement>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QifCharacteristicDefinition {
    pub id: String,
    pub name: String,
    pub unit: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QifCharacteristicItem {
    pub id: String,
    pub qpid: String,
    pub name: String,
    pub characteristic_definition_id: Option<String>,
    pub nominal_value: f64,
    pub nominal_unit: String,
    pub lower_tolerance: Option<f64>,
    pub upper_tolerance: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QifMeasurementPlan {
    pub id: String,
    pub qpid: String,
    pub name: String,
    pub characteristic_item_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QifCharacteristicMeasurement {
    pub id: String,
    pub qpid: String,
    pub characteristic_item_id: String,
    pub measured_value: f64,
    pub measured_unit: String,
    pub status: Option<String>,
}

/// Validate a canonical UUID string (8-4-4-4-12 hexadecimal digits).
pub fn is_valid_uuid(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    if bytes.len() != 36 {
        return false;
    }
    for (index, &byte) in bytes.iter().enumerate() {
        match index {
            8 | 13 | 18 | 23 => {
                if byte != b'-' {
                    return false;
                }
            }
            _ => {
                if !byte.is_ascii_hexdigit() {
                    return false;
                }
            }
        }
    }
    true
}

fn require_uuid(raw: Option<String>, context: &str) -> Result<String, String> {
    let value = raw
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("QIF {context} is missing required <QPId>"))?;
    if !is_valid_uuid(&value) {
        return Err(format!("QIF {context} has invalid QPId UUID '{value}'"));
    }
    Ok(value)
}

fn require_finite(raw: Option<String>, context: &str, field: &str) -> Result<f64, String> {
    let text = raw
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("QIF {context} is missing required <{field}>"))?;
    let value = text
        .parse::<f64>()
        .map_err(|error| format!("QIF {context} <{field}> '{text}' is not numeric: {error}"))?;
    if !value.is_finite() {
        return Err(format!("QIF {context} <{field}> is not finite"));
    }
    Ok(value)
}

fn optional_finite(raw: Option<String>, context: &str, field: &str) -> Result<Option<f64>, String> {
    let Some(text) = raw.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let value = text
        .parse::<f64>()
        .map_err(|error| format!("QIF {context} <{field}> '{text}' is not numeric: {error}"))?;
    if !value.is_finite() {
        return Err(format!("QIF {context} <{field}> is not finite"));
    }
    Ok(Some(value))
}

fn require_unit(raw: Option<String>, context: &str) -> Result<UcumUnit, String> {
    let text = raw
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("QIF {context} is missing required <UnitName>"))?;
    parse_ucum_unit(&text).map_err(|error| format!("QIF {context}: {error}"))
}

fn local_name(raw: &[u8]) -> String {
    let text = std::str::from_utf8(raw).unwrap_or("");
    text.rsplit_once(':')
        .map_or(text, |(_, local)| local)
        .to_string()
}

fn id_attribute(event: &BytesStart<'_>, context: &str) -> Result<String, String> {
    for attr in event.attributes() {
        let attr =
            attr.map_err(|error| format!("QIF {context} has malformed attribute: {error}"))?;
        if attr.key.as_ref() == b"id" {
            let value = attr
                .unescape_value()
                .map_err(|error| format!("QIF {context} has invalid id attribute: {error}"))?
                .trim()
                .to_string();
            if value.is_empty() {
                return Err(format!("QIF {context} has empty id attribute"));
            }
            return Ok(value);
        }
    }
    Err(format!("QIF {context} is missing required id attribute"))
}

#[derive(Default)]
struct RawDefinition {
    id: String,
    name: Option<String>,
    unit: Option<String>,
}

#[derive(Default)]
struct RawItem {
    id: String,
    qpid: Option<String>,
    name: Option<String>,
    definition_id: Option<String>,
    nominal_value: Option<String>,
    unit: Option<String>,
    lower_tolerance: Option<String>,
    upper_tolerance: Option<String>,
}

#[derive(Default)]
struct RawPlan {
    id: String,
    qpid: Option<String>,
    name: Option<String>,
    characteristic_item_ids: Vec<String>,
}

#[derive(Default)]
struct RawMeasurement {
    id: String,
    qpid: Option<String>,
    characteristic_item_id: Option<String>,
    measured_value: Option<String>,
    unit: Option<String>,
    status: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Root,
    CharacteristicDefinition,
    CharacteristicItem,
    MeasurementPlan,
    CharacteristicMeasurement,
}

/// Parse and strictly validate a minimal QIF XML document string.
pub fn parse_qif_document(xml: &str) -> Result<QifDocument, String> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);

    let mut stack: Vec<String> = Vec::new();
    let mut saw_root = false;
    let mut doc_qpid: Option<String> = None;
    let mut section = Section::Root;
    let mut section_depth: usize = 0;

    let mut raw_defs: Vec<RawDefinition> = Vec::new();
    let mut raw_items: Vec<RawItem> = Vec::new();
    let mut raw_plans: Vec<RawPlan> = Vec::new();
    let mut raw_measurements: Vec<RawMeasurement> = Vec::new();

    let mut cur_def: Option<RawDefinition> = None;
    let mut cur_item: Option<RawItem> = None;
    let mut cur_plan: Option<RawPlan> = None;
    let mut cur_meas: Option<RawMeasurement> = None;

    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(event)) => {
                let name = local_name(event.name().as_ref());
                if stack.is_empty() {
                    if name != "QIFDocument" {
                        return Err(format!(
                            "QIF root element must be <QIFDocument>, found <{name}>"
                        ));
                    }
                    saw_root = true;
                }
                stack.push(name.clone());
                let depth = stack.len();
                if section == Section::Root {
                    match name.as_str() {
                        "CharacteristicDefinition" => {
                            let id = id_attribute(&event, "CharacteristicDefinition")?;
                            cur_def = Some(RawDefinition {
                                id,
                                ..Default::default()
                            });
                            section = Section::CharacteristicDefinition;
                            section_depth = depth;
                        }
                        "CharacteristicItem" => {
                            let id = id_attribute(&event, "CharacteristicItem")?;
                            cur_item = Some(RawItem {
                                id,
                                ..Default::default()
                            });
                            section = Section::CharacteristicItem;
                            section_depth = depth;
                        }
                        "MeasurementPlan" => {
                            let id = id_attribute(&event, "MeasurementPlan")?;
                            cur_plan = Some(RawPlan {
                                id,
                                ..Default::default()
                            });
                            section = Section::MeasurementPlan;
                            section_depth = depth;
                        }
                        "CharacteristicMeasurement" => {
                            let id = id_attribute(&event, "CharacteristicMeasurement")?;
                            cur_meas = Some(RawMeasurement {
                                id,
                                ..Default::default()
                            });
                            section = Section::CharacteristicMeasurement;
                            section_depth = depth;
                        }
                        _ => {}
                    }
                }
            }
            Ok(Event::Empty(event)) => {
                let name = local_name(event.name().as_ref());
                if stack.is_empty() && name != "QIFDocument" {
                    return Err(format!(
                        "QIF root element must be <QIFDocument>, found <{name}>"
                    ));
                }
            }
            Ok(Event::Text(event)) => {
                let text = event
                    .unescape()
                    .map_err(|error| format!("QIF XML text decode error: {error}"))?
                    .trim()
                    .to_string();
                if text.is_empty() {
                    buf.clear();
                    continue;
                }
                let Some(current_tag) = stack.last().map(String::as_str) else {
                    buf.clear();
                    continue;
                };
                match section {
                    Section::Root => {
                        if current_tag == "QPId" && stack.len() == 2 {
                            doc_qpid = Some(text);
                        }
                    }
                    Section::CharacteristicDefinition => {
                        if let Some(def) = cur_def.as_mut() {
                            match current_tag {
                                "Name" => def.name = Some(text),
                                "UnitName" => def.unit = Some(text),
                                _ => {}
                            }
                        }
                    }
                    Section::CharacteristicItem => {
                        if let Some(item) = cur_item.as_mut() {
                            match current_tag {
                                "QPId" => item.qpid = Some(text),
                                "Name" => item.name = Some(text),
                                "CharacteristicDefinitionId" => item.definition_id = Some(text),
                                "NominalValue" => item.nominal_value = Some(text),
                                "UnitName" => item.unit = Some(text),
                                "LowerTolerance" => item.lower_tolerance = Some(text),
                                "UpperTolerance" => item.upper_tolerance = Some(text),
                                _ => {}
                            }
                        }
                    }
                    Section::MeasurementPlan => {
                        if let Some(plan) = cur_plan.as_mut() {
                            match current_tag {
                                "QPId" => plan.qpid = Some(text),
                                "Name" => plan.name = Some(text),
                                "CharacteristicItemId" => plan.characteristic_item_ids.push(text),
                                _ => {}
                            }
                        }
                    }
                    Section::CharacteristicMeasurement => {
                        if let Some(meas) = cur_meas.as_mut() {
                            match current_tag {
                                "QPId" => meas.qpid = Some(text),
                                "CharacteristicItemId" => meas.characteristic_item_id = Some(text),
                                "Value" => meas.measured_value = Some(text),
                                "UnitName" => meas.unit = Some(text),
                                "Status" => meas.status = Some(text),
                                _ => {}
                            }
                        }
                    }
                }
            }
            Ok(Event::End(event)) => {
                let name = local_name(event.name().as_ref());
                let depth = stack.len();
                if section != Section::Root && depth == section_depth {
                    match section {
                        Section::CharacteristicDefinition => {
                            if let Some(def) = cur_def.take() {
                                raw_defs.push(def);
                            }
                        }
                        Section::CharacteristicItem => {
                            if let Some(item) = cur_item.take() {
                                raw_items.push(item);
                            }
                        }
                        Section::MeasurementPlan => {
                            if let Some(plan) = cur_plan.take() {
                                raw_plans.push(plan);
                            }
                        }
                        Section::CharacteristicMeasurement => {
                            if let Some(meas) = cur_meas.take() {
                                raw_measurements.push(meas);
                            }
                        }
                        Section::Root => {}
                    }
                    section = Section::Root;
                    section_depth = 0;
                }
                if let Some(expected) = stack.pop() {
                    if expected != name {
                        return Err(format!(
                            "QIF XML mismatched closing tag </{name}>, expected </{expected}>"
                        ));
                    }
                }
            }
            Ok(Event::Eof) => break,
            Err(error) => {
                return Err(format!("QIF XML syntax error: {error}"));
            }
            _ => {}
        }
        buf.clear();
    }

    if !saw_root {
        return Err("QIF document is empty or missing <QIFDocument>".to_string());
    }
    let qpid = require_uuid(doc_qpid, "QIFDocument")?;

    let mut seen_qpids = BTreeSet::new();
    seen_qpids.insert(qpid.clone());

    let mut def_map = BTreeMap::new();
    let mut characteristic_definitions = Vec::new();
    for raw in raw_defs {
        let ctx = format!("CharacteristicDefinition '{}'", raw.id);
        let name = raw
            .name
            .filter(|s| !s.is_empty())
            .ok_or_else(|| format!("QIF {ctx} is missing required <Name>"))?;
        let unit = match raw.unit {
            Some(ref u) => Some(
                parse_ucum_unit(u)
                    .map_err(|error| format!("QIF {ctx}: {error}"))?
                    .code()
                    .to_string(),
            ),
            None => None,
        };
        if def_map.insert(raw.id.clone(), unit.clone()).is_some() {
            return Err(format!(
                "QIF duplicate CharacteristicDefinition id '{}'",
                raw.id
            ));
        }
        characteristic_definitions.push(QifCharacteristicDefinition {
            id: raw.id,
            name,
            unit,
        });
    }

    let mut item_ids = BTreeSet::new();
    let mut characteristic_items = Vec::new();
    for raw in raw_items {
        let ctx = format!("CharacteristicItem '{}'", raw.id);
        if !item_ids.insert(raw.id.clone()) {
            return Err(format!("QIF duplicate CharacteristicItem id '{}'", raw.id));
        }
        let item_qpid = require_uuid(raw.qpid, &ctx)?;
        if !seen_qpids.insert(item_qpid.clone()) {
            return Err(format!("QIF duplicate QPId '{item_qpid}' in {ctx}"));
        }
        let name = raw
            .name
            .filter(|s| !s.is_empty())
            .ok_or_else(|| format!("QIF {ctx} is missing required <Name>"))?;
        if let Some(ref def_id) = raw.definition_id {
            if !def_map.contains_key(def_id) {
                return Err(format!(
                    "QIF {ctx} references unknown CharacteristicDefinitionId '{def_id}'"
                ));
            }
        }
        let nominal_value = require_finite(raw.nominal_value, &ctx, "NominalValue")?;
        let unit = if let Some(u) = raw.unit {
            require_unit(Some(u), &ctx)?
        } else if let Some(def_unit) = raw
            .definition_id
            .as_ref()
            .and_then(|id| def_map.get(id))
            .and_then(Option::as_deref)
        {
            parse_ucum_unit(def_unit).map_err(|error| format!("QIF {ctx}: {error}"))?
        } else {
            return Err(format!("QIF {ctx} is missing required <UnitName>"));
        };
        let lower_tolerance = optional_finite(raw.lower_tolerance, &ctx, "LowerTolerance")?;
        let upper_tolerance = optional_finite(raw.upper_tolerance, &ctx, "UpperTolerance")?;
        characteristic_items.push(QifCharacteristicItem {
            id: raw.id,
            qpid: item_qpid,
            name,
            characteristic_definition_id: raw.definition_id,
            nominal_value,
            nominal_unit: unit.code().to_string(),
            lower_tolerance,
            upper_tolerance,
        });
    }

    let mut plan_ids = BTreeSet::new();
    let mut plans = Vec::new();
    for raw in raw_plans {
        let ctx = format!("MeasurementPlan '{}'", raw.id);
        if !plan_ids.insert(raw.id.clone()) {
            return Err(format!("QIF duplicate MeasurementPlan id '{}'", raw.id));
        }
        let plan_qpid = require_uuid(raw.qpid, &ctx)?;
        if !seen_qpids.insert(plan_qpid.clone()) {
            return Err(format!("QIF duplicate QPId '{plan_qpid}' in {ctx}"));
        }
        let name = raw
            .name
            .filter(|s| !s.is_empty())
            .ok_or_else(|| format!("QIF {ctx} is missing required <Name>"))?;
        if raw.characteristic_item_ids.is_empty() {
            return Err(format!(
                "QIF {ctx} must reference at least one <CharacteristicItemId>"
            ));
        }
        for ref_id in &raw.characteristic_item_ids {
            if !item_ids.contains(ref_id) {
                return Err(format!(
                    "QIF {ctx} references unknown CharacteristicItemId '{ref_id}'"
                ));
            }
        }
        plans.push(QifMeasurementPlan {
            id: raw.id,
            qpid: plan_qpid,
            name,
            characteristic_item_ids: raw.characteristic_item_ids,
        });
    }

    let mut meas_ids = BTreeSet::new();
    let mut measurements = Vec::new();
    for raw in raw_measurements {
        let ctx = format!("CharacteristicMeasurement '{}'", raw.id);
        if !meas_ids.insert(raw.id.clone()) {
            return Err(format!(
                "QIF duplicate CharacteristicMeasurement id '{}'",
                raw.id
            ));
        }
        let meas_qpid = require_uuid(raw.qpid, &ctx)?;
        if !seen_qpids.insert(meas_qpid.clone()) {
            return Err(format!("QIF duplicate QPId '{meas_qpid}' in {ctx}"));
        }
        let item_id = raw
            .characteristic_item_id
            .filter(|s| !s.is_empty())
            .ok_or_else(|| format!("QIF {ctx} is missing required <CharacteristicItemId>"))?;
        if !item_ids.contains(&item_id) {
            return Err(format!(
                "QIF {ctx} references unknown CharacteristicItemId '{item_id}'"
            ));
        }
        let measured_value = require_finite(raw.measured_value, &ctx, "Value")?;
        let unit = require_unit(raw.unit, &ctx)?;
        measurements.push(QifCharacteristicMeasurement {
            id: raw.id,
            qpid: meas_qpid,
            characteristic_item_id: item_id,
            measured_value,
            measured_unit: unit.code().to_string(),
            status: raw.status.filter(|s| !s.is_empty()),
        });
    }

    let pmi_definitions = crate::qif_pmi::parse_qif_pmi_definitions(xml)?;
    if pmi_definitions.is_empty()
        && characteristic_definitions.is_empty()
        && characteristic_items.is_empty()
        && plans.is_empty()
        && measurements.is_empty()
    {
        return Err(
            "QIF document contains 0 definitions, 0 characteristics, 0 plans, and 0 results"
                .to_string(),
        );
    }
    let document_kind = if measurements.is_empty() && plans.is_empty() {
        QifDocumentKind::PmiDefinitionsOnly
    } else {
        QifDocumentKind::InspectionResults
    };

    Ok(QifDocument {
        qpid,
        document_kind,
        pmi_definitions,
        characteristic_definitions,
        characteristic_items,
        plans,
        measurements,
    })
}
