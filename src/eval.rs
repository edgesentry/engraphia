//! Ground-truth design-review evaluation schema and deterministic scorer.

use crate::verdict::{SourceReference, Verdict};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

pub const EVAL_QUESTIONS_PATH: &str = "eval/questions.json";
pub const EVAL_CATEGORIES: [&str; 7] = [
    "straightforward_pass_fail",
    "ucum_unit_conversion",
    "range_tolerance",
    "unlinked_requirement",
    "qif_cross_check",
    "priora_snapshot_ref",
    "trap_nonexistent_id",
];
pub const EVAL_DATASETS: [&str; 2] = ["samples", "nist_ctc_01"];
pub const TOKEN_ESTIMATOR_ID: &str = "utf8_bytes_div4_ceil";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum EvalVerdict {
    Pass,
    Fail,
    NotEvaluated,
    Unknown,
}

impl EvalVerdict {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pass => "Pass",
            Self::Fail => "Fail",
            Self::NotEvaluated => "NotEvaluated",
            Self::Unknown => "Unknown",
        }
    }

    pub fn from_verdict(verdict: &Verdict) -> Self {
        match verdict {
            Verdict::Pass => Self::Pass,
            Verdict::Fail => Self::Fail,
            Verdict::NotEvaluated { .. } => Self::NotEvaluated,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct EvalProvenance {
    pub source_file: String,
    pub source_identifier: String,
    pub source_sha256: String,
}

impl From<&SourceReference> for EvalProvenance {
    fn from(source: &SourceReference) -> Self {
        Self {
            source_file: source.source_file.clone(),
            source_identifier: source.source_identifier.clone(),
            source_sha256: source.source_sha256.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct EvalPrioraRef {
    pub snapshot_id: String,
    pub node_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EvalQuerySpec {
    RequirementReview {
        requirement_id: String,
    },
    UnitThresholdCheck {
        #[serde(default)]
        requirement_id: Option<String>,
        measured_value: f64,
        measured_unit: String,
        threshold_operator: String,
        #[serde(default)]
        threshold_value: Option<f64>,
        threshold_unit: String,
        #[serde(default)]
        threshold_min: Option<f64>,
        #[serde(default)]
        threshold_max: Option<f64>,
    },
    QifInspectionCheck {
        qif_result_qpid: String,
        qif_plan_qpid: String,
        qif_characteristic_qpid: String,
        part_id: String,
        requirement_id: String,
    },
    QifPmiDefinitionCheck {
        qif_document_qpid: String,
        qif_characteristic_definition_id: String,
        qif_characteristic_nominal_id: String,
        part_id: String,
        requirement_id: String,
    },
    PrioraNodeCheck {
        requirement_id: String,
        priora_snapshot_id: String,
        priora_node_id: String,
    },
    EntityLookupTrap {
        entity_kind: String,
        target_id: String,
        #[serde(default)]
        requirement_id: Option<String>,
        #[serde(default)]
        priora_snapshot_id: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvalCase {
    pub id: String,
    pub category: String,
    pub dataset: String,
    pub question: String,
    pub query_spec: EvalQuerySpec,
    pub expected_verdict: EvalVerdict,
    pub expected_linked_ids: Vec<String>,
    pub expected_provenance: Vec<EvalProvenance>,
    #[serde(default)]
    pub expected_priora_refs: Vec<EvalPrioraRef>,
    #[serde(default)]
    pub notes: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvalSuite {
    pub suite_id: String,
    pub description: String,
    pub questions: Vec<EvalCase>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct EvalTokenUsage {
    pub input_tokens: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_tokens: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvalPrediction {
    pub id: String,
    pub verdict: EvalVerdict,
    #[serde(default)]
    pub linked_ids: Vec<String>,
    #[serde(default)]
    pub provenance: Vec<EvalProvenance>,
    #[serde(default)]
    pub priora_refs: Vec<EvalPrioraRef>,
    #[serde(default)]
    pub payload_bytes: u64,
    #[serde(default)]
    pub estimated_input_tokens: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<EvalTokenUsage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitCommits {
    pub engraphia: String,
    pub ontographia: String,
    pub priora: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CaseScore {
    pub id: String,
    pub category: String,
    pub dataset: String,
    pub expected_verdict: EvalVerdict,
    pub predicted_verdict: Option<EvalVerdict>,
    pub verdict_correct: bool,
    pub fabricated_linked_ids: Vec<String>,
    pub fabricated_priora_refs: Vec<EvalPrioraRef>,
    pub fabricated_link_count: usize,
    pub has_fabricated_link: bool,
    pub provenance_exact_match: bool,
    pub missing_provenance_count: usize,
    pub extra_provenance_count: usize,
    pub estimated_input_tokens: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_input_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_output_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_total_tokens: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CategoryMetrics {
    pub total_cases: usize,
    pub verdict_correct: usize,
    pub verdict_accuracy: f64,
    pub cases_with_fabricated_link: usize,
    pub total_fabricated_links: usize,
    pub fabricated_link_rate: f64,
    pub provenance_exact_matches: usize,
    pub provenance_trace_accuracy: f64,
    pub total_estimated_input_tokens: u64,
    pub mean_estimated_input_tokens: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_api_input_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_api_output_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_api_total_tokens: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvalSummary {
    pub suite_id: String,
    pub run_label: String,
    pub token_estimator: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
    pub git_commits: GitCommits,
    pub overall: CategoryMetrics,
    pub by_category: BTreeMap<String, CategoryMetrics>,
    pub cases: Vec<CaseScore>,
}

/// Deterministic UTF-8 byte-size token estimate (`ceil(bytes / 4)`).
pub fn estimate_tokens(text: &str) -> u64 {
    (text.len() as u64).div_ceil(4)
}

pub fn load_eval_suite(path: impl AsRef<Path>) -> Result<EvalSuite, String> {
    let path = path.as_ref();
    let raw = fs::read_to_string(path)
        .map_err(|error| format!("cannot read eval suite {}: {error}", path.display()))?;
    let suite: EvalSuite = serde_json::from_str(&raw)
        .map_err(|error| format!("cannot parse eval suite {}: {error}", path.display()))?;
    validate_eval_suite(&suite)?;
    Ok(suite)
}

pub fn is_valid_sha256_hex(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

pub fn validate_eval_suite(suite: &EvalSuite) -> Result<(), String> {
    if suite.suite_id.trim().is_empty() {
        return Err("eval suite_id must not be empty".to_string());
    }
    if suite.questions.is_empty() {
        return Err("eval suite must contain at least one question".to_string());
    }
    let mut seen_ids = BTreeSet::new();
    for case in &suite.questions {
        if case.id.trim().is_empty() {
            return Err("eval case id must not be empty".to_string());
        }
        if !seen_ids.insert(case.id.as_str()) {
            return Err(format!("duplicate eval case id {}", case.id));
        }
        if !EVAL_CATEGORIES.contains(&case.category.as_str()) {
            return Err(format!(
                "eval case {} has unknown category {}",
                case.id, case.category
            ));
        }
        if !EVAL_DATASETS.contains(&case.dataset.as_str()) {
            return Err(format!(
                "eval case {} has unknown dataset {}",
                case.id, case.dataset
            ));
        }
        if case.question.trim().is_empty() {
            return Err(format!("eval case {} has an empty question", case.id));
        }
        for prov in &case.expected_provenance {
            if prov.source_file.trim().is_empty() || prov.source_identifier.trim().is_empty() {
                return Err(format!(
                    "eval case {} has empty provenance file or identifier",
                    case.id
                ));
            }
            if !is_valid_sha256_hex(&prov.source_sha256) {
                return Err(format!(
                    "eval case {} has invalid SHA-256 hex in provenance for {}",
                    case.id, prov.source_file
                ));
            }
        }
    }
    Ok(())
}

pub fn score_case(case: &EvalCase, prediction: Option<&EvalPrediction>) -> CaseScore {
    let expected_links: BTreeSet<&str> = case
        .expected_linked_ids
        .iter()
        .map(String::as_str)
        .collect();
    let expected_priora: BTreeSet<&EvalPrioraRef> = case.expected_priora_refs.iter().collect();
    let expected_prov: BTreeSet<&EvalProvenance> = case.expected_provenance.iter().collect();

    let Some(pred) = prediction else {
        return CaseScore {
            id: case.id.clone(),
            category: case.category.clone(),
            dataset: case.dataset.clone(),
            expected_verdict: case.expected_verdict,
            predicted_verdict: None,
            verdict_correct: false,
            fabricated_linked_ids: Vec::new(),
            fabricated_priora_refs: Vec::new(),
            fabricated_link_count: 0,
            has_fabricated_link: false,
            provenance_exact_match: false,
            missing_provenance_count: expected_prov.len(),
            extra_provenance_count: 0,
            estimated_input_tokens: 0,
            api_input_tokens: None,
            api_output_tokens: None,
            api_total_tokens: None,
        };
    };

    let predicted_links: BTreeSet<&str> = pred.linked_ids.iter().map(String::as_str).collect();
    let fabricated_linked_ids = predicted_links
        .difference(&expected_links)
        .map(|id| (*id).to_string())
        .collect::<Vec<_>>();

    let predicted_priora: BTreeSet<&EvalPrioraRef> = pred.priora_refs.iter().collect();
    let fabricated_priora_refs = predicted_priora
        .difference(&expected_priora)
        .map(|item| (*item).clone())
        .collect::<Vec<_>>();

    let predicted_prov: BTreeSet<&EvalProvenance> = pred.provenance.iter().collect();
    let missing_provenance_count = expected_prov.difference(&predicted_prov).count();
    let extra_provenance_count = predicted_prov.difference(&expected_prov).count();
    let provenance_exact_match = missing_provenance_count == 0 && extra_provenance_count == 0;

    let fabricated_link_count = fabricated_linked_ids.len() + fabricated_priora_refs.len();
    let usage = pred.usage;

    CaseScore {
        id: case.id.clone(),
        category: case.category.clone(),
        dataset: case.dataset.clone(),
        expected_verdict: case.expected_verdict,
        predicted_verdict: Some(pred.verdict),
        verdict_correct: pred.verdict == case.expected_verdict,
        fabricated_linked_ids,
        fabricated_priora_refs,
        fabricated_link_count,
        has_fabricated_link: fabricated_link_count > 0,
        provenance_exact_match,
        missing_provenance_count,
        extra_provenance_count,
        estimated_input_tokens: pred.estimated_input_tokens,
        api_input_tokens: usage.map(|u| u.input_tokens),
        api_output_tokens: usage.and_then(|u| u.output_tokens),
        api_total_tokens: usage.and_then(|u| u.total_tokens),
    }
}

fn aggregate_metrics(scores: &[&CaseScore]) -> CategoryMetrics {
    let total_cases = scores.len();
    let denom = if total_cases == 0 {
        1.0
    } else {
        total_cases as f64
    };
    let verdict_correct = scores.iter().filter(|s| s.verdict_correct).count();
    let cases_with_fabricated_link = scores.iter().filter(|s| s.has_fabricated_link).count();
    let total_fabricated_links = scores.iter().map(|s| s.fabricated_link_count).sum();
    let provenance_exact_matches = scores.iter().filter(|s| s.provenance_exact_match).count();
    let total_estimated_input_tokens: u64 = scores.iter().map(|s| s.estimated_input_tokens).sum();

    let total_api_input_tokens = scores
        .iter()
        .filter_map(|s| s.api_input_tokens)
        .reduce(|acc, v| acc + v);
    let total_api_output_tokens = scores
        .iter()
        .filter_map(|s| s.api_output_tokens)
        .reduce(|acc, v| acc + v);
    let total_api_total_tokens = scores
        .iter()
        .filter_map(|s| s.api_total_tokens)
        .reduce(|acc, v| acc + v);

    CategoryMetrics {
        total_cases,
        verdict_correct,
        verdict_accuracy: if total_cases == 0 {
            0.0
        } else {
            verdict_correct as f64 / denom
        },
        cases_with_fabricated_link,
        total_fabricated_links,
        fabricated_link_rate: if total_cases == 0 {
            0.0
        } else {
            cases_with_fabricated_link as f64 / denom
        },
        provenance_exact_matches,
        provenance_trace_accuracy: if total_cases == 0 {
            0.0
        } else {
            provenance_exact_matches as f64 / denom
        },
        total_estimated_input_tokens,
        mean_estimated_input_tokens: if total_cases == 0 {
            0.0
        } else {
            total_estimated_input_tokens as f64 / denom
        },
        total_api_input_tokens,
        total_api_output_tokens,
        total_api_total_tokens,
    }
}

pub fn score_predictions(
    suite: &EvalSuite,
    predictions: &[EvalPrediction],
    run_label: &str,
    model_id: Option<String>,
    git_commits: GitCommits,
) -> Result<EvalSummary, String> {
    let mut by_id = BTreeMap::new();
    for pred in predictions {
        if by_id.insert(pred.id.as_str(), pred).is_some() {
            return Err(format!("duplicate prediction for eval case {}", pred.id));
        }
    }

    let cases = suite
        .questions
        .iter()
        .map(|case| score_case(case, by_id.get(case.id.as_str()).copied()))
        .collect::<Vec<_>>();

    let all_refs = cases.iter().collect::<Vec<_>>();
    let overall = aggregate_metrics(&all_refs);

    let mut by_category = BTreeMap::new();
    for category in EVAL_CATEGORIES {
        let cat_refs = cases
            .iter()
            .filter(|case| case.category == category)
            .collect::<Vec<_>>();
        if !cat_refs.is_empty() {
            by_category.insert(category.to_string(), aggregate_metrics(&cat_refs));
        }
    }

    Ok(EvalSummary {
        suite_id: suite.suite_id.clone(),
        run_label: run_label.to_string(),
        token_estimator: TOKEN_ESTIMATOR_ID.to_string(),
        model_id,
        git_commits,
        overall,
        by_category,
        cases,
    })
}

pub fn render_summary_markdown(summary: &EvalSummary) -> String {
    let mut out = String::new();
    out.push_str(&format!("# Eval Summary: {}\n\n", summary.run_label));
    out.push_str(&format!("- Suite: `{}`\n", summary.suite_id));
    out.push_str(&format!(
        "- Token estimator: `{}`\n",
        summary.token_estimator
    ));
    if let Some(model_id) = &summary.model_id {
        out.push_str(&format!("- Model ID: `{model_id}`\n"));
    }
    out.push_str(&format!(
        "- Git commits: engraphia=`{}`, ontographia=`{}`, priora=`{}`\n\n",
        summary.git_commits.engraphia, summary.git_commits.ontographia, summary.git_commits.priora
    ));
    out.push_str("| Category | Cases | Verdict Accuracy | Fabricated-Link Rate | Provenance-Trace Accuracy | Est. Input Tokens |\n");
    out.push_str("| --- | ---: | ---: | ---: | ---: | ---: |\n");
    out.push_str(&format!(
        "| **overall** | {} | {:.3} | {:.3} | {:.3} | {} |\n",
        summary.overall.total_cases,
        summary.overall.verdict_accuracy,
        summary.overall.fabricated_link_rate,
        summary.overall.provenance_trace_accuracy,
        summary.overall.total_estimated_input_tokens
    ));
    for (category, metrics) in &summary.by_category {
        out.push_str(&format!(
            "| `{category}` | {} | {:.3} | {:.3} | {:.3} | {} |\n",
            metrics.total_cases,
            metrics.verdict_accuracy,
            metrics.fabricated_link_rate,
            metrics.provenance_trace_accuracy,
            metrics.total_estimated_input_tokens
        ));
    }
    out
}
