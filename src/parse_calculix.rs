use crate::calculix::maximum_tip_displacement_magnitude;
use crate::records::{
    read_text_with_provenance, CalculixAnalysisRecord, CalculixBoundaryCondition,
    SourceFileProvenance,
};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Default)]
struct InputFacts {
    case_id: Option<String>,
    node_sets: BTreeMap<String, Vec<u64>>,
    boundary_conditions: Vec<CalculixBoundaryCondition>,
    element_sets: BTreeMap<String, ElementSet>,
    node_print_sets: Vec<String>,
    element_print_sets: Vec<String>,
    end_step_seen: bool,
}

#[derive(Default)]
struct ElementSet {
    element_type: String,
    elements: Vec<u64>,
}

enum InputSection {
    Other,
    Heading,
    NodeSet(String),
    Boundary,
    ConcentratedLoad,
    ElementSet(String),
}

fn case_id_from_description(text: &str) -> Option<String> {
    let mut after_case = false;
    for token in text.split_whitespace() {
        if after_case {
            let cleaned = token.trim_matches(|character| matches!(character, ':' | ',' | ';'));
            if !cleaned.is_empty() {
                return Some(cleaned.to_string());
            }
        }
        after_case = token.eq_ignore_ascii_case("case");
    }
    text.split_whitespace()
        .find(|token| token.starts_with("ENG-CCX"))
        .map(|token| {
            token
                .trim_matches(|character| matches!(character, ':' | ',' | ';'))
                .to_string()
        })
}

fn keyword_parameter(line: &str, wanted_key: &str) -> Option<String> {
    for field in line.split(',').skip(1) {
        if let Some((key, value)) = field.split_once('=') {
            if key.trim().eq_ignore_ascii_case(wanted_key) {
                return Some(value.trim().to_ascii_uppercase());
            }
        }
    }
    None
}

fn parse_node_numbers(line: &str, line_number: usize) -> Result<Vec<u64>, String> {
    let mut nodes = Vec::new();
    for field in line
        .split(',')
        .map(str::trim)
        .filter(|field| !field.is_empty())
    {
        nodes.push(field.parse::<u64>().map_err(|error| {
            format!("line {line_number}: invalid node number {field}: {error}")
        })?);
    }
    if nodes.is_empty() {
        return Err(format!("line {line_number}: node set row is empty"));
    }
    Ok(nodes)
}

fn nodes_for_reference(
    reference: &str,
    node_sets: &BTreeMap<String, Vec<u64>>,
    line_number: usize,
) -> Result<(Option<String>, Vec<u64>), String> {
    let key = reference.trim().to_ascii_uppercase();
    if let Some(nodes) = node_sets.get(&key) {
        if nodes.is_empty() {
            return Err(format!("line {line_number}: node set {key} is empty"));
        }
        return Ok((Some(key), nodes.clone()));
    }
    let node = key.parse::<u64>().map_err(|error| {
        format!("line {line_number}: unknown node set or invalid node {reference}: {error}")
    })?;
    Ok((None, vec![node]))
}

fn parse_boundary_row(
    facts: &InputFacts,
    line: &str,
    line_number: usize,
) -> Result<CalculixBoundaryCondition, String> {
    let fields: Vec<&str> = line.split(',').map(str::trim).collect();
    let [reference, first_text, last_text, ..] = fields.as_slice() else {
        return Err(format!(
            "line {line_number}: *BOUNDARY row has fewer than 3 fields"
        ));
    };
    let first = first_text
        .parse::<u64>()
        .map_err(|error| format!("line {line_number}: invalid first degree of freedom: {error}"))?;
    let last = last_text
        .parse::<u64>()
        .map_err(|error| format!("line {line_number}: invalid last degree of freedom: {error}"))?;
    if first == 0 || first > last {
        return Err(format!(
            "line {line_number}: invalid degree-of-freedom range {first}-{last}"
        ));
    }
    let (node_set_name, nodes) = nodes_for_reference(reference, &facts.node_sets, line_number)?;
    Ok(CalculixBoundaryCondition::DisplacementRestraint {
        node_set_name,
        nodes,
        first_degree_of_freedom: first,
        last_degree_of_freedom: last,
    })
}

fn parse_cload_row(
    facts: &InputFacts,
    line: &str,
    line_number: usize,
) -> Result<CalculixBoundaryCondition, String> {
    let fields: Vec<&str> = line.split(',').map(str::trim).collect();
    let [reference, degree_text, value_text, ..] = fields.as_slice() else {
        return Err(format!(
            "line {line_number}: *CLOAD row has fewer than 3 fields"
        ));
    };
    let degree = degree_text
        .parse::<u64>()
        .map_err(|error| format!("line {line_number}: invalid load degree of freedom: {error}"))?;
    let value = value_text
        .parse::<f64>()
        .map_err(|error| format!("line {line_number}: invalid concentrated load value: {error}"))?;
    if !value.is_finite() {
        return Err(format!(
            "line {line_number}: concentrated load is not finite"
        ));
    }
    let (node_set_name, nodes) = nodes_for_reference(reference, &facts.node_sets, line_number)?;
    Ok(CalculixBoundaryCondition::ConcentratedLoad {
        node_set_name,
        nodes,
        degree_of_freedom: degree,
        value,
    })
}

fn parse_input_facts(text: &str) -> Result<InputFacts, String> {
    let mut facts = InputFacts::default();
    let mut section = InputSection::Other;
    let mut heading_seen = false;
    for (zero_based, line) in text.lines().enumerate() {
        let line_number = zero_based + 1;
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("**") {
            continue;
        }
        if trimmed.starts_with('*') {
            let upper = trimmed.to_ascii_uppercase();
            let keyword = upper.split(',').next().unwrap_or("").trim();
            section = match keyword {
                "*HEADING" => {
                    heading_seen = true;
                    InputSection::Heading
                }
                "*NSET" => {
                    let name = keyword_parameter(trimmed, "NSET").ok_or_else(|| {
                        format!("line {line_number}: *NSET has no NSET parameter")
                    })?;
                    facts.node_sets.entry(name.clone()).or_default();
                    InputSection::NodeSet(name)
                }
                "*ELEMENT" => {
                    let name = keyword_parameter(trimmed, "ELSET").ok_or_else(|| {
                        format!("line {line_number}: *ELEMENT has no ELSET parameter")
                    })?;
                    let element_type = keyword_parameter(trimmed, "TYPE").ok_or_else(|| {
                        format!("line {line_number}: *ELEMENT has no TYPE parameter")
                    })?;
                    let set = facts.element_sets.entry(name.clone()).or_default();
                    if set.element_type.is_empty() {
                        set.element_type = element_type;
                    }
                    InputSection::ElementSet(name)
                }
                "*NODE PRINT" => {
                    if let Some(name) = keyword_parameter(trimmed, "NSET") {
                        facts.node_print_sets.push(name);
                    }
                    InputSection::Other
                }
                "*EL PRINT" => {
                    if let Some(name) = keyword_parameter(trimmed, "ELSET") {
                        facts.element_print_sets.push(name);
                    }
                    InputSection::Other
                }
                "*BOUNDARY" => InputSection::Boundary,
                "*CLOAD" => InputSection::ConcentratedLoad,
                "*END STEP" => {
                    facts.end_step_seen = true;
                    InputSection::Other
                }
                _ => InputSection::Other,
            };
            continue;
        }
        match &section {
            InputSection::Heading => {
                if facts.case_id.is_none() {
                    facts.case_id = Some(case_id_from_description(trimmed).ok_or_else(|| {
                        format!("line {line_number}: *HEADING has no analysis case id")
                    })?);
                }
            }
            InputSection::NodeSet(name) => {
                let nodes = parse_node_numbers(trimmed, line_number)?;
                facts
                    .node_sets
                    .get_mut(name)
                    .ok_or_else(|| format!("line {line_number}: node set {name} is missing"))?
                    .extend(nodes);
            }
            InputSection::ElementSet(name) => {
                let ids = parse_node_numbers(trimmed, line_number)?;
                facts
                    .element_sets
                    .get_mut(name)
                    .ok_or_else(|| format!("line {line_number}: element set {name} is missing"))?
                    .elements
                    .push(ids[0]);
            }
            InputSection::Boundary => {
                facts
                    .boundary_conditions
                    .push(parse_boundary_row(&facts, trimmed, line_number)?);
            }
            InputSection::ConcentratedLoad => {
                facts
                    .boundary_conditions
                    .push(parse_cload_row(&facts, trimmed, line_number)?);
            }
            InputSection::Other => {}
        }
    }
    if !heading_seen {
        return Err("missing *HEADING".to_string());
    }
    if facts.case_id.is_none() {
        return Err("*HEADING has no analysis case id line".to_string());
    }
    for required_set in ["FIXED", "TIP"] {
        if facts
            .node_sets
            .get(required_set)
            .is_none_or(|nodes| nodes.is_empty())
        {
            return Err(format!("node set {required_set} is missing or empty"));
        }
    }
    let has_restraint = facts.boundary_conditions.iter().any(|condition| {
        matches!(
            condition,
            CalculixBoundaryCondition::DisplacementRestraint { .. }
        )
    });
    let has_load = facts.boundary_conditions.iter().any(|condition| {
        matches!(
            condition,
            CalculixBoundaryCondition::ConcentratedLoad { .. }
        )
    });
    if !has_restraint || !has_load {
        return Err("missing *BOUNDARY restraint or *CLOAD concentrated load".to_string());
    }
    if !facts.end_step_seen {
        return Err("missing *END STEP".to_string());
    }
    Ok(facts)
}

fn frd_case_id(text: &str) -> Result<String, String> {
    for line in text.lines() {
        let trimmed = line.trim_start();
        if let Some(description) = trimmed.strip_prefix("1U") {
            if let Some(case_id) = case_id_from_description(description) {
                return Ok(case_id);
            }
        }
    }
    Err("no 1U header line contains an analysis case id".to_string())
}

fn frd_fixed_field(line: &str, start: usize, end: usize) -> Result<&str, String> {
    line.get(start..end)
        .map(str::trim)
        .ok_or_else(|| "displacement row is too short for the FRD fixed-width layout".to_string())
}

fn validate_frd_displacement_row(line: &str) -> Result<(), String> {
    let body = line.trim_start();
    let node = frd_fixed_field(body, 2, 12)?
        .parse::<u64>()
        .map_err(|error| format!("FRD displacement row has an invalid node number: {error}"))?;
    if node == 0 {
        return Err("FRD displacement row has node number zero".to_string());
    }
    for component in 0..3 {
        let start = 12 + component * 12;
        let value = frd_fixed_field(body, start, start + 12)?
            .parse::<f64>()
            .map_err(|error| format!("FRD displacement component is not numeric: {error}"))?;
        if !value.is_finite() {
            return Err("FRD displacement component is not finite".to_string());
        }
    }
    Ok(())
}

fn validate_frd_displacement_block(text: &str) -> Result<(), String> {
    let mut in_displacement_block = false;
    let mut saw_displacement_block = false;
    let mut closed_displacement_block = false;
    let mut rows = 0usize;
    for line in text.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("-4") {
            if in_displacement_block {
                return Err("DISP result block is missing its -3 terminator".to_string());
            }
            in_displacement_block = trimmed.contains("DISP");
            if in_displacement_block {
                saw_displacement_block = true;
                rows = 0;
            }
            continue;
        }
        if !in_displacement_block {
            continue;
        }
        if trimmed.starts_with("-5") {
            continue;
        }
        if trimmed.starts_with("-1") {
            validate_frd_displacement_row(line)?;
            rows += 1;
            continue;
        }
        if trimmed.starts_with("-3") {
            if rows == 0 {
                return Err("DISP result block has no rows".to_string());
            }
            in_displacement_block = false;
            closed_displacement_block = true;
            continue;
        }
        return Err("DISP result block contains a malformed row".to_string());
    }
    if in_displacement_block {
        return Err("DISP result block is missing its -3 terminator".to_string());
    }
    if !saw_displacement_block {
        return Err("missing DISP result block".to_string());
    }
    if !closed_displacement_block {
        return Err("DISP result block is not closed".to_string());
    }
    Ok(())
}

fn validate_frd(text: &str) -> Result<String, String> {
    let case_id = frd_case_id(text)?;
    if !text.lines().any(|line| line.trim() == "9999") {
        return Err("missing 9999 end marker".to_string());
    }
    validate_frd_displacement_block(text)?;
    Ok(case_id)
}

fn print_set_name(dat_text: &str, marker: &str) -> Result<String, String> {
    let start = dat_text
        .find(marker)
        .ok_or_else(|| format!("missing block {marker}"))?;
    let rest = &dat_text[start + marker.len()..];
    let rest = rest
        .strip_prefix("for set")
        .ok_or_else(|| format!("block {marker} does not name its set"))?;
    let name = rest.split_whitespace().next().unwrap_or("");
    if name.is_empty() {
        Err(format!("block {marker} does not name its set"))
    } else {
        Ok(name.to_ascii_uppercase())
    }
}

fn count_block_rows(dat_text: &str, marker: &str) -> usize {
    let Some(start) = dat_text.find(marker) else {
        return 0;
    };
    let mut rows = 0usize;
    for line in dat_text[start..].lines().skip(1) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if rows > 0 {
                break;
            }
            continue;
        }
        if !trimmed.chars().next().is_some_and(|c| c.is_ascii_digit()) {
            if rows > 0 {
                break;
            }
            continue;
        }
        rows += 1;
    }
    rows
}

fn integration_points(element_type: &str) -> Option<usize> {
    match element_type {
        "C3D8" => Some(8),
        "C3D8R" => Some(1),
        "C3D4" => Some(1),
        "C3D20" => Some(27),
        "C3D20R" => Some(8),
        _ => None,
    }
}

/// A .dat file cut off after its displacement block, or inside its stress
/// block, still parses as numbers. Compare the printed row counts with the
/// sets requested by *NODE PRINT / *EL PRINT in the input deck so that such a
/// truncated result file is rejected.
fn validate_dat_completeness(dat_text: &str, facts: &InputFacts) -> Result<(), String> {
    let displacement_marker = "displacements (vx,vy,vz) ";
    if !facts.node_print_sets.is_empty() {
        let set_name = print_set_name(dat_text, displacement_marker)?;
        if !facts.node_print_sets.contains(&set_name) {
            return Err(format!(
                "displacement block is printed for set {set_name}, which the input deck does not request with *NODE PRINT"
            ));
        }
        let expected = facts
            .node_sets
            .get(&set_name)
            .map(Vec::len)
            .ok_or_else(|| format!("input deck has no node set {set_name}"))?;
        let rows = count_block_rows(dat_text, displacement_marker);
        if rows != expected {
            return Err(format!(
                "displacement block for set {set_name} has {rows} rows; the node set has {expected} nodes (result file truncated or incomplete)"
            ));
        }
    }
    let stress_marker = "stresses (elem, integ.pnt.,sxx,syy,szz,sxy,sxz,syz) ";
    if !facts.element_print_sets.is_empty() {
        let set_name = print_set_name(dat_text, stress_marker)?;
        if !facts.element_print_sets.contains(&set_name) {
            return Err(format!(
                "stress block is printed for set {set_name}, which the input deck does not request with *EL PRINT"
            ));
        }
        let set = facts
            .element_sets
            .get(&set_name)
            .ok_or_else(|| format!("input deck has no element set {set_name}"))?;
        if let Some(points) = integration_points(&set.element_type) {
            let expected = set.elements.len() * points;
            let rows = count_block_rows(dat_text, stress_marker);
            if rows != expected {
                return Err(format!(
                    "stress block for set {set_name} has {rows} rows; {} {} elements with {points} integration points each give {expected} rows (result file truncated or incomplete)",
                    set.elements.len(),
                    set.element_type
                ));
            }
        }
    }
    Ok(())
}

/// CalculiX prints .dat reals in exponent form such as -1.404739E-01. A value
/// cut in the middle of that form (for example -2.031) is rejected, so a
/// result file cut inside its last number is not accepted.
fn is_calculix_real(field: &str) -> bool {
    let Some((mantissa, exponent)) = field.split_once(['E', 'e']) else {
        return false;
    };
    let exponent_digits = exponent.strip_prefix(['+', '-']).unwrap_or(exponent);
    let mantissa_digits = mantissa.strip_prefix(['+', '-']).unwrap_or(mantissa);
    !exponent_digits.is_empty()
        && exponent_digits.chars().all(|c| c.is_ascii_digit())
        && mantissa_digits.chars().any(|c| c.is_ascii_digit())
        && mantissa_digits
            .chars()
            .all(|c| c.is_ascii_digit() || c == '.')
}

fn validate_tip_displacement_rows(dat_text: &str) -> Result<(), String> {
    let marker = "displacements (vx,vy,vz) for set TIP";
    let start = dat_text
        .find(marker)
        .ok_or_else(|| format!("missing block {marker}"))?;
    let mut rows = 0usize;
    for (zero_based, line) in dat_text[start..].lines().enumerate().skip(1) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if rows > 0 {
                break;
            }
            continue;
        }
        let fields: Vec<&str> = trimmed.split_whitespace().collect();
        if fields.len() != 4 {
            return Err(format!(
                "line {zero_based}: TIP displacement row does not have 4 fields"
            ));
        }
        let mut valid = fields.iter().skip(1).all(|field| is_calculix_real(field))
            && fields
                .first()
                .is_some_and(|field| field.parse::<u64>().is_ok());
        for field in fields.iter().skip(1) {
            valid &= field.parse::<f64>().is_ok_and(|value| value.is_finite());
        }
        if !valid {
            return Err(format!(
                "line {zero_based}: TIP displacement row is not numeric"
            ));
        }
        rows += 1;
    }
    if rows == 0 {
        Err(format!("block {marker} has no displacement rows"))
    } else {
        Ok(())
    }
}

fn maximum_stress_component(dat_text: &str) -> Result<f64, String> {
    let marker = "stresses (elem, integ.pnt.,sxx,syy,szz,sxy,sxz,syz) for set PLATE";
    let start = dat_text
        .find(marker)
        .ok_or_else(|| format!("missing block {marker}"))?;
    let mut maximum = 0.0_f64;
    let mut rows = 0usize;
    for (zero_based, line) in dat_text[start..].lines().enumerate().skip(1) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if rows > 0 {
                break;
            }
            continue;
        }
        let fields: Vec<&str> = trimmed.split_whitespace().collect();
        let [element, integration_point, stress_fields @ ..] = fields.as_slice() else {
            return Err(format!(
                "line {zero_based}: stress row does not have an element and integration point"
            ));
        };
        if stress_fields.len() != 6 {
            return Err(format!(
                "line {zero_based}: stress row does not have 6 stress components"
            ));
        }
        if element.parse::<u64>().is_err() || integration_point.parse::<u64>().is_err() {
            return Err(format!(
                "line {zero_based}: stress row element or integration point is not numeric"
            ));
        }
        let mut row_maximum = 0.0_f64;
        for field in stress_fields {
            if !is_calculix_real(field) {
                return Err(format!(
                    "line {zero_based}: stress component {field} is cut off or not in CalculiX exponent form"
                ));
            }
            let value = field.parse::<f64>().map_err(|error| {
                format!("line {zero_based}: stress component is not numeric: {error}")
            })?;
            if !value.is_finite() {
                return Err(format!("line {zero_based}: stress component is not finite"));
            }
            row_maximum = row_maximum.max(value.abs());
        }
        maximum = maximum.max(row_maximum);
        rows += 1;
    }
    if rows > 0 && maximum.is_finite() {
        Ok(maximum)
    } else {
        Err(format!("block {marker} has no numeric stress rows"))
    }
}

fn analyzed_metadata_from_mapping(
    base_dir: &Path,
    mapping_path: Option<&str>,
    analysis_case_id: &str,
) -> Result<(Option<String>, String, String, Option<SourceFileProvenance>), String> {
    let Some(relative_path) = mapping_path else {
        return Ok((None, "mm".to_string(), "MPa".to_string(), None));
    };
    let (text, source) = read_text_with_provenance(base_dir, relative_path)?;
    let value: Value = serde_json::from_str(&text)
        .map_err(|error| format!("cannot parse mapping {relative_path}: {error}"))?;
    let entry = value
        .get("analyses")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|analysis| {
            analysis.get("analysis_case_id").and_then(Value::as_str) == Some(analysis_case_id)
        });
    let part = entry.and_then(|analysis| {
        analysis
            .get("analyzed_part_step_product_id")
            .and_then(Value::as_str)
            .map(str::to_string)
    });
    let disp_unit = entry
        .and_then(|analysis| analysis.get("displacement_unit").and_then(Value::as_str))
        .unwrap_or("mm")
        .to_string();
    let stress_unit = entry
        .and_then(|analysis| analysis.get("stress_unit").and_then(Value::as_str))
        .unwrap_or("MPa")
        .to_string();
    Ok((part, disp_unit, stress_unit, Some(source)))
}

pub fn parse_calculix_analysis(
    base_dir: &Path,
    input_path: &str,
    dat_path: &str,
    frd_path: &str,
    mapping_path: Option<&str>,
) -> Result<CalculixAnalysisRecord, String> {
    let (input_text, input_file) = read_text_with_provenance(base_dir, input_path)?;
    let input_facts =
        parse_input_facts(&input_text).map_err(|error| format!("{input_path}: {error}"))?;
    let input_case_id = input_facts
        .case_id
        .clone()
        .ok_or_else(|| format!("{input_path}: missing analysis case id"))?;

    let (dat_text, dat_file) = read_text_with_provenance(base_dir, dat_path)?;
    validate_tip_displacement_rows(&dat_text).map_err(|error| format!("{dat_path}: {error}"))?;
    validate_dat_completeness(&dat_text, &input_facts)
        .map_err(|error| format!("{dat_path}: {error}"))?;
    let maximum_displacement = maximum_tip_displacement_magnitude(&dat_text)
        .map_err(|error| format!("{dat_path}: {error}"))?;
    let maximum_stress_component =
        maximum_stress_component(&dat_text).map_err(|error| format!("{dat_path}: {error}"))?;

    let (frd_text, frd_file) = read_text_with_provenance(base_dir, frd_path)?;
    let frd_case_id = validate_frd(&frd_text).map_err(|error| format!("{frd_path}: {error}"))?;
    if input_case_id != frd_case_id {
        return Err(format!(
            "{input_path} and {frd_path}: inconsistent analysis case ids {input_case_id} and {frd_case_id}"
        ));
    }

    let (analyzed_part_step_product_id, displacement_unit, stress_unit, mapping_file) =
        analyzed_metadata_from_mapping(base_dir, mapping_path, &input_case_id)?;
    crate::units::parse_ucum_unit(&displacement_unit)
        .map_err(|error| format!("{input_path}: invalid displacement_unit: {error}"))?;
    crate::units::parse_ucum_unit(&stress_unit)
        .map_err(|error| format!("{input_path}: invalid stress_unit: {error}"))?;
    Ok(CalculixAnalysisRecord {
        analysis_case_id: input_case_id,
        boundary_conditions: input_facts.boundary_conditions,
        maximum_displacement,
        displacement_unit,
        maximum_stress_component,
        stress_unit,
        analyzed_part_step_product_id,
        input_file,
        dat_file,
        frd_file,
        mapping_file,
    })
}
