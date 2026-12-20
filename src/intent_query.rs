use crate::ontology::load_engineering_ontology;
use crate::query_prov::answer_with_compiled_queries;
use crate::verdict::RequirementAnswer;
use ontographia_core::com::CanonicalOntology;
use ontographia_core::emit::{emit_query, Dialect};
use ontographia_core::intent::{FilterOp, Intent};
use ontographia_core::validate::{build_ast, validate_intent, ValidatedIntent};
use relate::{Database, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const REQUIREMENT_ID_PLACEHOLDER: &str = "$requirement_id";
pub const REQUIREMENT_BY_ID_INTENT_PATH: &str = "intents/requirement_by_id.json";
pub const PARTS_FOR_REQUIREMENT_INTENT_PATH: &str = "intents/parts_for_requirement.json";
pub const ANALYSES_VERIFYING_REQUIREMENT_INTENT_PATH: &str =
    "intents/analyses_verifying_requirement.json";
pub const PRIORA_FOR_REQUIREMENT_INTENT_PATH: &str = "intents/priora_for_requirement.json";

#[derive(Debug, Clone, PartialEq)]
pub struct CompiledIntentQuery {
    pub intent_path: String,
    pub bound_intent: serde_json::Value,
    pub query: String,
    pub params: BTreeMap<String, Value>,
}

fn manifest_path(relative_path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(relative_path)
}

fn replace_requirement_id_in_filters(
    filters: &mut [serde_json::Value],
    requirement_id: &str,
) -> bool {
    let mut replaced = false;
    for filter in filters {
        let Some(value) = filter.get_mut("value") else {
            continue;
        };
        if value.as_str() == Some(REQUIREMENT_ID_PLACEHOLDER) {
            *value = serde_json::Value::String(requirement_id.to_string());
            replaced = true;
        } else if let Some(items) = value.as_array_mut() {
            for item in items {
                if item.as_str() == Some(REQUIREMENT_ID_PLACEHOLDER) {
                    *item = serde_json::Value::String(requirement_id.to_string());
                    replaced = true;
                }
            }
        }
    }
    replaced
}

pub fn bind_requirement_id(
    intent_json: &serde_json::Value,
    requirement_id: &str,
) -> Result<serde_json::Value, String> {
    let mut bound = intent_json.clone();
    let mut replaced = false;
    if let Some(filters) = bound
        .get_mut("filter")
        .and_then(serde_json::Value::as_array_mut)
    {
        replaced |= replace_requirement_id_in_filters(filters, requirement_id);
    }
    if let Some(not_exists) = bound
        .get_mut("not_exists")
        .and_then(serde_json::Value::as_array_mut)
    {
        for sub_pattern in not_exists {
            if let Some(filters) = sub_pattern
                .get_mut("filter")
                .and_then(serde_json::Value::as_array_mut)
            {
                replaced |= replace_requirement_id_in_filters(filters, requirement_id);
            }
        }
    }
    if replaced {
        Ok(bound)
    } else {
        Err(format!(
            "intent has no {REQUIREMENT_ID_PLACEHOLDER} filter value"
        ))
    }
}

fn relate_scalar_value(value: &serde_json::Value) -> Result<Value, String> {
    match value {
        serde_json::Value::String(text) => Ok(Value::String(text.as_str().into())),
        serde_json::Value::Bool(flag) => Ok(Value::Bool(*flag)),
        serde_json::Value::Number(number) => {
            if let Some(integer) = number.as_i64() {
                Ok(Value::Int(integer))
            } else {
                number
                    .as_f64()
                    .map(Value::Float)
                    .ok_or_else(|| format!("unsupported numeric parameter value {number}"))
            }
        }
        other => Err(format!("unsupported structured parameter value {other}")),
    }
}

fn relate_param_value(value: &serde_json::Value, op: Option<FilterOp>) -> Result<Value, String> {
    if op == Some(FilterOp::In) {
        if let Some(items) = value.as_array() {
            let values = items
                .iter()
                .map(relate_scalar_value)
                .collect::<Result<Vec<_>, String>>()?;
            return Ok(Value::List(values.into()));
        }
    }
    relate_scalar_value(value)
}

fn filter_op_for_param(validated: &ValidatedIntent, param_name: &str) -> Option<FilterOp> {
    let index = param_name.strip_prefix("param_")?.parse::<usize>().ok()?;
    let intent = validated.intent();
    if index < intent.filter.len() {
        return Some(intent.filter[index].op);
    }
    let mut offset = intent.filter.len();
    for sub_pattern in &intent.not_exists {
        if index < offset + sub_pattern.filter.len() {
            return Some(sub_pattern.filter[index - offset].op);
        }
        offset += sub_pattern.filter.len();
    }
    None
}

fn compile_error(intent_path: &str, error: impl std::fmt::Display) -> String {
    format!("cannot compile Ontographia intent {intent_path}: {error}")
}

pub fn compile_intent_json_with_ontology(
    intent_path: &str,
    ontology: &CanonicalOntology,
    intent_json: &serde_json::Value,
    requirement_id: &str,
) -> Result<CompiledIntentQuery, String> {
    let bound_intent = bind_requirement_id(intent_json, requirement_id)
        .map_err(|error| compile_error(intent_path, error))?;
    let intent: Intent = serde_json::from_value(bound_intent.clone())
        .map_err(|error| compile_error(intent_path, error))?;
    let validated =
        validate_intent(ontology, intent).map_err(|error| compile_error(intent_path, error))?;
    let ast = build_ast(ontology, &validated).map_err(|error| compile_error(intent_path, error))?;
    let emitted = emit_query(Dialect::Cypher25, &ast, validated.params())
        .map_err(|error| compile_error(intent_path, error))?;
    let params = emitted
        .params
        .iter()
        .map(|(name, value)| {
            let op = filter_op_for_param(&validated, name);
            relate_param_value(value, op).map(|value| (name.clone(), value))
        })
        .collect::<Result<BTreeMap<String, Value>, String>>()
        .map_err(|error| compile_error(intent_path, error))?;
    Ok(CompiledIntentQuery {
        intent_path: intent_path.to_string(),
        bound_intent,
        query: emitted.query,
        params,
    })
}

pub fn compile_intent_file_with_ontology(
    intent_path: impl AsRef<Path>,
    ontology: &CanonicalOntology,
    requirement_id: &str,
) -> Result<CompiledIntentQuery, String> {
    let path = intent_path.as_ref();
    let label = path.display().to_string();
    let raw = std::fs::read_to_string(path)
        .map_err(|error| format!("cannot read intent {label}: {error}"))?;
    let intent_json: serde_json::Value = serde_json::from_str(&raw)
        .map_err(|error| format!("cannot parse intent {label}: {error}"))?;
    compile_intent_json_with_ontology(&label, ontology, &intent_json, requirement_id)
}

pub fn compile_intent_file(
    intent_path: impl AsRef<Path>,
    requirement_id: &str,
) -> Result<CompiledIntentQuery, String> {
    let ontology = load_engineering_ontology()?;
    compile_intent_file_with_ontology(intent_path, &ontology, requirement_id)
}

fn compile_committed_intent_with_ontology(
    relative_path: &str,
    ontology: &CanonicalOntology,
    requirement_id: &str,
) -> Result<CompiledIntentQuery, String> {
    compile_intent_file_with_ontology(manifest_path(relative_path), ontology, requirement_id)
}

pub fn compile_requirement_by_id(requirement_id: &str) -> Result<CompiledIntentQuery, String> {
    let ontology = load_engineering_ontology()?;
    compile_committed_intent_with_ontology(REQUIREMENT_BY_ID_INTENT_PATH, &ontology, requirement_id)
}

pub fn compile_parts_for_requirement(requirement_id: &str) -> Result<CompiledIntentQuery, String> {
    let ontology = load_engineering_ontology()?;
    compile_committed_intent_with_ontology(
        PARTS_FOR_REQUIREMENT_INTENT_PATH,
        &ontology,
        requirement_id,
    )
}

pub fn compile_analyses_verifying_requirement(
    requirement_id: &str,
) -> Result<CompiledIntentQuery, String> {
    let ontology = load_engineering_ontology()?;
    compile_committed_intent_with_ontology(
        ANALYSES_VERIFYING_REQUIREMENT_INTENT_PATH,
        &ontology,
        requirement_id,
    )
}

pub fn compile_priora_for_requirement(requirement_id: &str) -> Result<CompiledIntentQuery, String> {
    let ontology = load_engineering_ontology()?;
    compile_committed_intent_with_ontology(
        PRIORA_FOR_REQUIREMENT_INTENT_PATH,
        &ontology,
        requirement_id,
    )
}

pub fn answer_requirement_question_with_intents_dir(
    database: &Database,
    ontology: &CanonicalOntology,
    intents_dir: &Path,
    requirement_id: &str,
) -> Result<RequirementAnswer, String> {
    let requirement_query = compile_intent_file_with_ontology(
        intents_dir.join("requirement_by_id.json"),
        ontology,
        requirement_id,
    )?;
    let parts_query = compile_intent_file_with_ontology(
        intents_dir.join("parts_for_requirement.json"),
        ontology,
        requirement_id,
    )?;
    let analyses_query = compile_intent_file_with_ontology(
        intents_dir.join("analyses_verifying_requirement.json"),
        ontology,
        requirement_id,
    )?;
    let priora_query = compile_intent_file_with_ontology(
        intents_dir.join("priora_for_requirement.json"),
        ontology,
        requirement_id,
    )?;
    answer_with_compiled_queries(
        database,
        requirement_id,
        &requirement_query,
        &parts_query,
        &analyses_query,
        &priora_query,
    )
}

pub fn answer_requirement_question(
    database: &Database,
    requirement_id: &str,
) -> Result<RequirementAnswer, String> {
    let ontology = load_engineering_ontology()?;
    answer_requirement_question_with_intents_dir(
        database,
        &ontology,
        &manifest_path("intents"),
        requirement_id,
    )
}
