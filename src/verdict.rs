use crate::units::{evaluate_threshold, Quantity, Threshold};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Pass,
    Fail,
    NotEvaluated { reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceReference {
    pub source_file: String,
    pub source_identifier: String,
    pub source_sha256: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RequirementDetails {
    pub id: String,
    pub threshold_value: Option<f64>,
    pub threshold_unit: Option<String>,
    pub threshold_operator: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub threshold_min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub threshold_max: Option<f64>,
    pub source: SourceReference,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PartAnswerRow {
    pub part_id: String,
    pub requirement_threshold_value: Option<f64>,
    pub requirement_threshold_unit: Option<String>,
    pub source: SourceReference,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnalysisAnswerRow {
    pub analysis_id: String,
    pub maximum_displacement: f64,
    pub displacement_unit: String,
    pub requirement_threshold_value: Option<f64>,
    pub requirement_threshold_unit: Option<String>,
    pub requirement_threshold_operator: Option<String>,
    pub source: SourceReference,
    pub verdict: Verdict,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrioraNodeAnswerRow {
    pub snapshot_id: String,
    pub node_id: String,
    pub node_kind: String,
    pub source_url: String,
    pub license: String,
    pub source: SourceReference,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RequirementAnswer {
    pub requirement: RequirementDetails,
    pub parts: Vec<PartAnswerRow>,
    pub analyses: Vec<AnalysisAnswerRow>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub priora_nodes: Vec<PrioraNodeAnswerRow>,
    pub overall_verdict: Verdict,
}

pub fn verdict_for_quantity(measured: &Quantity, threshold: Option<&Threshold>) -> Verdict {
    let Some(threshold) = threshold else {
        return Verdict::NotEvaluated {
            reason: "requirement has no threshold".to_string(),
        };
    };
    if !measured.value.is_finite() {
        return Verdict::NotEvaluated {
            reason: "analysis measured value is not a finite number".to_string(),
        };
    }
    match evaluate_threshold(measured, threshold) {
        Ok(true) => Verdict::Pass,
        Ok(false) => Verdict::Fail,
        Err(reason) => Verdict::NotEvaluated { reason },
    }
}

pub fn verdict_for_analysis(
    measured_value: f64,
    measured_unit: &str,
    threshold_value: Option<f64>,
    threshold_unit: Option<&str>,
    threshold_operator: Option<&str>,
    threshold_min: Option<f64>,
    threshold_max: Option<f64>,
) -> Verdict {
    let has_threshold =
        threshold_value.is_some() || threshold_min.is_some() || threshold_max.is_some();
    if !has_threshold {
        return Verdict::NotEvaluated {
            reason: "requirement has no threshold".to_string(),
        };
    }
    let Some(unit) = threshold_unit else {
        return Verdict::NotEvaluated {
            reason: "requirement threshold is missing UCUM unit".to_string(),
        };
    };
    let operator = threshold_operator.unwrap_or("le");
    let measured = match Quantity::parse(measured_value, measured_unit) {
        Ok(q) => q,
        Err(reason) => return Verdict::NotEvaluated { reason },
    };
    let threshold = match Threshold::from_parts(
        operator,
        threshold_value,
        unit,
        threshold_min,
        threshold_max,
    ) {
        Ok(t) => t,
        Err(reason) => return Verdict::NotEvaluated { reason },
    };
    verdict_for_quantity(&measured, Some(&threshold))
}

pub fn evaluate_requirement_verdict(
    requirement: &RequirementDetails,
    analyses: &mut [AnalysisAnswerRow],
) -> Verdict {
    let missing_threshold = requirement.threshold_value.is_none()
        && requirement.threshold_min.is_none()
        && requirement.threshold_max.is_none();
    let missing_analysis = analyses.is_empty();
    if missing_threshold || missing_analysis {
        let reason = match (missing_threshold, missing_analysis) {
            (true, true) => "requirement has no threshold and no verifying analysis",
            (true, false) => "requirement has no threshold",
            (false, true) => "requirement has no verifying analysis",
            (false, false) => unreachable!(),
        }
        .to_string();
        for analysis in analyses {
            analysis.verdict = Verdict::NotEvaluated {
                reason: reason.clone(),
            };
        }
        return Verdict::NotEvaluated { reason };
    }

    for analysis in analyses.iter_mut() {
        analysis.verdict = verdict_for_analysis(
            analysis.maximum_displacement,
            &analysis.displacement_unit,
            requirement.threshold_value,
            requirement.threshold_unit.as_deref(),
            requirement.threshold_operator.as_deref(),
            requirement.threshold_min,
            requirement.threshold_max,
        );
    }
    if analyses
        .iter()
        .any(|analysis| analysis.verdict == Verdict::Fail)
    {
        Verdict::Fail
    } else if let Some(Verdict::NotEvaluated { reason }) = analyses
        .iter()
        .map(|analysis| &analysis.verdict)
        .find(|verdict| matches!(verdict, Verdict::NotEvaluated { .. }))
    {
        Verdict::NotEvaluated {
            reason: reason.clone(),
        }
    } else {
        Verdict::Pass
    }
}
