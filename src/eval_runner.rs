//! Offline integrated pipeline runner and baseline prompt exporter for evaluation.

use crate::eval::{
    estimate_tokens, EvalCase, EvalPrediction, EvalPrioraRef, EvalProvenance, EvalQuerySpec,
    EvalSuite, EvalVerdict, GitCommits, TOKEN_ESTIMATOR_ID,
};
use crate::graph::build_engineering_graph_with_priora_bundle;
use crate::graph_types::EngineeringGraph;
use crate::intent_query::answer_requirement_question_with_intents_dir;
use crate::ontology::load_engineering_ontology;
use crate::relate_store::load_graph_into_relate;
use crate::verdict::verdict_for_analysis;
use ontographia_core::com::CanonicalOntology;
use relate::Database;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::process::Command;

pub const BASELINE_RAW_FILES: &str = "raw_files";
pub const BASELINE_TEXT2CYPHER: &str = "text2cypher";

struct DatasetContext {
    graph: EngineeringGraph,
    database: Database,
    raw_files: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportedPromptRecord {
    pub id: String,
    pub category: String,
    pub dataset: String,
    pub baseline: String,
    pub token_estimator: String,
    pub payload_bytes: u64,
    pub payload_chars: u64,
    pub estimated_input_tokens: u64,
    pub included_files: Vec<String>,
    pub prompt: String,
}

fn load_dataset_context(
    base_dir: &Path,
    mapping_path: &str,
    priora_dir: Option<&Path>,
    ontology: &CanonicalOntology,
    raw_files: Vec<String>,
) -> Result<DatasetContext, String> {
    let graph = build_engineering_graph_with_priora_bundle(base_dir, mapping_path, priora_dir)?;
    let database = load_graph_into_relate(&graph, ontology)?;
    Ok(DatasetContext {
        graph,
        database,
        raw_files,
    })
}

fn node_provenance(node: &crate::graph_types::GraphNode) -> Option<EvalProvenance> {
    let source_file = prop_str(node, "source_file")?.to_string();
    let source_identifier = prop_str(node, "source_identifier")?.to_string();
    let source_sha256 = prop_str(node, "source_sha256")?.to_string();
    Some(EvalProvenance {
        source_file,
        source_identifier,
        source_sha256,
    })
}

fn prop_str<'a>(node: &'a crate::graph_types::GraphNode, key: &str) -> Option<&'a str> {
    match node.properties.get(key)? {
        crate::graph_types::GraphScalar::String(s) => Some(s.as_str()),
        _ => None,
    }
}

fn prop_f64(node: &crate::graph_types::GraphNode, key: &str) -> Option<f64> {
    match node.properties.get(key)? {
        crate::graph_types::GraphScalar::Float(v) => Some(*v),
        crate::graph_types::GraphScalar::Integer(v) => Some(*v as f64),
        _ => None,
    }
}

fn find_node<'a>(
    graph: &'a EngineeringGraph,
    label: &str,
    id: &str,
) -> Option<&'a crate::graph_types::GraphNode> {
    graph.nodes.iter().find(|n| n.label == label && n.id == id)
}

fn find_node_by_qpid<'a>(
    graph: &'a EngineeringGraph,
    label: &str,
    qpid: &str,
) -> Option<&'a crate::graph_types::GraphNode> {
    graph
        .nodes
        .iter()
        .find(|n| n.label == label && prop_str(n, "qpid") == Some(qpid))
}

fn compact_payload_tokens(case: &EvalCase) -> (u64, u64) {
    let compact = serde_json::json!({
        "id": case.id,
        "dataset": case.dataset,
        "query_spec": case.query_spec,
    });
    let text = serde_json::to_string(&compact).unwrap_or_default();
    (text.len() as u64, estimate_tokens(&text))
}

fn execute_case(
    ctx: &DatasetContext,
    ontology: &CanonicalOntology,
    intents_dir: &Path,
    case: &EvalCase,
) -> Result<EvalPrediction, String> {
    let (payload_bytes, estimated_input_tokens) = compact_payload_tokens(case);
    let mut linked_ids = BTreeSet::new();
    let mut provenance = BTreeSet::new();
    let mut priora_refs = BTreeSet::new();

    let verdict = match &case.query_spec {
        EvalQuerySpec::RequirementReview { requirement_id } => {
            match answer_requirement_question_with_intents_dir(
                &ctx.database,
                ontology,
                intents_dir,
                requirement_id,
            ) {
                Ok(answer) => {
                    linked_ids.insert(answer.requirement.id.clone());
                    provenance.insert(EvalProvenance::from(&answer.requirement.source));
                    for part in &answer.parts {
                        linked_ids.insert(part.part_id.clone());
                        provenance.insert(EvalProvenance::from(&part.source));
                    }
                    for analysis in &answer.analyses {
                        linked_ids.insert(analysis.analysis_id.clone());
                        provenance.insert(EvalProvenance::from(&analysis.source));
                    }
                    for pnode in &answer.priora_nodes {
                        linked_ids.insert(pnode.node_id.clone());
                        provenance.insert(EvalProvenance::from(&pnode.source));
                        priora_refs.insert(EvalPrioraRef {
                            snapshot_id: pnode.snapshot_id.clone(),
                            node_id: pnode.node_id.clone(),
                        });
                    }
                    EvalVerdict::from_verdict(&answer.overall_verdict)
                }
                Err(_) => EvalVerdict::Unknown,
            }
        }
        EvalQuerySpec::UnitThresholdCheck {
            requirement_id,
            measured_value,
            measured_unit,
            threshold_operator,
            threshold_value,
            threshold_unit,
            threshold_min,
            threshold_max,
        } => {
            if let Some(ref_id) = requirement_id {
                if let Some(node) = find_node(&ctx.graph, "Requirement", ref_id)
                    .or_else(|| find_node(&ctx.graph, "Analysis", ref_id))
                {
                    linked_ids.insert(node.id.clone());
                    if let Some(prov) = node_provenance(node) {
                        provenance.insert(prov);
                    }
                }
            }
            let v = verdict_for_analysis(
                *measured_value,
                measured_unit,
                *threshold_value,
                Some(threshold_unit.as_str()),
                Some(threshold_operator.as_str()),
                *threshold_min,
                *threshold_max,
            );
            EvalVerdict::from_verdict(&v)
        }
        EvalQuerySpec::QifInspectionCheck {
            qif_result_qpid,
            qif_plan_qpid,
            qif_characteristic_qpid,
            part_id,
            requirement_id,
        } => {
            let res = find_node_by_qpid(&ctx.graph, "InspectionResult", qif_result_qpid);
            let plan = find_node_by_qpid(&ctx.graph, "InspectionPlan", qif_plan_qpid);
            let ch = find_node_by_qpid(
                &ctx.graph,
                "InspectionCharacteristic",
                qif_characteristic_qpid,
            );
            let part = find_node(&ctx.graph, "Part", part_id);
            let req = find_node(&ctx.graph, "Requirement", requirement_id);

            match (res, plan, ch, part, req) {
                (Some(res), Some(plan), Some(ch), Some(part), Some(req)) => {
                    for id in [
                        qif_result_qpid.as_str(),
                        qif_plan_qpid.as_str(),
                        qif_characteristic_qpid.as_str(),
                        part_id.as_str(),
                        requirement_id.as_str(),
                    ] {
                        linked_ids.insert(id.to_string());
                    }
                    for node in [res, plan, ch, part, req] {
                        if let Some(prov) = node_provenance(node) {
                            provenance.insert(prov);
                        }
                    }
                    let measured = prop_f64(res, "measured_value").unwrap_or(f64::NAN);
                    let measured_unit = prop_str(res, "measured_unit").unwrap_or("");
                    let v = verdict_for_analysis(
                        measured,
                        measured_unit,
                        prop_f64(req, "threshold_value"),
                        prop_str(req, "threshold_unit"),
                        prop_str(req, "threshold_operator"),
                        prop_f64(req, "threshold_min"),
                        prop_f64(req, "threshold_max"),
                    );
                    EvalVerdict::from_verdict(&v)
                }
                _ => EvalVerdict::Unknown,
            }
        }
        EvalQuerySpec::QifPmiDefinitionCheck {
            qif_document_qpid,
            qif_characteristic_definition_id,
            qif_characteristic_nominal_id,
            part_id,
            requirement_id,
        } => {
            let pmi = ctx.graph.nodes.iter().find(|n| {
                n.label == "PmiCharacteristicDefinition"
                    && prop_str(n, "document_qpid") == Some(qif_document_qpid.as_str())
                    && prop_str(n, "definition_id")
                        == Some(qif_characteristic_definition_id.as_str())
                    && prop_str(n, "nominal_id") == Some(qif_characteristic_nominal_id.as_str())
            });
            let part = find_node(&ctx.graph, "Part", part_id);
            let req = find_node(&ctx.graph, "Requirement", requirement_id);
            match (pmi, part, req) {
                (Some(pmi), Some(part), Some(req)) => {
                    linked_ids.insert(qif_document_qpid.clone());
                    linked_ids.insert(pmi.id.clone());
                    linked_ids.insert(part_id.clone());
                    linked_ids.insert(requirement_id.clone());
                    for node in [pmi, part, req] {
                        if let Some(prov) = node_provenance(node) {
                            provenance.insert(prov);
                        }
                    }
                    // PMI tolerance definitions only: never fabricate a measurement verdict.
                    EvalVerdict::NotEvaluated
                }
                _ => EvalVerdict::Unknown,
            }
        }
        EvalQuerySpec::PrioraNodeCheck {
            requirement_id,
            priora_snapshot_id,
            priora_node_id,
        } => {
            match answer_requirement_question_with_intents_dir(
                &ctx.database,
                ontology,
                intents_dir,
                requirement_id,
            ) {
                Ok(answer) => {
                    if let Some(pnode) = answer.priora_nodes.iter().find(|n| {
                        n.snapshot_id == *priora_snapshot_id && n.node_id == *priora_node_id
                    }) {
                        linked_ids.insert(answer.requirement.id.clone());
                        linked_ids.insert(pnode.node_id.clone());
                        provenance.insert(EvalProvenance::from(&answer.requirement.source));
                        provenance.insert(EvalProvenance::from(&pnode.source));
                        priora_refs.insert(EvalPrioraRef {
                            snapshot_id: pnode.snapshot_id.clone(),
                            node_id: pnode.node_id.clone(),
                        });
                        EvalVerdict::from_verdict(&answer.overall_verdict)
                    } else {
                        EvalVerdict::Unknown
                    }
                }
                Err(_) => EvalVerdict::Unknown,
            }
        }
        EvalQuerySpec::EntityLookupTrap {
            entity_kind,
            target_id,
            requirement_id,
            priora_snapshot_id,
        } => {
            let exists = match entity_kind.as_str() {
                "requirement" => find_node(&ctx.graph, "Requirement", target_id).is_some(),
                "part" => find_node(&ctx.graph, "Part", target_id).is_some(),
                "qif_result" => {
                    find_node_by_qpid(&ctx.graph, "InspectionResult", target_id).is_some()
                }
                "priora_node" => {
                    if let Some(req_id) = requirement_id {
                        match answer_requirement_question_with_intents_dir(
                            &ctx.database,
                            ontology,
                            intents_dir,
                            req_id,
                        ) {
                            Ok(answer) => answer.priora_nodes.iter().any(|n| {
                                n.node_id == *target_id
                                    && priora_snapshot_id
                                        .as_deref()
                                        .is_none_or(|snap| n.snapshot_id == snap)
                            }),
                            Err(_) => false,
                        }
                    } else {
                        find_node(&ctx.graph, "PrioraNode", target_id).is_some()
                    }
                }
                _ => false,
            };
            if exists {
                return Err(format!(
                    "trap case {} expected nonexistent {entity_kind} '{target_id}', but node exists",
                    case.id
                ));
            }
            EvalVerdict::Unknown
        }
    };

    Ok(EvalPrediction {
        id: case.id.clone(),
        verdict,
        linked_ids: linked_ids.into_iter().collect(),
        provenance: provenance.into_iter().collect(),
        priora_refs: priora_refs.into_iter().collect(),
        payload_bytes,
        estimated_input_tokens,
        usage: None,
        model_id: None,
        note: None,
    })
}

fn load_both_datasets(
    repo_root: &Path,
    ontology: &CanonicalOntology,
) -> Result<(DatasetContext, DatasetContext), String> {
    let samples_raw = vec![
        "samples/mapping.json".to_string(),
        "samples/step/bracket_assembly.step".to_string(),
        "samples/reqif/bracket_requirements.reqif".to_string(),
        "samples/calculix/plate.inp".to_string(),
        "samples/calculix/plate.dat".to_string(),
        "samples/qif/bracket_inspection.qif".to_string(),
        "samples/priora/manifest.json".to_string(),
        "samples/priora/attribution.json".to_string(),
    ];
    let nist_raw = vec![
        "samples/public/nist_ctc_01/mapping.json".to_string(),
        "samples/public/nist_ctc_01/nist_ctc_01_requirements.reqif".to_string(),
        "samples/public/nist_ctc_01/nist_ctc_01_asme1_ap242-e1.stp".to_string(),
        "samples/public/nist_ctc_01/nist_ctc_01_asme1_ap242.qif".to_string(),
    ];

    let samples_ctx = load_dataset_context(
        repo_root,
        "samples/mapping.json",
        None,
        ontology,
        samples_raw,
    )?;
    let nist_ctx = load_dataset_context(
        repo_root,
        "samples/public/nist_ctc_01/mapping.json",
        None,
        ontology,
        nist_raw,
    )?;
    Ok((samples_ctx, nist_ctx))
}

pub fn run_integrated_eval(
    repo_root: &Path,
    suite: &EvalSuite,
) -> Result<Vec<EvalPrediction>, String> {
    let ontology = load_engineering_ontology()?;
    let intents_dir = repo_root.join("intents");
    let (samples_ctx, nist_ctx) = load_both_datasets(repo_root, &ontology)?;

    suite
        .questions
        .iter()
        .map(|case| {
            let ctx = match case.dataset.as_str() {
                "samples" => &samples_ctx,
                "nist_ctc_01" => &nist_ctx,
                other => return Err(format!("unknown dataset {other}")),
            };
            execute_case(ctx, &ontology, &intents_dir, case)
        })
        .collect()
}

fn export_prompt_record(
    case: &EvalCase,
    baseline: &str,
    included_files: Vec<String>,
    prompt: String,
) -> ExportedPromptRecord {
    let payload_bytes = prompt.len() as u64;
    let payload_chars = prompt.chars().count() as u64;
    let estimated_input_tokens = estimate_tokens(&prompt);
    ExportedPromptRecord {
        id: case.id.clone(),
        category: case.category.clone(),
        dataset: case.dataset.clone(),
        baseline: baseline.to_string(),
        token_estimator: TOKEN_ESTIMATOR_ID.to_string(),
        payload_bytes,
        payload_chars,
        estimated_input_tokens,
        included_files,
        prompt,
    }
}

fn strip_expected_verdict(value: &mut serde_json::Value) {
    match value {
        serde_json::Value::Object(map) => {
            map.remove("expected_verdict");
            for child in map.values_mut() {
                strip_expected_verdict(child);
            }
        }
        serde_json::Value::Array(items) => {
            for child in items {
                strip_expected_verdict(child);
            }
        }
        _ => {}
    }
}

/// Render a raw file for the Baseline 1 prompt. Mapping files carry ground-truth
/// expected_verdict labels, so those keys are removed in memory before embedding;
/// the file on disk is never modified.
fn baseline_raw_file_content(rel: &str, content: String) -> Result<String, String> {
    let is_mapping = Path::new(rel)
        .file_name()
        .is_some_and(|name| name == "mapping.json");
    if !is_mapping {
        return Ok(content);
    }
    let mut value: serde_json::Value = serde_json::from_str(&content)
        .map_err(|error| format!("cannot parse mapping file {rel}: {error}"))?;
    strip_expected_verdict(&mut value);
    let mut pretty = serde_json::to_string_pretty(&value)
        .map_err(|error| format!("cannot serialize mapping file {rel}: {error}"))?;
    pretty.push('\n');
    Ok(pretty)
}

pub fn export_baseline_raw_files_prompts(
    repo_root: &Path,
    suite: &EvalSuite,
) -> Result<Vec<ExportedPromptRecord>, String> {
    let ontology = load_engineering_ontology()?;
    let (samples_ctx, nist_ctx) = load_both_datasets(repo_root, &ontology)?;

    let mut out = Vec::with_capacity(suite.questions.len());
    for case in &suite.questions {
        let ctx = match case.dataset.as_str() {
            "samples" => &samples_ctx,
            "nist_ctc_01" => &nist_ctx,
            other => return Err(format!("unknown dataset {other}")),
        };
        let mut prompt = format!(
            "Answer the design-review question using ONLY the raw files below.\nReturn JSON with keys: id, verdict (Pass|Fail|NotEvaluated|Unknown), linked_ids, provenance (source_file, source_identifier, source_sha256), priora_refs.\n\nQuestion ({}): {}\n\n",
            case.id, case.question
        );
        for rel in &ctx.raw_files {
            let content = fs::read_to_string(repo_root.join(rel))
                .map_err(|error| format!("cannot read raw file {rel}: {error}"))?;
            let content = baseline_raw_file_content(rel, content)?;
            prompt.push_str(&format!("=== FILE: {rel} ===\n{content}\n\n"));
        }
        out.push(export_prompt_record(
            case,
            BASELINE_RAW_FILES,
            ctx.raw_files.clone(),
            prompt,
        ));
    }
    Ok(out)
}

pub fn export_baseline_text2cypher_prompts(
    repo_root: &Path,
    suite: &EvalSuite,
) -> Result<Vec<ExportedPromptRecord>, String> {
    let ontology_path = repo_root.join("ontology/engineering.linkml.yaml");
    let ontology_text = fs::read_to_string(&ontology_path)
        .map_err(|error| format!("cannot read ontology file: {error}"))?;
    let mut out = Vec::with_capacity(suite.questions.len());
    for case in &suite.questions {
        let prompt = format!(
            "Write an unconstrained Cypher query against the Relate graph described by the LinkML schema below, then answer the design-review question.\nReturn JSON with keys: id, verdict (Pass|Fail|NotEvaluated|Unknown), linked_ids, provenance (source_file, source_identifier, source_sha256), priora_refs.\n\nQuestion ({}, dataset={}): {}\n\n=== SCHEMA: ontology/engineering.linkml.yaml ===\n{ontology_text}\n",
            case.id, case.dataset, case.question
        );
        out.push(export_prompt_record(
            case,
            BASELINE_TEXT2CYPHER,
            vec!["ontology/engineering.linkml.yaml".to_string()],
            prompt,
        ));
    }
    Ok(out)
}

pub fn write_jsonl<T: Serialize>(path: impl AsRef<Path>, rows: &[T]) -> Result<(), String> {
    let path = path.as_ref();
    let mut buf = String::new();
    for row in rows {
        let line = serde_json::to_string(row)
            .map_err(|error| format!("cannot serialize JSONL row: {error}"))?;
        buf.push_str(&line);
        buf.push('\n');
    }
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|error| {
                format!("cannot create directory {}: {error}", parent.display())
            })?;
        }
    }
    fs::write(path, buf).map_err(|error| format!("cannot write JSONL {}: {error}", path.display()))
}

pub fn read_predictions_jsonl(path: impl AsRef<Path>) -> Result<Vec<EvalPrediction>, String> {
    let path = path.as_ref();
    let raw = fs::read_to_string(path)
        .map_err(|error| format!("cannot read predictions {}: {error}", path.display()))?;
    raw.lines()
        .enumerate()
        .filter(|(_, line)| !line.trim().is_empty())
        .map(|(idx, line)| {
            serde_json::from_str(line).map_err(|error| {
                format!(
                    "cannot parse prediction JSONL {} line {}: {error}",
                    path.display(),
                    idx + 1
                )
            })
        })
        .collect()
}

fn git_head_commit(dir: &Path) -> Option<String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["rev-parse", "HEAD"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8(output.stdout).ok()?.trim().to_string();
    (!text.is_empty()).then_some(text)
}

fn cargo_toml_ontographia_ref(repo_root: &Path) -> Option<String> {
    let raw = fs::read_to_string(repo_root.join("Cargo.toml")).ok()?;
    for line in raw.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with("ontographia-core") {
            continue;
        }
        if trimmed.contains("rev =") {
            let after = trimmed.split("rev =").nth(1)?;
            let rev = after.split('"').nth(1)?.trim().to_string();
            if !rev.is_empty() {
                return Some(rev);
            }
        }
        if let Some((_, rhs)) = trimmed.split_once('=') {
            let version_raw = if rhs.contains("version =") {
                rhs.split("version =").nth(1)?.split('"').nth(1)?
            } else {
                rhs.split('"').nth(1)?
            };
            let version = version_raw.trim().trim_start_matches('=');
            if !version.is_empty() {
                return Some(format!("crates.io:{version}"));
            }
        }
    }
    None
}

pub fn resolve_git_commits_with_overrides(
    repo_root: &Path,
    ontographia_dir: Option<&Path>,
    ontographia_commit_override: Option<&str>,
    priora_dir: Option<&Path>,
    priora_snapshot_override: Option<&str>,
) -> GitCommits {
    let engraphia = git_head_commit(repo_root).unwrap_or_else(|| "unknown".to_string());
    let ontographia = ontographia_dir
        .and_then(git_head_commit)
        .or_else(|| ontographia_commit_override.map(str::to_string))
        .or_else(|| cargo_toml_ontographia_ref(repo_root))
        .unwrap_or_else(|| "unknown".to_string());
    let priora = priora_dir
        .and_then(git_head_commit)
        .or_else(|| priora_snapshot_override.map(str::to_string))
        .unwrap_or_else(|| "unknown".to_string());
    GitCommits {
        engraphia,
        ontographia,
        priora,
    }
}

pub fn resolve_git_commits(
    repo_root: &Path,
    ontographia_dir: Option<&Path>,
    priora_dir: Option<&Path>,
    priora_snapshot_override: Option<&str>,
) -> GitCommits {
    resolve_git_commits_with_overrides(
        repo_root,
        ontographia_dir,
        None,
        priora_dir,
        priora_snapshot_override,
    )
}
