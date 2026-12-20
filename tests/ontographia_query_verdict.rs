mod common;

use common::root;
use engraphia::{
    answer_requirement_question, build_engineering_graph, build_engineering_graph_from_mapping,
    compile_analyses_verifying_requirement, compile_intent_json_with_ontology,
    compile_parts_for_requirement, compile_requirement_by_id, evaluate_requirement_verdict,
    load_engineering_ontology, load_graph_into_relate, read_mapping, sha256_file,
    AnalysisAnswerRow, AnalysisRequirementLink, Mapping, PartAnswerRow, RequirementAnswer,
    RequirementDetails, SourceFileProvenance, SourceReference, Verdict,
    ANALYSES_VERIFYING_REQUIREMENT_INTENT_PATH, PARTS_FOR_REQUIREMENT_INTENT_PATH,
    REQUIREMENT_BY_ID_INTENT_PATH, REQUIREMENT_ID_PLACEHOLDER,
};
use ontographia_core::intent::{Direction, Intent};
use relate::Value;
use std::fs;

const STEP_SHA256: &str = "adfc524fe6ad2d52f1f93502e35cfc5f9c747d93f82cfe145b02bf2164fe11ac";
const REQIF_SHA256: &str = "6c68dc10d0df0f38b1fb087206f5670bf68e6e093828c78c0095ade1a689e819";
const INP_SHA256: &str = "cca70dc6b21b2f381ea718391a3bbc4bdfeebc3a1ea584599e15c250e8265bf0";
const STEP_FILE: &str = "samples/step/bracket_assembly.step";
const REQIF_FILE: &str = "samples/reqif/bracket_requirements.reqif";
const INP_FILE: &str = "samples/calculix/plate.inp";
const ANALYSIS_ID: &str = "ENG-CCX-PLATE-STATIC-001";
const ANALYSIS_MAXIMUM_MM: f64 = 0.14057238068413694;

fn source(file: &str, identifier: &str, sha256: &str) -> SourceReference {
    SourceReference {
        source_file: file.to_string(),
        source_identifier: identifier.to_string(),
        source_sha256: sha256.to_string(),
    }
}

fn requirement(id: &str, threshold: Option<f64>) -> RequirementDetails {
    RequirementDetails {
        id: id.to_string(),
        threshold_value: threshold,
        threshold_unit: threshold.map(|_| "mm".to_string()),
        threshold_operator: threshold.map(|_| "le".to_string()),
        threshold_min: None,
        threshold_max: None,
        source: source(REQIF_FILE, id, REQIF_SHA256),
    }
}

fn plate_row(threshold: Option<f64>) -> PartAnswerRow {
    PartAnswerRow {
        part_id: "ENG-PLATE".to_string(),
        requirement_threshold_value: threshold,
        requirement_threshold_unit: threshold.map(|_| "mm".to_string()),
        source: source(STEP_FILE, "#20", STEP_SHA256),
    }
}

fn rib_row(threshold: Option<f64>) -> PartAnswerRow {
    PartAnswerRow {
        part_id: "ENG-RIB".to_string(),
        requirement_threshold_value: threshold,
        requirement_threshold_unit: threshold.map(|_| "mm".to_string()),
        source: source(STEP_FILE, "#30", STEP_SHA256),
    }
}

fn analysis_row(threshold: Option<f64>, verdict: Verdict) -> AnalysisAnswerRow {
    AnalysisAnswerRow {
        analysis_id: ANALYSIS_ID.to_string(),
        maximum_displacement: ANALYSIS_MAXIMUM_MM,
        displacement_unit: "mm".to_string(),
        requirement_threshold_value: threshold,
        requirement_threshold_unit: threshold.map(|_| "mm".to_string()),
        requirement_threshold_operator: threshold.map(|_| "le".to_string()),
        source: source(INP_FILE, ANALYSIS_ID, INP_SHA256),
        verdict,
    }
}

fn answer_from_scratch(requirement_id: &str) -> Result<RequirementAnswer, String> {
    let base = root();
    let ontology = load_engineering_ontology()?;
    let graph = build_engineering_graph(&base, "samples/mapping.json")?;
    let database = load_graph_into_relate(&graph, &ontology)?;
    answer_requirement_question(&database, requirement_id)
}

fn answer_with_modified_mapping(
    requirement_id: &str,
    modify: impl FnOnce(&mut Mapping),
) -> Result<RequirementAnswer, String> {
    let base = root();
    let ontology = load_engineering_ontology()?;
    let mut mapping = read_mapping(&base.join("samples/mapping.json"))?;
    modify(&mut mapping);
    let mapping_source = SourceFileProvenance {
        file_name: "samples/mapping.json".to_string(),
        sha256: sha256_file(&base.join("samples/mapping.json"))?,
    };
    let graph = build_engineering_graph_from_mapping(
        &base,
        "samples/mapping.json",
        &mapping,
        &mapping_source,
    )?;
    let database = load_graph_into_relate(&graph, &ontology)?;
    answer_requirement_question(&database, requirement_id)
}

fn assert_close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() <= 1e-15,
        "actual {actual:.17} differs from expected {expected:.17}"
    );
}

fn assert_requirement(actual: &RequirementDetails, expected: &RequirementDetails) {
    assert_eq!(actual.id, expected.id);
    assert_eq!(actual.source, expected.source);
    assert_eq!(actual.threshold_unit, expected.threshold_unit);
    assert_eq!(actual.threshold_operator, expected.threshold_operator);
    match (actual.threshold_value, expected.threshold_value) {
        (Some(actual), Some(expected)) => assert_close(actual, expected),
        (None, None) => {}
        other => panic!("threshold mismatch: {other:?}"),
    }
}

fn assert_part_rows(actual: &[PartAnswerRow], expected: &[PartAnswerRow]) {
    assert_eq!(actual.len(), expected.len());
    for (actual, expected) in actual.iter().zip(expected) {
        assert_eq!(actual.part_id, expected.part_id);
        assert_eq!(actual.source, expected.source);
        assert_eq!(
            actual.requirement_threshold_unit,
            expected.requirement_threshold_unit
        );
        match (
            actual.requirement_threshold_value,
            expected.requirement_threshold_value,
        ) {
            (Some(actual), Some(expected)) => assert_close(actual, expected),
            (None, None) => {}
            other => panic!("part row threshold mismatch: {other:?}"),
        }
    }
}

fn assert_analysis_rows(actual: &[AnalysisAnswerRow], expected: &[AnalysisAnswerRow]) {
    assert_eq!(actual.len(), expected.len());
    for (actual, expected) in actual.iter().zip(expected) {
        assert_eq!(actual.analysis_id, expected.analysis_id);
        assert_eq!(actual.source, expected.source);
        assert_eq!(actual.verdict, expected.verdict);
        assert_eq!(actual.displacement_unit, expected.displacement_unit);
        assert_eq!(
            actual.requirement_threshold_unit,
            expected.requirement_threshold_unit
        );
        assert_eq!(
            actual.requirement_threshold_operator,
            expected.requirement_threshold_operator
        );
        assert_close(actual.maximum_displacement, expected.maximum_displacement);
        match (
            actual.requirement_threshold_value,
            expected.requirement_threshold_value,
        ) {
            (Some(actual), Some(expected)) => assert_close(actual, expected),
            (None, None) => {}
            other => panic!("analysis row threshold mismatch: {other:?}"),
        }
    }
}

fn assert_answer(answer: &RequirementAnswer, expected: &RequirementAnswer) {
    assert_requirement(&answer.requirement, &expected.requirement);
    assert_part_rows(&answer.parts, &expected.parts);
    assert_analysis_rows(&answer.analyses, &expected.analyses);
    assert_eq!(answer.overall_verdict, expected.overall_verdict);
}

fn expected_answer(id: &str, threshold: Option<f64>, verdict: Verdict) -> RequirementAnswer {
    RequirementAnswer {
        requirement: requirement(id, threshold),
        parts: vec![plate_row(threshold)],
        analyses: vec![analysis_row(threshold, verdict.clone())],
        priora_nodes: Vec::new(),
        overall_verdict: verdict,
    }
}

#[test]
fn eng_req_001_has_expected_rows_and_passes() {
    let answer = answer_from_scratch("ENG-REQ-001").expect("ENG-REQ-001 answer");
    let expected = expected_answer("ENG-REQ-001", Some(0.20), Verdict::Pass);
    assert_answer(&answer, &expected);
}

#[test]
fn eng_req_002_has_expected_rows_and_fails() {
    let answer = answer_from_scratch("ENG-REQ-002").expect("ENG-REQ-002 answer");
    let expected = expected_answer("ENG-REQ-002", Some(0.10), Verdict::Fail);
    assert_answer(&answer, &expected);
}

#[test]
fn eng_req_003_is_explicitly_not_evaluated() {
    let answer = answer_from_scratch("ENG-REQ-003").expect("ENG-REQ-003 answer");
    let reason = "requirement has no threshold and no verifying analysis".to_string();
    let expected = RequirementAnswer {
        requirement: requirement("ENG-REQ-003", None),
        parts: vec![rib_row(None)],
        analyses: Vec::new(),
        priora_nodes: Vec::new(),
        overall_verdict: Verdict::NotEvaluated {
            reason: reason.clone(),
        },
    };
    assert_answer(&answer, &expected);
    match &answer.overall_verdict {
        Verdict::NotEvaluated { reason: actual } => assert_eq!(actual, &reason),
        other => panic!("unexpected verdict {other:?}"),
    }
}

#[test]
fn one_sided_missing_inputs_are_not_evaluated_through_relate_answers() {
    let without_analysis = answer_with_modified_mapping("ENG-REQ-001", |mapping| {
        mapping
            .analysis_verifies_requirement
            .retain(|link| link.reqif_spec_object_identifier != "ENG-REQ-001");
    })
    .expect("threshold without an analysis should still answer");
    assert_eq!(without_analysis.parts.len(), 1);
    assert!(without_analysis.analyses.is_empty());
    assert_eq!(
        without_analysis.overall_verdict,
        Verdict::NotEvaluated {
            reason: "requirement has no verifying analysis".to_string()
        }
    );

    let without_threshold = answer_with_modified_mapping("ENG-REQ-003", |mapping| {
        mapping
            .analysis_verifies_requirement
            .push(AnalysisRequirementLink {
                analysis_case_id: ANALYSIS_ID.to_string(),
                reqif_spec_object_identifier: "ENG-REQ-003".to_string(),
                expected_verdict: "pass".to_string(),
            });
    })
    .expect("analysis without a threshold should still answer");
    assert_eq!(without_threshold.parts.len(), 1);
    assert_eq!(without_threshold.analyses.len(), 1);
    assert_eq!(
        without_threshold.analyses[0].verdict,
        Verdict::NotEvaluated {
            reason: "requirement has no threshold".to_string()
        }
    );
    assert_eq!(
        without_threshold.overall_verdict,
        without_threshold.analyses[0].verdict
    );
}

#[test]
fn unknown_requirement_id_is_an_error_naming_it() {
    let error = answer_from_scratch("ENG-REQ-999").expect_err("unknown id must fail");
    assert!(
        error.contains("unknown requirement id ENG-REQ-999"),
        "{error}"
    );
}

#[test]
fn fresh_graphs_give_identical_rows_verdicts_and_serialized_answers() {
    for requirement_id in ["ENG-REQ-001", "ENG-REQ-002", "ENG-REQ-003"] {
        let first = answer_from_scratch(requirement_id).expect("first answer");
        let second = answer_from_scratch(requirement_id).expect("second answer");
        assert_eq!(first, second, "{requirement_id} rows or verdict differ");
        let first_json = serde_json::to_string(&first).expect("serialize first answer");
        let second_json = serde_json::to_string(&second).expect("serialize second answer");
        assert_eq!(first_json, second_json, "{requirement_id} JSON differs");
    }
}

#[test]
fn non_finite_maximum_or_threshold_is_not_evaluated() {
    for (maximum, threshold) in [
        (f64::NAN, 0.20),
        (0.14, f64::NAN),
        (f64::INFINITY, 0.20),
        (0.14, f64::NEG_INFINITY),
    ] {
        assert!(matches!(
            engraphia::verdict_for_analysis(
                maximum,
                "mm",
                Some(threshold),
                Some("mm"),
                Some("le"),
                None,
                None,
            ),
            Verdict::NotEvaluated { .. }
        ));
    }
    let mut rows = vec![
        analysis_row(Some(0.20), Verdict::Pass),
        AnalysisAnswerRow {
            analysis_id: "ENG-CCX-OTHER-001".to_string(),
            maximum_displacement: f64::NAN,
            ..analysis_row(Some(0.20), Verdict::Pass)
        },
    ];
    let overall = evaluate_requirement_verdict(&requirement("ENG-REQ-001", Some(0.20)), &mut rows);
    assert_eq!(rows[0].verdict, Verdict::Pass);
    assert!(matches!(overall, Verdict::NotEvaluated { .. }));
}

#[test]
fn committed_intents_parse_and_keep_the_requirement_placeholder() {
    let mut seen_directions = Vec::new();
    for relative_path in [
        REQUIREMENT_BY_ID_INTENT_PATH,
        PARTS_FOR_REQUIREMENT_INTENT_PATH,
        ANALYSES_VERIFYING_REQUIREMENT_INTENT_PATH,
    ] {
        let path = root().join(relative_path);
        let raw = fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("cannot read {relative_path}: {error}"));
        assert!(raw.contains(REQUIREMENT_ID_PLACEHOLDER));
        let value: serde_json::Value =
            serde_json::from_str(&raw).expect("intent JSON should parse");
        let intent: Intent =
            serde_json::from_value(value).expect("intent should parse as Ontographia Intent");
        assert!(
            intent
                .filter
                .iter()
                .any(|filter| filter.value.as_str() == Some(REQUIREMENT_ID_PLACEHOLDER)),
            "{relative_path} loses the requirement placeholder"
        );
        if let Some(step) = intent.traverse.first() {
            seen_directions.push((step.relationship.clone(), step.direction));
        }
    }
    assert!(seen_directions.contains(&("applies_to".to_string(), Direction::Out)));
    assert!(seen_directions.contains(&("verifies".to_string(), Direction::In)));
}

#[test]
fn ontographia_compiles_committed_intents_to_parameter_bound_schema_cypher() {
    let requirement_id = "ENG-REQ-001";
    let compiled_requirement =
        compile_requirement_by_id(requirement_id).expect("compile requirement lookup");
    let compiled_parts =
        compile_parts_for_requirement(requirement_id).expect("compile parts intent");
    let compiled_analyses =
        compile_analyses_verifying_requirement(requirement_id).expect("compile analyses intent");
    for compiled in [&compiled_requirement, &compiled_parts, &compiled_analyses] {
        assert!(compiled.query.contains("$param_0"), "{}", compiled.query);
        assert!(compiled.query.contains("Requirement"), "{}", compiled.query);
        assert_eq!(
            compiled.params.get("param_0"),
            Some(&Value::String(requirement_id.into()))
        );
    }
    assert!(compiled_parts.query.contains("applies_to"));
    assert!(compiled_parts.query.contains("Part"));
    assert!(compiled_parts.query.contains("ORDER BY part.id ASC"));
    assert!(compiled_analyses.query.contains("verifies"));
    assert!(compiled_analyses.query.contains("Analysis"));
    assert!(compiled_analyses.query.contains("ORDER BY analysis.id ASC"));
    assert!(compiled_requirement
        .query
        .contains("ORDER BY requirement.id ASC"));
}

#[test]
fn ontographia_rejects_classes_and_properties_absent_from_the_schema() {
    let ontology = load_engineering_ontology().expect("ontology should load");
    let unknown_class = serde_json::json!({
        "start": {"class": "MissingClass", "alias": "requirement"},
        "filter": [{"alias": "requirement", "property": "id", "op": "eq", "value": "$requirement_id"}],
        "return": [{"alias": "requirement", "property": "id", "as_name": "requirement_id"}]
    });
    let error = compile_intent_json_with_ontology(
        "unknown-class",
        &ontology,
        &unknown_class,
        "ENG-REQ-001",
    )
    .expect_err("an absent class must not compile");
    assert!(error.contains("unknown class"), "{error}");

    let unknown_property = serde_json::json!({
        "start": {"class": "Requirement", "alias": "requirement"},
        "filter": [{"alias": "requirement", "property": "missing_property", "op": "eq", "value": "$requirement_id"}],
        "return": [{"alias": "requirement", "property": "id", "as_name": "requirement_id"}]
    });
    let error = compile_intent_json_with_ontology(
        "unknown-property",
        &ontology,
        &unknown_property,
        "ENG-REQ-001",
    )
    .expect_err("an absent property must not compile");
    assert!(error.contains("unknown property"), "{error}");
}

#[test]
fn several_analyses_get_row_verdicts_and_any_failure_controls_the_overall_verdict() {
    let mut rows = vec![
        analysis_row(
            Some(0.20),
            Verdict::NotEvaluated {
                reason: "unset".to_string(),
            },
        ),
        AnalysisAnswerRow {
            analysis_id: "ENG-CCX-OTHER-001".to_string(),
            maximum_displacement: 0.25,
            ..analysis_row(
                Some(0.20),
                Verdict::NotEvaluated {
                    reason: "unset".to_string(),
                },
            )
        },
    ];
    let overall = evaluate_requirement_verdict(&requirement("ENG-REQ-001", Some(0.20)), &mut rows);
    assert_eq!(rows[0].verdict, Verdict::Pass);
    assert_eq!(rows[1].verdict, Verdict::Fail);
    assert_eq!(overall, Verdict::Fail);
}

#[test]
fn one_sided_missing_inputs_are_not_evaluated_with_reasons() {
    let mut no_rows = Vec::new();
    let overall =
        evaluate_requirement_verdict(&requirement("ENG-REQ-001", Some(0.20)), &mut no_rows);
    assert_eq!(
        overall,
        Verdict::NotEvaluated {
            reason: "requirement has no verifying analysis".to_string()
        }
    );

    let mut rows = vec![analysis_row(None, Verdict::Pass)];
    let overall = evaluate_requirement_verdict(&requirement("ENG-REQ-003", None), &mut rows);
    assert_eq!(
        overall,
        Verdict::NotEvaluated {
            reason: "requirement has no threshold".to_string()
        }
    );
    assert_eq!(rows[0].verdict, overall);
}
