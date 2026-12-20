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
    pub max_displacement_mm: Option<f64>,
    pub source: SourceReference,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PartAnswerRow {
    pub part_id: String,
    pub requirement_max_displacement_mm: Option<f64>,
    pub source: SourceReference,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnalysisAnswerRow {
    pub analysis_id: String,
    pub maximum_displacement_mm: f64,
    pub requirement_max_displacement_mm: Option<f64>,
    pub source: SourceReference,
    pub verdict: Verdict,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RequirementAnswer {
    pub requirement: RequirementDetails,
    pub parts: Vec<PartAnswerRow>,
    pub analyses: Vec<AnalysisAnswerRow>,
    pub overall_verdict: Verdict,
}

pub fn verdict_for_analysis(
    maximum_displacement_mm: f64,
    requirement_max_displacement_mm: Option<f64>,
) -> Verdict {
    match requirement_max_displacement_mm {
        Some(threshold) if !maximum_displacement_mm.is_finite() || !threshold.is_finite() => {
            Verdict::NotEvaluated {
                reason: "analysis maximum or requirement threshold is not a finite number"
                    .to_string(),
            }
        }
        Some(threshold) if maximum_displacement_mm <= threshold => Verdict::Pass,
        Some(_) => Verdict::Fail,
        None => Verdict::NotEvaluated {
            reason: "requirement has no max_displacement_mm threshold".to_string(),
        },
    }
}

pub fn evaluate_requirement_verdict(
    requirement_max_displacement_mm: Option<f64>,
    analyses: &mut [AnalysisAnswerRow],
) -> Verdict {
    let missing_threshold = requirement_max_displacement_mm.is_none();
    let missing_analysis = analyses.is_empty();
    if missing_threshold || missing_analysis {
        let reason = match (missing_threshold, missing_analysis) {
            (true, true) => {
                "requirement has no max_displacement_mm threshold and no verifying analysis"
            }
            (true, false) => "requirement has no max_displacement_mm threshold",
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
            analysis.maximum_displacement_mm,
            requirement_max_displacement_mm,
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
