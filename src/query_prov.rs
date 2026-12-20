use crate::intent_query::{
    compile_intent_file_with_ontology, CompiledIntentQuery,
    ANALYSES_VERIFYING_REQUIREMENT_INTENT_PATH, PARTS_FOR_REQUIREMENT_INTENT_PATH,
    PRIORA_FOR_REQUIREMENT_INTENT_PATH,
};
use crate::prov::{
    emit_answer_provenance, evaluation_activity_iri, verdict_entity_iri, ProvenanceOptions,
    TurtleGraph,
};
use crate::turtle_merge::merge_turtle;
use crate::verdict::{
    evaluate_requirement_verdict, AnalysisAnswerRow, PartAnswerRow, PrioraNodeAnswerRow,
    RequirementAnswer, RequirementDetails, SourceReference, Verdict,
};
use ontographia_core::com::CanonicalOntology;
use ontographia_core::emit::Dialect;
use ontographia_core::intent::Intent;
use ontographia_core::prov::{
    emit_query_provenance, percent_encode, priora_node_iri, priora_snapshot_iri, QueryProvenance,
    QueryProvenanceInput, ReferencedNode, ONTOGRAPHIA_QUERY_BASE_IRI,
};
use relate::{Connection, Database, QueryResult, Value};
use serde_json::{Map as JsonMap, Number as JsonNumber, Value as JsonValue};
use std::collections::BTreeSet;
use std::path::Path;

pub const REQUIREMENT_BY_ID_ROLE: &str = "requirement_by_id";
pub const PARTS_FOR_REQUIREMENT_ROLE: &str = "parts_for_requirement";
pub const ANALYSES_VERIFYING_REQUIREMENT_ROLE: &str = "analyses_verifying_requirement";
pub const PRIORA_FOR_REQUIREMENT_ROLE: &str = "priora_for_requirement";

const REQUIREMENT_COLUMNS: [&str; 9] = [
    "requirement_id",
    "requirement_threshold_value",
    "requirement_threshold_unit",
    "requirement_threshold_operator",
    "requirement_threshold_min",
    "requirement_threshold_max",
    "requirement_source_file",
    "requirement_source_identifier",
    "requirement_source_sha256",
];
const PART_COLUMNS: [&str; 13] = [
    "requirement_id",
    "requirement_threshold_value",
    "requirement_threshold_unit",
    "requirement_threshold_operator",
    "requirement_threshold_min",
    "requirement_threshold_max",
    "requirement_source_file",
    "requirement_source_identifier",
    "requirement_source_sha256",
    "part_id",
    "part_source_file",
    "part_source_identifier",
    "part_source_sha256",
];
const ANALYSIS_COLUMNS: [&str; 15] = [
    "requirement_id",
    "requirement_threshold_value",
    "requirement_threshold_unit",
    "requirement_threshold_operator",
    "requirement_threshold_min",
    "requirement_threshold_max",
    "requirement_source_file",
    "requirement_source_identifier",
    "requirement_source_sha256",
    "analysis_id",
    "analysis_maximum_displacement",
    "analysis_displacement_unit",
    "analysis_source_file",
    "analysis_source_identifier",
    "analysis_source_sha256",
];
const PRIORA_COLUMNS: [&str; 17] = [
    "requirement_id",
    "requirement_threshold_value",
    "requirement_threshold_unit",
    "requirement_threshold_operator",
    "requirement_threshold_min",
    "requirement_threshold_max",
    "requirement_source_file",
    "requirement_source_identifier",
    "requirement_source_sha256",
    "priora_snapshot_id",
    "priora_node_id",
    "priora_node_kind",
    "priora_source_url",
    "priora_license",
    "priora_source_file",
    "priora_source_identifier",
    "priora_source_sha256",
];

#[derive(Debug, Clone, PartialEq)]
pub struct ExecutedIntentQuery {
    pub role: &'static str,
    pub compiled: CompiledIntentQuery,
    pub columns: Vec<String>,
    pub answer_rows: Vec<JsonValue>,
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

fn optional_string_at(row: &[Value], index: usize, column: &str) -> Result<Option<String>, String> {
    let value = value_at(row, index, column)?;
    if value.is_null() {
        return Ok(None);
    }
    value
        .as_string()
        .map(|s| Some(s.to_string()))
        .ok_or_else(|| format!("result column {column} is not a string or null"))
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
        threshold_value: optional_float_at(row, 1, "requirement_threshold_value")?,
        threshold_unit: optional_string_at(row, 2, "requirement_threshold_unit")?,
        threshold_operator: optional_string_at(row, 3, "requirement_threshold_operator")?,
        threshold_min: optional_float_at(row, 4, "requirement_threshold_min")?,
        threshold_max: optional_float_at(row, 5, "requirement_threshold_max")?,
        source: source_at(row, 6, "requirement")?,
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
        part_id: string_at(row, 9, "part_id")?,
        requirement_threshold_value: requirement.threshold_value,
        requirement_threshold_unit: requirement.threshold_unit.clone(),
        source: source_at(row, 10, "part")?,
    })
}

fn decode_analysis_row(
    row: &[Value],
    requirement: &RequirementDetails,
) -> Result<AnalysisAnswerRow, String> {
    check_requirement_projection(row, requirement, ANALYSES_VERIFYING_REQUIREMENT_INTENT_PATH)?;
    let maximum_displacement = float_at(row, 10, "analysis_maximum_displacement")?;
    let displacement_unit = string_at(row, 11, "analysis_displacement_unit")?;
    Ok(AnalysisAnswerRow {
        analysis_id: string_at(row, 9, "analysis_id")?,
        maximum_displacement,
        displacement_unit,
        requirement_threshold_value: requirement.threshold_value,
        requirement_threshold_unit: requirement.threshold_unit.clone(),
        requirement_threshold_operator: requirement.threshold_operator.clone(),
        source: source_at(row, 12, "analysis")?,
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

fn decode_priora_row(
    row: &[Value],
    requirement: &RequirementDetails,
) -> Result<PrioraNodeAnswerRow, String> {
    check_requirement_projection(row, requirement, PRIORA_FOR_REQUIREMENT_INTENT_PATH)?;
    Ok(PrioraNodeAnswerRow {
        snapshot_id: string_at(row, 9, "priora_snapshot_id")?,
        node_id: string_at(row, 10, "priora_node_id")?,
        node_kind: string_at(row, 11, "priora_node_kind")?,
        source_url: string_at(row, 12, "priora_source_url")?,
        license: string_at(row, 13, "priora_license")?,
        source: source_at(row, 14, "priora")?,
    })
}

fn sort_priora_nodes(rows: &mut [PrioraNodeAnswerRow]) {
    rows.sort_by(|left, right| {
        (
            left.snapshot_id.as_str(),
            left.node_id.as_str(),
            left.node_kind.as_str(),
            left.source_url.as_str(),
            left.source.source_file.as_str(),
            left.source.source_identifier.as_str(),
            left.source.source_sha256.as_str(),
        )
            .cmp(&(
                right.snapshot_id.as_str(),
                right.node_id.as_str(),
                right.node_kind.as_str(),
                right.source_url.as_str(),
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

fn json_value(value: &Value, column: &str) -> Result<JsonValue, String> {
    match value {
        Value::Null => Ok(JsonValue::Null),
        Value::Bool(value) => Ok(JsonValue::Bool(*value)),
        Value::Int(value) => Ok(JsonValue::Number((*value).into())),
        Value::Float(value) => JsonNumber::from_f64(*value)
            .map(JsonValue::Number)
            .ok_or_else(|| format!("result column {column} contains a non-finite float")),
        Value::String(value) => Ok(JsonValue::String(value.to_string())),
        _ => Err(format!(
            "result column {column} contains an unsupported Relate value"
        )),
    }
}

fn answer_rows(result: &QueryResult) -> Result<Vec<JsonValue>, String> {
    result
        .rows
        .iter()
        .map(|row| {
            if row.len() != result.header.columns.len() {
                return Err("result row width differs from its column header".to_string());
            }
            let mut object = JsonMap::new();
            for (column, value) in result.header.columns.iter().zip(row) {
                object.insert(column.clone(), json_value(value, column)?);
            }
            Ok(JsonValue::Object(object))
        })
        .collect()
}

fn trace_result(
    role: &'static str,
    compiled: &CompiledIntentQuery,
    result: &QueryResult,
) -> Result<ExecutedIntentQuery, String> {
    Ok(ExecutedIntentQuery {
        role,
        compiled: compiled.clone(),
        columns: result.header.columns.clone(),
        answer_rows: answer_rows(result)?,
    })
}

fn answer_with_optional_traces(
    database: &Database,
    requirement_id: &str,
    requirement_query: &CompiledIntentQuery,
    parts_query: &CompiledIntentQuery,
    analyses_query: &CompiledIntentQuery,
    priora_query: &CompiledIntentQuery,
    capture_traces: bool,
) -> Result<(RequirementAnswer, Vec<ExecutedIntentQuery>), String> {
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
    let requirement_trace = capture_traces
        .then(|| {
            trace_result(
                REQUIREMENT_BY_ID_ROLE,
                requirement_query,
                &requirement_result,
            )
        })
        .transpose()?;

    let part_result = execute_compiled(&mut conn, parts_query)?;
    expect_columns(&part_result, &PART_COLUMNS, &parts_query.intent_path)?;
    let mut parts = part_result
        .rows
        .iter()
        .map(|row| decode_part_row(row, &requirement))
        .collect::<Result<Vec<_>, String>>()?;
    sort_parts(&mut parts);
    let part_trace = capture_traces
        .then(|| trace_result(PARTS_FOR_REQUIREMENT_ROLE, parts_query, &part_result))
        .transpose()?;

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
    let analysis_trace = capture_traces
        .then(|| {
            trace_result(
                ANALYSES_VERIFYING_REQUIREMENT_ROLE,
                analyses_query,
                &analysis_result,
            )
        })
        .transpose()?;

    let priora_result = execute_compiled(&mut conn, priora_query)?;
    expect_columns(&priora_result, &PRIORA_COLUMNS, &priora_query.intent_path)?;
    let mut priora_nodes = priora_result
        .rows
        .iter()
        .map(|row| decode_priora_row(row, &requirement))
        .collect::<Result<Vec<_>, String>>()?;
    sort_priora_nodes(&mut priora_nodes);
    priora_nodes.dedup_by(|left, right| {
        left.snapshot_id == right.snapshot_id && left.node_id == right.node_id
    });
    let priora_trace = capture_traces
        .then(|| trace_result(PRIORA_FOR_REQUIREMENT_ROLE, priora_query, &priora_result))
        .transpose()?;

    let overall_verdict = evaluate_requirement_verdict(&requirement, &mut analyses);
    let answer = RequirementAnswer {
        requirement,
        parts,
        analyses,
        priora_nodes,
        overall_verdict,
    };
    let traces = match (requirement_trace, part_trace, analysis_trace, priora_trace) {
        (Some(requirement), Some(parts), Some(analyses), Some(priora)) => {
            vec![requirement, parts, analyses, priora]
        }
        _ => Vec::new(),
    };
    Ok((answer, traces))
}

pub(crate) fn answer_with_compiled_queries(
    database: &Database,
    requirement_id: &str,
    requirement_query: &CompiledIntentQuery,
    parts_query: &CompiledIntentQuery,
    analyses_query: &CompiledIntentQuery,
    priora_query: &CompiledIntentQuery,
) -> Result<RequirementAnswer, String> {
    answer_with_optional_traces(
        database,
        requirement_id,
        requirement_query,
        parts_query,
        analyses_query,
        priora_query,
        false,
    )
    .map(|(answer, _)| answer)
}

pub fn answer_requirement_question_with_query_traces(
    database: &Database,
    ontology: &CanonicalOntology,
    intents_dir: &Path,
    requirement_id: &str,
) -> Result<(RequirementAnswer, Vec<ExecutedIntentQuery>), String> {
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
    answer_with_optional_traces(
        database,
        requirement_id,
        &requirement_query,
        &parts_query,
        &analyses_query,
        &priora_query,
        true,
    )
}

fn referenced_nodes(
    answer: &RequirementAnswer,
    trace: &ExecutedIntentQuery,
) -> Result<Vec<ReferencedNode>, String> {
    let mut ids = BTreeSet::new();
    ids.insert(answer.requirement.id.clone());
    match trace.role {
        REQUIREMENT_BY_ID_ROLE => {}
        PARTS_FOR_REQUIREMENT_ROLE => {
            ids.extend(answer.parts.iter().map(|part| part.part_id.clone()));
        }
        ANALYSES_VERIFYING_REQUIREMENT_ROLE => {
            ids.extend(
                answer
                    .analyses
                    .iter()
                    .map(|analysis| analysis.analysis_id.clone()),
            );
        }
        PRIORA_FOR_REQUIREMENT_ROLE => {
            ids.extend(answer.parts.iter().map(|part| part.part_id.clone()));
        }
        role => return Err(format!("unknown executed Intent query role {role}")),
    }
    Ok(ids.into_iter().map(ReferencedNode::new).collect())
}

pub fn emit_intent_query_provenance(
    answer: &RequirementAnswer,
    trace: &ExecutedIntentQuery,
    ontology: &CanonicalOntology,
    options: &ProvenanceOptions<'_>,
) -> Result<QueryProvenance, String> {
    let intent: Intent = serde_json::from_value(trace.compiled.bound_intent.clone())
        .map_err(|error| format!("cannot decode bound Intent for {}: {error}", trace.role))?;
    let provenance = emit_query_provenance(QueryProvenanceInput {
        ontology,
        intent: &intent,
        dialect: Dialect::Cypher25,
        snapshot_id: options.snapshot_id,
        referenced_nodes: &referenced_nodes(answer, trace)?,
        answer_rows: &trace.answer_rows,
        run_id: None,
        generated_at: options.generated_at,
    })
    .map_err(|error| {
        format!(
            "cannot emit Ontographia provenance for {}: {error}",
            trace.role
        )
    })?;
    if !provenance.validation_passed {
        return Err(format!(
            "Ontographia validation failed for {}: {}",
            trace.role,
            provenance
                .validation_violation
                .as_deref()
                .unwrap_or("unknown validation error")
        ));
    }
    let emitted_query = provenance
        .emitted_query
        .as_ref()
        .ok_or_else(|| format!("Ontographia omitted the compiled query for {}", trace.role))?;
    if emitted_query.query != trace.compiled.query {
        return Err(format!(
            "Ontographia provenance Cypher differs from executed Cypher for {}",
            trace.role
        ));
    }
    Ok(provenance)
}

pub fn emit_joined_provenance(
    answer: &RequirementAnswer,
    traces: &[ExecutedIntentQuery],
    ontology: &CanonicalOntology,
    options: &ProvenanceOptions<'_>,
) -> Result<String, String> {
    let mut graph = TurtleGraph::default();
    merge_turtle(&mut graph, &emit_answer_provenance(answer, options))
        .map_err(|error| format!("cannot merge engraphia provenance: {error}"))?;

    let evaluation = evaluation_activity_iri(options.snapshot_id, &answer.requirement.id);
    let verdict = verdict_entity_iri(options.snapshot_id, &answer.requirement.id);
    for trace in traces {
        let query_provenance = emit_intent_query_provenance(answer, trace, ontology, options)?;
        let run_base = format!(
            "{ONTOGRAPHIA_QUERY_BASE_IRI}/{}",
            percent_encode(&query_provenance.run_id)
        );
        merge_turtle(&mut graph, &query_provenance.turtle).map_err(|error| {
            format!(
                "cannot merge Ontographia provenance for {}: {error}",
                trace.role
            )
        })?;
        let answer_iri = format!("{run_base}#answer");
        let execution_iri = format!("{run_base}#execution");
        if trace.role == PRIORA_FOR_REQUIREMENT_ROLE {
            for node in &answer.priora_nodes {
                let p_snapshot = priora_snapshot_iri(&node.snapshot_id);
                let p_node = priora_node_iri(&node.snapshot_id, &node.node_id);
                graph.add_iri(&execution_iri, "prov:used", &p_snapshot);
                graph.add_iri(&execution_iri, "prov:used", &p_node);
                graph.add_iri(&answer_iri, "prov:wasDerivedFrom", &p_node);
            }
        }
        graph.add_iri(&evaluation, "prov:used", &answer_iri);
        graph.add_iri(&verdict, "prov:wasDerivedFrom", &answer_iri);
    }
    Ok(graph.render())
}
