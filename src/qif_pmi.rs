//! QIF 3.0 PMI tolerance definition parser (`CharacteristicDefinitions` + `CharacteristicNominals`).
//!
//! Handles QIF 3.0 documents (such as NIST CTC-01) that publish PMI tolerance
//! definitions without physical inspection measurement results.

use crate::units::parse_ucum_unit;
use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// One QIF 3.0 PMI tolerance definition entry joined from
/// `<CharacteristicDefinitions>` and `<CharacteristicNominals>`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QifPmiDefinition {
    pub definition_id: String,
    pub nominal_id: Option<String>,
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
}

/// Normalize a QIF unit name to a validated UCUM unit code.
pub(crate) fn normalize_qif_unit(raw: &str, context: &str) -> Result<String, String> {
    let candidate = match raw.trim() {
        "degree" | "deg" => "deg",
        "radian" | "rad" => "rad",
        "meter" | "m" => "m",
        "millimeter" | "mm" => "mm",
        "micrometer" | "um" => "um",
        other => other,
    };
    parse_ucum_unit(candidate)
        .map(|unit| unit.code().to_string())
        .map_err(|error| format!("QIF {context}: {error}"))
}

fn local_name(raw: &[u8]) -> String {
    let text = std::str::from_utf8(raw).unwrap_or("");
    text.rsplit_once(':')
        .map_or(text, |(_, local)| local)
        .to_string()
}

fn attr_value(event: &BytesStart<'_>, target: &[u8]) -> Result<Option<String>, String> {
    for attr in event.attributes() {
        let attr = attr.map_err(|error| format!("QIF malformed attribute: {error}"))?;
        if attr.key.as_ref() == target {
            let value = attr
                .unescape_value()
                .map_err(|error| format!("QIF invalid attribute value: {error}"))?
                .trim()
                .to_string();
            return Ok((!value.is_empty()).then_some(value));
        }
    }
    Ok(None)
}

fn parse_finite(raw: &str, context: &str, field: &str) -> Result<f64, String> {
    let value = raw
        .trim()
        .parse::<f64>()
        .map_err(|error| format!("QIF {context} <{field}> '{raw}' is not numeric: {error}"))?;
    if !value.is_finite() {
        return Err(format!("QIF {context} <{field}> is not finite"));
    }
    Ok(value)
}

#[derive(Default)]
struct RawPmiDef {
    id: String,
    kind: String,
    tolerance_value: Option<String>,
    tolerance_value_unit: Option<String>,
    tolerance_min: Option<String>,
    tolerance_min_unit: Option<String>,
    tolerance_max: Option<String>,
    tolerance_max_unit: Option<String>,
    defined_as_limit: Option<String>,
}

#[derive(Default)]
struct RawPmiNominal {
    id: String,
    kind: String,
    definition_id: Option<String>,
    name: Option<String>,
    designator: Option<String>,
    target_value: Option<String>,
    target_unit: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ActiveSection {
    None,
    LinearUnit,
    AngularUnit,
    Definition,
    Nominal,
}

fn is_pmi_definition_tag(name: &str) -> bool {
    name.ends_with("CharacteristicDefinition") && name != "CharacteristicDefinition"
}

fn is_pmi_nominal_tag(name: &str) -> bool {
    name.ends_with("CharacteristicNominal")
}

/// Parse `<FileUnits>/<PrimaryUnits>`, `<CharacteristicDefinitions>`, and
/// `<CharacteristicNominals>` from a QIF 3.0 XML document.
pub(crate) fn parse_qif_pmi_definitions(xml: &str) -> Result<Vec<QifPmiDefinition>, String> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);

    let mut stack: Vec<String> = Vec::new();
    let mut section = ActiveSection::None;
    let mut section_depth: usize = 0;

    let mut primary_linear_unit: Option<String> = None;
    let mut primary_angular_unit: Option<String> = None;
    let mut cur_unit_attr: Option<String> = None;

    let mut raw_defs: Vec<RawPmiDef> = Vec::new();
    let mut raw_noms: Vec<RawPmiNominal> = Vec::new();
    let mut cur_def: Option<RawPmiDef> = None;
    let mut cur_nom: Option<RawPmiNominal> = None;

    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(event)) => {
                let name = local_name(event.name().as_ref());
                let parent = stack.last().cloned();
                let parent = parent.as_deref();
                stack.push(name.clone());
                let depth = stack.len();

                if section == ActiveSection::None {
                    if name == "LinearUnit" && parent == Some("PrimaryUnits") {
                        section = ActiveSection::LinearUnit;
                        section_depth = depth;
                    } else if name == "PMIAngularUnit" && parent == Some("PrimaryUnits") {
                        section = ActiveSection::AngularUnit;
                        section_depth = depth;
                    } else if is_pmi_definition_tag(&name)
                        && parent == Some("CharacteristicDefinitions")
                    {
                        let id = attr_value(&event, b"id")?.ok_or_else(|| {
                            format!("QIF {name} is missing required id attribute")
                        })?;
                        cur_def = Some(RawPmiDef {
                            id,
                            kind: name,
                            ..Default::default()
                        });
                        section = ActiveSection::Definition;
                        section_depth = depth;
                    } else if is_pmi_nominal_tag(&name) && parent == Some("CharacteristicNominals")
                    {
                        let id = attr_value(&event, b"id")?.ok_or_else(|| {
                            format!("QIF {name} is missing required id attribute")
                        })?;
                        cur_nom = Some(RawPmiNominal {
                            id,
                            kind: name,
                            ..Default::default()
                        });
                        section = ActiveSection::Nominal;
                        section_depth = depth;
                    }
                } else if matches!(
                    name.as_str(),
                    "ToleranceValue" | "MaxValue" | "MinValue" | "TargetValue"
                ) {
                    cur_unit_attr = attr_value(&event, b"linearUnit")?;
                    if cur_unit_attr.is_none() {
                        cur_unit_attr = attr_value(&event, b"angularUnit")?;
                    }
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
                let Some(tag) = stack.last().map(String::as_str) else {
                    buf.clear();
                    continue;
                };
                match section {
                    ActiveSection::None => {}
                    ActiveSection::LinearUnit => {
                        if tag == "UnitName" {
                            primary_linear_unit = Some(text);
                        }
                    }
                    ActiveSection::AngularUnit => {
                        if tag == "UnitName" {
                            primary_angular_unit = Some(text);
                        }
                    }
                    ActiveSection::Definition => {
                        if let Some(def) = cur_def.as_mut() {
                            match tag {
                                "ToleranceValue" => {
                                    def.tolerance_value = Some(text);
                                    def.tolerance_value_unit = cur_unit_attr.take();
                                }
                                "MaxValue" => {
                                    def.tolerance_max = Some(text);
                                    def.tolerance_max_unit = cur_unit_attr.take();
                                }
                                "MinValue" => {
                                    def.tolerance_min = Some(text);
                                    def.tolerance_min_unit = cur_unit_attr.take();
                                }
                                "DefinedAsLimit" => {
                                    def.defined_as_limit = Some(text);
                                }
                                _ => {}
                            }
                        }
                    }
                    ActiveSection::Nominal => {
                        if let Some(nom) = cur_nom.as_mut() {
                            match tag {
                                "CharacteristicDefinitionId" => nom.definition_id = Some(text),
                                "Name" => nom.name = Some(text),
                                "Designator" => nom.designator = Some(text),
                                "TargetValue" => {
                                    nom.target_value = Some(text);
                                    nom.target_unit = cur_unit_attr.take();
                                }
                                _ => {}
                            }
                        }
                    }
                }
            }
            Ok(Event::End(_)) => {
                let depth = stack.len();
                if section != ActiveSection::None && depth == section_depth {
                    match section {
                        ActiveSection::Definition => {
                            if let Some(def) = cur_def.take() {
                                raw_defs.push(def);
                            }
                        }
                        ActiveSection::Nominal => {
                            if let Some(nom) = cur_nom.take() {
                                raw_noms.push(nom);
                            }
                        }
                        ActiveSection::LinearUnit | ActiveSection::AngularUnit => {}
                        ActiveSection::None => {}
                    }
                    section = ActiveSection::None;
                    section_depth = 0;
                    cur_unit_attr = None;
                } else if matches!(
                    stack.last().map(String::as_str),
                    Some("ToleranceValue" | "MaxValue" | "MinValue" | "TargetValue")
                ) {
                    cur_unit_attr = None;
                }
                stack.pop();
            }
            Ok(Event::Eof) => break,
            Err(error) => return Err(format!("QIF XML syntax error: {error}")),
            _ => {}
        }
        buf.clear();
    }

    if raw_defs.is_empty() && raw_noms.is_empty() {
        return Ok(Vec::new());
    }

    let linear_fallback = primary_linear_unit
        .as_deref()
        .map(|u| normalize_qif_unit(u, "PrimaryUnits/LinearUnit"))
        .transpose()?;
    let angular_fallback = primary_angular_unit
        .as_deref()
        .map(|u| normalize_qif_unit(u, "PrimaryUnits/PMIAngularUnit"))
        .transpose()?;

    let mut def_map: BTreeMap<String, RawPmiDef> = BTreeMap::new();
    for def in raw_defs {
        let id = def.id.clone();
        if def_map.insert(id.clone(), def).is_some() {
            return Err(format!("QIF duplicate PMI definition id '{id}'"));
        }
    }

    let mut seen_nom_ids = BTreeSet::new();
    let mut matched_def_ids = BTreeSet::new();
    let mut out = Vec::new();

    for nom in raw_noms {
        if !seen_nom_ids.insert(nom.id.clone()) {
            return Err(format!("QIF duplicate PMI nominal id '{}'", nom.id));
        }
        let ctx = format!("PMI nominal '{}' ({})", nom.id, nom.kind);
        let def_id = nom
            .definition_id
            .filter(|s| !s.is_empty())
            .ok_or_else(|| format!("QIF {ctx} is missing <CharacteristicDefinitionId>"))?;
        let def = def_map.get(&def_id).ok_or_else(|| {
            format!("QIF {ctx} references unknown CharacteristicDefinitionId '{def_id}'")
        })?;
        matched_def_ids.insert(def_id.clone());

        let is_angle = def.kind.contains("Angle") || nom.kind.contains("Angle");
        let fallback_unit = if is_angle {
            angular_fallback.as_deref()
        } else {
            linear_fallback.as_deref()
        };

        let target_value = nom
            .target_value
            .as_deref()
            .map(|v| parse_finite(v, &ctx, "TargetValue"))
            .transpose()?;
        let target_unit = if target_value.is_some() {
            resolve_unit(nom.target_unit.as_deref(), fallback_unit, &ctx)?
        } else {
            None
        };

        let tolerance_value = def
            .tolerance_value
            .as_deref()
            .map(|v| parse_finite(v, &ctx, "ToleranceValue"))
            .transpose()?;
        let tolerance_min = def
            .tolerance_min
            .as_deref()
            .map(|v| parse_finite(v, &ctx, "MinValue"))
            .transpose()?;
        let tolerance_max = def
            .tolerance_max
            .as_deref()
            .map(|v| parse_finite(v, &ctx, "MaxValue"))
            .transpose()?;
        let raw_tol_unit = def
            .tolerance_value_unit
            .as_deref()
            .or(def.tolerance_max_unit.as_deref())
            .or(def.tolerance_min_unit.as_deref());
        let tolerance_unit =
            if tolerance_value.is_some() || tolerance_min.is_some() || tolerance_max.is_some() {
                resolve_unit(raw_tol_unit, fallback_unit, &ctx)?
            } else {
                None
            };
        let defined_as_limit = def
            .defined_as_limit
            .as_deref()
            .map(|raw| match raw.trim() {
                "true" | "1" => Ok(true),
                "false" | "0" => Ok(false),
                other => Err(format!(
                    "QIF {ctx} <DefinedAsLimit> '{other}' is not boolean"
                )),
            })
            .transpose()?;

        let name = nom
            .name
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("{}:{}", def.kind, def.id));

        out.push(QifPmiDefinition {
            definition_id: def.id.clone(),
            nominal_id: Some(nom.id),
            kind: def.kind.clone(),
            name,
            designator: nom.designator.filter(|s| !s.is_empty()),
            target_value,
            target_unit,
            tolerance_value,
            tolerance_min,
            tolerance_max,
            tolerance_unit,
            defined_as_limit,
        });
    }

    // Preserve any standalone PMI definition that has no nominal entry.
    for (id, def) in def_map {
        if matched_def_ids.contains(&id) {
            continue;
        }
        let ctx = format!("PMI definition '{}' ({})", def.id, def.kind);
        let fallback_unit = if def.kind.contains("Angle") {
            angular_fallback.as_deref()
        } else {
            linear_fallback.as_deref()
        };
        let tolerance_value = def
            .tolerance_value
            .as_deref()
            .map(|v| parse_finite(v, &ctx, "ToleranceValue"))
            .transpose()?;
        let tolerance_min = def
            .tolerance_min
            .as_deref()
            .map(|v| parse_finite(v, &ctx, "MinValue"))
            .transpose()?;
        let tolerance_max = def
            .tolerance_max
            .as_deref()
            .map(|v| parse_finite(v, &ctx, "MaxValue"))
            .transpose()?;
        let raw_tol_unit = def
            .tolerance_value_unit
            .as_deref()
            .or(def.tolerance_max_unit.as_deref())
            .or(def.tolerance_min_unit.as_deref());
        let tolerance_unit =
            if tolerance_value.is_some() || tolerance_min.is_some() || tolerance_max.is_some() {
                resolve_unit(raw_tol_unit, fallback_unit, &ctx)?
            } else {
                None
            };
        let defined_as_limit = def
            .defined_as_limit
            .as_deref()
            .map(|raw| match raw.trim() {
                "true" | "1" => Ok(true),
                "false" | "0" => Ok(false),
                other => Err(format!(
                    "QIF {ctx} <DefinedAsLimit> '{other}' is not boolean"
                )),
            })
            .transpose()?;
        out.push(QifPmiDefinition {
            definition_id: def.id.clone(),
            nominal_id: None,
            kind: def.kind.clone(),
            name: format!("{}:{}", def.kind, def.id),
            designator: None,
            target_value: None,
            target_unit: None,
            tolerance_value,
            tolerance_min,
            tolerance_max,
            tolerance_unit,
            defined_as_limit,
        });
    }

    Ok(out)
}

fn resolve_unit(
    explicit: Option<&str>,
    fallback: Option<&str>,
    context: &str,
) -> Result<Option<String>, String> {
    if let Some(unit) = explicit {
        return normalize_qif_unit(unit, context).map(Some);
    }
    Ok(fallback.map(str::to_string))
}
