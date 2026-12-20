use crate::ontology::load_engineering_ontology;
use crate::verdict::{
    evaluate_requirement_verdict, AnalysisAnswerRow, PartAnswerRow, RequirementAnswer,
    RequirementDetails, SourceReference, Verdict,
};
use ontographia_core::com::CanonicalOntology;
use ontographia_core::emit::{emit_query, Dialect};
use ontographia_core::intent::{FilterOp, Intent};
use ontographia_core::validate::{build_ast, validate_intent, ValidatedIntent};
use relate::{Connection, Database, QueryResult, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const REQUIREMENT_ID_PLACEHOLDER: &str = "$requirement_id";
pub const REQUIREMENT_BY_ID_INTENT_PATH: &str = "intents/requirement_by_id.json";
pub const PARTS_FOR_REQUIREMENT_INTENT_PATH: &str = "intents/parts_for_requirement.json";
pub const ANALYSES_VERIFYING_REQUIREMENT_INTENT_PATH: &str =
    "intents/analyses_verifying_requirement.json";

const REQUIREMENT_COLUMNS: [&str; 5] = [
    "requirement_id",
    "requirement_max_displacement_mm",
    "requirement_source_file",
    "requirement_source_identifier",
    "requirement_source_sha256",
];
const PART_COLUMNS: [&str; 9] = [
    "requirement_id",
    "requirement_max_displacement_mm",
    "requirement_source_file",
    "requirement_source_identifier",
    "requirement_source_sha256",
    "part_id",
    "part_source_file",
    "part_source_identifier",
    "part_source_sha256",
];
const ANALYSIS_COLUMNS: [&str; 10] = [
    "requirement_id",
    "requirement_max_displacement_mm",
    "requirement_source_file",
    "requirement_source_identifier",
    "requirement_source_sha256",
    "analysis_id",
    "analysis_maximum_displacement_mm",
    "analysis_source_file",
    "analysis_source_identifier",
    "analysis_source_sha256",
];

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

fn execute_compiled(
    conn: &mut Connection,
    compiled: &CompiledIntentQuery,
) -> Result<QueryResult, String> {
    conn.query_with_params(&compiled.query, compiled.params.clone())
        .map_err(|error| format!("cannot execute {}: {error}", compiled.intent_path))
}

fn expect_columns(
    result: &QueryResult,
    expected: &[&str],
    intent_path: &str,
) -> Result<(), String> {
    let actual = result
        .header
        .columns
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>();
    if actual == expected {
        Ok(())
    } else {
        Err(format!(
            "{intent_path} returned columns {actual:?}, expected {expected:?}"
        ))
    }
}

fn value_at<'a>(row: &'a [Value], index: usize, column: &str) -> Result<&'a Value, String> {
    row.get(index)
        .ok_or_else(|| format!("result row misses column {column}"))
}

fn string_at(row: &[Value], index: usize, column: &str) -> Result<String, String> {
    value_at(row, index, column)?
        .as_string()
        .map(str::to_string)
        .ok_or_else(|| format!("result column {column} is not a string"))
}

fn optional_float_at(row: &[Value], index: usize, column: &str) -> Result<Option<f64>, String> {
    let value = value_at(row, index, column)?;
    if value.is_null() {
        return Ok(None);
    }
    value
        .as_number()
        .map(Some)
        .ok_or_else(|| format!("result column {column} is not numeric or null"))
}

fn float_at(row: &[Value], index: usize, column: &str) -> Result<f64, String> {
    value_at(row, index, column)?
        .as_number()
        .ok_or_else(|| format!("result column {column} is not numeric"))
}

fn source_at(row: &[Value], first_index: usize, prefix: &str) -> Result<SourceReference, String> {
    Ok(SourceReference {
        source_file: string_at(row, first_index, &format!("{prefix}_source_file"))?,
        source_identifier: string_at(row, first_index + 1, &format!("{prefix}_source_identifier"))?,
        source_sha256: string_at(row, first_index + 2, &format!("{prefix}_source_sha256"))?,
    })
}

fn decode_requirement_row(row: &[Value]) -> Result<RequirementDetails, String> {
    Ok(RequirementDetails {
        id: string_at(row, 0, "requirement_id")?,
        max_displacement_mm: optional_float_at(row, 1, "requirement_max_displacement_mm")?,
        source: source_at(row, 2, "requirement")?,
    })
}

fn check_requirement_projection(
    row: &[Value],
    requirement: &RequirementDetails,
    intent_path: &str,
) -> Result<(), String> {
    let projected = decode_requirement_row(row)?;
    if projected == *requirement {
        Ok(())
    } else {
        Err(format!(
            "{intent_path} returned inconsistent requirement projection {projected:?}"
        ))
    }
}

fn decode_part_row(
    row: &[Value],
    requirement: &RequirementDetails,
) -> Result<PartAnswerRow, String> {
    check_requirement_projection(row, requirement, PARTS_FOR_REQUIREMENT_INTENT_PATH)?;
    Ok(PartAnswerRow {
        part_id: string_at(row, 5, "part_id")?,
        requirement_max_displacement_mm: requirement.max_displacement_mm,
        source: source_at(row, 6, "part")?,
    })
}

fn decode_analysis_row(
    row: &[Value],
    requirement: &RequirementDetails,
) -> Result<AnalysisAnswerRow, String> {
    check_requirement_projection(row, requirement, ANALYSES_VERIFYING_REQUIREMENT_INTENT_PATH)?;
    let maximum_displacement_mm = float_at(row, 6, "analysis_maximum_displacement_mm")?;
    Ok(AnalysisAnswerRow {
        analysis_id: string_at(row, 5, "analysis_id")?,
        maximum_displacement_mm,
        requirement_max_displacement_mm: requirement.max_displacement_mm,
        source: source_at(row, 7, "analysis")?,
        verdict: Verdict::NotEvaluated {
            reason: "verdict has not been computed".to_string(),
        },
    })
}

fn sort_parts(rows: &mut [PartAnswerRow]) {
    rows.sort_by(|left, right| {
        (
            left.part_id.as_str(),
            left.source.source_file.as_str(),
            left.source.source_identifier.as_str(),
            left.source.source_sha256.as_str(),
        )
            .cmp(&(
                right.part_id.as_str(),
                right.source.source_file.as_str(),
                right.source.source_identifier.as_str(),
                right.source.source_sha256.as_str(),
            ))
    });
}

fn sort_analyses(rows: &mut [AnalysisAnswerRow]) {
    rows.sort_by(|left, right| {
        (
            left.analysis_id.as_str(),
            left.source.source_file.as_str(),
            left.source.source_identifier.as_str(),
            left.source.source_sha256.as_str(),
        )
            .cmp(&(
                right.analysis_id.as_str(),
                right.source.source_file.as_str(),
                right.source.source_identifier.as_str(),
                right.source.source_sha256.as_str(),
            ))
    });
}

fn answer_with_compiled_queries(
    database: &Database,
    requirement_id: &str,
    requirement_query: &CompiledIntentQuery,
    parts_query: &CompiledIntentQuery,
    analyses_query: &CompiledIntentQuery,
) -> Result<RequirementAnswer, String> {
    let mut conn = database
        .connect()
        .map_err(|error| format!("cannot connect to Relate database: {error}"))?;

    let requirement_result = execute_compiled(&mut conn, requirement_query)?;
    expect_columns(
        &requirement_result,
        &REQUIREMENT_COLUMNS,
        &requirement_query.intent_path,
    )?;
    if requirement_result.rows.is_empty() {
        return Err(format!("unknown requirement id {requirement_id}"));
    }
    if requirement_result.rows.len() != 1 {
        return Err(format!(
            "requirement id {requirement_id} matched {} nodes",
            requirement_result.rows.len()
        ));
    }
    let requirement = decode_requirement_row(&requirement_result.rows[0])?;

    let part_result = execute_compiled(&mut conn, parts_query)?;
    expect_columns(&part_result, &PART_COLUMNS, &parts_query.intent_path)?;
    let mut parts = part_result
        .rows
        .iter()
        .map(|row| decode_part_row(row, &requirement))
        .collect::<Result<Vec<_>, String>>()?;
    sort_parts(&mut parts);

    let analysis_result = execute_compiled(&mut conn, analyses_query)?;
    expect_columns(
        &analysis_result,
        &ANALYSIS_COLUMNS,
        &analyses_query.intent_path,
    )?;
    let mut analyses = analysis_result
        .rows
        .iter()
        .map(|row| decode_analysis_row(row, &requirement))
        .collect::<Result<Vec<_>, String>>()?;
    sort_analyses(&mut analyses);

    let overall_verdict =
        evaluate_requirement_verdict(requirement.max_displacement_mm, &mut analyses);
    Ok(RequirementAnswer {
        requirement,
        parts,
        analyses,
        overall_verdict,
    })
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
    answer_with_compiled_queries(
        database,
        requirement_id,
        &requirement_query,
        &parts_query,
        &analyses_query,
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
