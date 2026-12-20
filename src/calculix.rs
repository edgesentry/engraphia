use crate::common::{finish, parse_mapping_value, read_named_file};
use crate::model::{AnalysisEvaluation, TipDisplacement};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

pub fn parse_tip_displacements(dat_text: &str) -> Result<Vec<TipDisplacement>, String> {
    let marker = "displacements (vx,vy,vz) for set TIP";
    let start = dat_text
        .find(marker)
        .ok_or_else(|| format!("missing block {marker}"))?;
    let mut rows = Vec::new();
    let mut started = false;
    for line in dat_text[start..].lines().skip(1) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if started {
                break;
            }
            continue;
        }
        let fields: Vec<&str> = trimmed.split_whitespace().collect();
        let parsed = if fields.len() >= 4 {
            match (
                fields[0].parse::<u64>(),
                fields[1].parse::<f64>(),
                fields[2].parse::<f64>(),
                fields[3].parse::<f64>(),
            ) {
                (Ok(node), Ok(vx), Ok(vy), Ok(vz)) => Some(TipDisplacement { node, vx, vy, vz }),
                _ => None,
            }
        } else {
            None
        };
        if let Some(row) = parsed {
            started = true;
            rows.push(row);
        } else if started {
            break;
        }
    }
    if rows.is_empty() {
        Err(format!("block {marker} has no displacement rows"))
    } else {
        Ok(rows)
    }
}

pub fn maximum_tip_displacement_magnitude(dat_text: &str) -> Result<f64, String> {
    let rows = parse_tip_displacements(dat_text)?;
    let maximum = rows
        .iter()
        .map(|row| row.magnitude())
        .fold(0.0_f64, f64::max);
    if maximum.is_finite() {
        Ok(maximum)
    } else {
        Err("maximum TIP displacement magnitude is not finite".to_string())
    }
}

pub fn within_relative_tolerance(actual: f64, expected: f64, tolerance: f64) -> bool {
    if expected == 0.0 {
        actual == 0.0
    } else {
        (actual - expected).abs() <= tolerance * expected.abs()
    }
}

pub fn evaluate_analysis_verdicts(
    mapping_value: &Value,
    base_dir: &Path,
) -> Result<Vec<AnalysisEvaluation>, String> {
    let mapping = parse_mapping_value(mapping_value)?;
    let mut metric_cache: BTreeMap<String, f64> = BTreeMap::new();
    let mut evaluations = Vec::new();
    for link in &mapping.analysis_verifies_requirement {
        let analysis = mapping
            .analyses
            .iter()
            .find(|analysis| analysis.analysis_case_id == link.analysis_case_id)
            .ok_or_else(|| format!("unknown analysis {}", link.analysis_case_id))?;
        let requirement = mapping
            .requirements
            .iter()
            .find(|requirement| {
                requirement.reqif_spec_object_identifier == link.reqif_spec_object_identifier
            })
            .ok_or_else(|| format!("unknown requirement {}", link.reqif_spec_object_identifier))?;
        let threshold = requirement.threshold_value.ok_or_else(|| {
            format!(
                "requirement {} has no numeric threshold",
                link.reqif_spec_object_identifier
            )
        })?;
        let metric_path = analysis.metric_source_file.as_str();
        if !metric_cache.contains_key(metric_path) {
            let dat_text = read_named_file(base_dir, metric_path)?;
            let maximum = maximum_tip_displacement_magnitude(&dat_text)?;
            metric_cache.insert(metric_path.to_string(), maximum);
        }
        let maximum = metric_cache[metric_path];
        let actual_verdict = if maximum <= threshold { "pass" } else { "fail" }.to_string();
        evaluations.push(AnalysisEvaluation {
            analysis_case_id: analysis.analysis_case_id.clone(),
            reqif_spec_object_identifier: requirement.reqif_spec_object_identifier.clone(),
            maximum_magnitude_mm: maximum,
            expected_maximum_magnitude_mm: analysis.expected_max_displacement_magnitude_mm,
            threshold_mm: threshold,
            actual_verdict,
            expected_verdict: link.expected_verdict.clone(),
        });
    }
    Ok(evaluations)
}

pub fn validate_analysis_results(mapping_value: &Value, base_dir: &Path) -> Result<(), String> {
    let evaluations = evaluate_analysis_verdicts(mapping_value, base_dir)?;
    let mut errors = Vec::new();
    for evaluation in &evaluations {
        if !within_relative_tolerance(
            evaluation.maximum_magnitude_mm,
            evaluation.expected_maximum_magnitude_mm,
            crate::RELATIVE_TOLERANCE,
        ) {
            errors.push(format!(
                "analysis {} maximum magnitude {:.17} differs from expected {:.17}",
                evaluation.analysis_case_id,
                evaluation.maximum_magnitude_mm,
                evaluation.expected_maximum_magnitude_mm
            ));
        }
        if evaluation.actual_verdict != evaluation.expected_verdict {
            errors.push(format!(
                "requirement {} verdict is {}, expected {}",
                evaluation.reqif_spec_object_identifier,
                evaluation.actual_verdict,
                evaluation.expected_verdict
            ));
        }
    }
    let pass_count = evaluations
        .iter()
        .filter(|evaluation| evaluation.actual_verdict == "pass")
        .count();
    let fail_count = evaluations
        .iter()
        .filter(|evaluation| evaluation.actual_verdict == "fail")
        .count();
    if pass_count != 1 || fail_count != 1 {
        errors.push(format!(
            "expected exactly one pass and one fail verdict, got {pass_count} pass and {fail_count} fail"
        ));
    }
    finish(errors)
}
