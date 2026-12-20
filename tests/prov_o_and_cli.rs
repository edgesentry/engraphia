mod common;

use common::root;
use engraphia::{
    answer_requirement_question, answer_requirement_question_with_intents_dir,
    build_engineering_graph, emit_answer_provenance, evaluation_activity_iri,
    load_engineering_ontology, load_graph_into_relate, node_entity_iri, snapshot_iri,
    source_file_entity_iri, verdict_entity_iri, AnalysisAnswerRow, PartAnswerRow,
    ProvenanceOptions, RequirementAnswer, RequirementDetails, SourceReference, Verdict,
    DEFAULT_SNAPSHOT_ID,
};
use ontographia_core::prov::priora_node_iri;
use rio_api::model::{Literal, Subject, Term, Triple};
use rio_api::parser::TriplesParser;
use rio_turtle::{TurtleError, TurtleParser};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

const STEP_SHA256: &str = "adfc524fe6ad2d52f1f93502e35cfc5f9c747d93f82cfe145b02bf2164fe11ac";
const REQIF_SHA256: &str = "6c68dc10d0df0f38b1fb087206f5670bf68e6e093828c78c0095ade1a689e819";
const INP_SHA256: &str = "cca70dc6b21b2f381ea718391a3bbc4bdfeebc3a1ea584599e15c250e8265bf0";
const STEP_FILE: &str = "samples/step/bracket_assembly.step";
const REQIF_FILE: &str = "samples/reqif/bracket_requirements.reqif";
const INP_FILE: &str = "samples/calculix/plate.inp";

const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const PROV_ENTITY: &str = "http://www.w3.org/ns/prov#Entity";
const PROV_ACTIVITY: &str = "http://www.w3.org/ns/prov#Activity";
const PROV_SOFTWARE_AGENT: &str = "http://www.w3.org/ns/prov#SoftwareAgent";
const PROV_USED: &str = "http://www.w3.org/ns/prov#used";
const PROV_WAS_GENERATED_BY: &str = "http://www.w3.org/ns/prov#wasGeneratedBy";
const PROV_WAS_DERIVED_FROM: &str = "http://www.w3.org/ns/prov#wasDerivedFrom";
const PROV_WAS_ASSOCIATED_WITH: &str = "http://www.w3.org/ns/prov#wasAssociatedWith";
const PROV_GENERATED_AT_TIME: &str = "http://www.w3.org/ns/prov#generatedAtTime";
const DCTERMS_IDENTIFIER: &str = "http://purl.org/dc/terms/identifier";
const DCTERMS_IS_PART_OF: &str = "http://purl.org/dc/terms/isPartOf";
const RDFS_LABEL: &str = "http://www.w3.org/2000/01/rdf-schema#label";
const SC_SOFTWARE_VERSION: &str = "https://schema.org/softwareVersion";
const XSD_DATE_TIME: &str = "http://www.w3.org/2001/XMLSchema#dateTime";
const OTG_SNAPSHOT_ID: &str = "https://edgesentry.io/ontographia/ontology/provenance#snapshotId";
const ENGRAPHIA_FILE_PATH: &str = "https://edgesentry.io/engraphia/ontology/provenance#filePath";
const ENGRAPHIA_SHA256: &str = "https://edgesentry.io/engraphia/ontology/provenance#sha256";
const ENGRAPHIA_ITEM_KIND: &str = "https://edgesentry.io/engraphia/ontology/provenance#itemKind";
const ENGRAPHIA_SOURCE_FILE: &str =
    "https://edgesentry.io/engraphia/ontology/provenance#sourceFile";
const ENGRAPHIA_SOURCE_IDENTIFIER: &str =
    "https://edgesentry.io/engraphia/ontology/provenance#sourceIdentifier";
const ENGRAPHIA_SOURCE_SHA256: &str =
    "https://edgesentry.io/engraphia/ontology/provenance#sourceSha256";
const ENGRAPHIA_VERDICT: &str = "https://edgesentry.io/engraphia/ontology/provenance#verdict";
const ENGRAPHIA_VERDICT_REASON: &str =
    "https://edgesentry.io/engraphia/ontology/provenance#verdictReason";

type TripleSet = BTreeSet<(String, String, String)>;

fn iri_object(iri: &str) -> String {
    format!("iri:{iri}")
}

fn literal_object(value: &str) -> String {
    format!("literal:simple:{value}")
}

fn typed_literal_object(value: &str, datatype: &str) -> String {
    format!("literal:typed:{datatype}:{value}")
}

fn owned_triple(triple: Triple<'_>) -> (String, String, String) {
    let subject = match triple.subject {
        Subject::NamedNode(node) => node.iri.to_string(),
        other => panic!("PROV-O subject is not an IRI: {other}"),
    };
    let object = match triple.object {
        Term::NamedNode(node) => iri_object(node.iri),
        Term::Literal(Literal::Simple { value }) => literal_object(value),
        Term::Literal(Literal::Typed { value, datatype }) => {
            typed_literal_object(value, datatype.iri)
        }
        other => panic!("PROV-O object is not an IRI or supported literal: {other}"),
    };
    (subject, triple.predicate.iri.to_string(), object)
}

fn parse_turtle(text: &str) -> TripleSet {
    let mut triples = TripleSet::new();
    let mut parser = TurtleParser::new(text.as_bytes(), None);
    parser
        .parse_all(&mut |triple| {
            triples.insert(owned_triple(triple));
            Ok(()) as Result<(), TurtleError>
        })
        .expect("emitted PROV-O Turtle should parse offline");
    triples
}

fn assert_triple(triples: &TripleSet, subject: &str, predicate: &str, object: &str) {
    let triple = (
        subject.to_string(),
        predicate.to_string(),
        object.to_string(),
    );
    assert!(triples.contains(&triple), "missing RDF triple {triple:?}");
}

fn assert_iri_triple(triples: &TripleSet, subject: &str, predicate: &str, object_iri: &str) {
    assert_triple(triples, subject, predicate, &iri_object(object_iri));
}

fn assert_literal_triple(triples: &TripleSet, subject: &str, predicate: &str, value: &str) {
    assert_triple(triples, subject, predicate, &literal_object(value));
}

fn source(file: &str, identifier: &str, sha256: &str) -> SourceReference {
    SourceReference {
        source_file: file.to_string(),
        source_identifier: identifier.to_string(),
        source_sha256: sha256.to_string(),
    }
}

fn answer_from_samples(requirement_id: &str) -> RequirementAnswer {
    let base = root();
    let ontology = load_engineering_ontology().expect("ontology should load");
    let graph = build_engineering_graph(&base, "samples/mapping.json").expect("graph should build");
    let database = load_graph_into_relate(&graph, &ontology).expect("Relate graph should load");
    answer_requirement_question(&database, requirement_id).expect("requirement should answer")
}

fn emitted_for_answer(answer: &RequirementAnswer) -> String {
    emit_answer_provenance(
        answer,
        &ProvenanceOptions {
            snapshot_id: DEFAULT_SNAPSHOT_ID,
            generated_at: None,
        },
    )
}

fn emitted_for_requirement(requirement_id: &str) -> (RequirementAnswer, String, TripleSet) {
    let answer = answer_from_samples(requirement_id);
    let turtle = emitted_for_answer(&answer);
    let reparsed = parse_turtle(&turtle);
    (answer, turtle, reparsed)
}

fn assert_source_file_provenance(triples: &TripleSet, snapshot_id: &str, source: &SourceReference) {
    let file_iri = source_file_entity_iri(snapshot_id, &source.source_file);
    let snapshot = snapshot_iri(snapshot_id);
    assert_iri_triple(triples, &file_iri, RDF_TYPE, PROV_ENTITY);
    assert_literal_triple(triples, &file_iri, DCTERMS_IDENTIFIER, &source.source_file);
    assert_iri_triple(triples, &file_iri, DCTERMS_IS_PART_OF, &snapshot);
    assert_literal_triple(triples, &file_iri, ENGRAPHIA_FILE_PATH, &source.source_file);
    assert_literal_triple(triples, &file_iri, ENGRAPHIA_SHA256, &source.source_sha256);
}

fn assert_item_provenance(
    triples: &TripleSet,
    snapshot_id: &str,
    node_id: &str,
    kind: &str,
    source: &SourceReference,
) {
    let node_iri = node_entity_iri(snapshot_id, node_id);
    assert_eq!(
        node_iri,
        priora_node_iri(snapshot_id, node_id),
        "node entity IRI differs from Ontographia/priora construction"
    );
    let snapshot = snapshot_iri(snapshot_id);
    let file_iri = source_file_entity_iri(snapshot_id, &source.source_file);
    assert_iri_triple(triples, &node_iri, RDF_TYPE, PROV_ENTITY);
    assert_literal_triple(triples, &node_iri, DCTERMS_IDENTIFIER, node_id);
    assert_iri_triple(triples, &node_iri, DCTERMS_IS_PART_OF, &snapshot);
    assert_literal_triple(triples, &node_iri, OTG_SNAPSHOT_ID, snapshot_id);
    assert_literal_triple(triples, &node_iri, ENGRAPHIA_ITEM_KIND, kind);
    assert_literal_triple(
        triples,
        &node_iri,
        ENGRAPHIA_SOURCE_FILE,
        &source.source_file,
    );
    assert_literal_triple(
        triples,
        &node_iri,
        ENGRAPHIA_SOURCE_IDENTIFIER,
        &source.source_identifier,
    );
    assert_literal_triple(
        triples,
        &node_iri,
        ENGRAPHIA_SOURCE_SHA256,
        &source.source_sha256,
    );
    assert_iri_triple(triples, &node_iri, PROV_WAS_DERIVED_FROM, &file_iri);
    assert_source_file_provenance(triples, snapshot_id, source);
}

fn assert_answer_provenance_shape(
    triples: &TripleSet,
    answer: &RequirementAnswer,
    snapshot_id: &str,
) {
    let snapshot = snapshot_iri(snapshot_id);
    let tool = engraphia::engraphia_tool_iri();
    assert_iri_triple(triples, &snapshot, RDF_TYPE, PROV_ENTITY);
    assert_literal_triple(triples, &snapshot, DCTERMS_IDENTIFIER, snapshot_id);
    assert_iri_triple(triples, &tool, RDF_TYPE, PROV_SOFTWARE_AGENT);
    assert_literal_triple(triples, &tool, DCTERMS_IDENTIFIER, "engraphia");
    assert_literal_triple(triples, &tool, RDFS_LABEL, "engraphia 0.1.0");
    assert_literal_triple(triples, &tool, SC_SOFTWARE_VERSION, "0.1.0");

    assert_item_provenance(
        triples,
        snapshot_id,
        &answer.requirement.id,
        "requirement",
        &answer.requirement.source,
    );
    for part in &answer.parts {
        assert_item_provenance(triples, snapshot_id, &part.part_id, "part", &part.source);
    }
    for analysis in &answer.analyses {
        assert_item_provenance(
            triples,
            snapshot_id,
            &analysis.analysis_id,
            "analysis",
            &analysis.source,
        );
    }

    let requirement_node = node_entity_iri(snapshot_id, &answer.requirement.id);
    let evaluation = evaluation_activity_iri(snapshot_id, &answer.requirement.id);
    assert_iri_triple(triples, &evaluation, RDF_TYPE, PROV_ACTIVITY);
    assert_iri_triple(triples, &evaluation, PROV_WAS_ASSOCIATED_WITH, &tool);
    assert_iri_triple(triples, &evaluation, PROV_USED, &snapshot);
    assert_iri_triple(triples, &evaluation, PROV_USED, &requirement_node);
    for part in &answer.parts {
        assert_iri_triple(
            triples,
            &evaluation,
            PROV_USED,
            &node_entity_iri(snapshot_id, &part.part_id),
        );
    }
    for analysis in &answer.analyses {
        assert_iri_triple(
            triples,
            &evaluation,
            PROV_USED,
            &node_entity_iri(snapshot_id, &analysis.analysis_id),
        );
    }

    let verdict = verdict_entity_iri(snapshot_id, &answer.requirement.id);
    assert_iri_triple(triples, &verdict, RDF_TYPE, PROV_ENTITY);
    assert_literal_triple(
        triples,
        &verdict,
        DCTERMS_IDENTIFIER,
        &format!("{}:verdict", answer.requirement.id),
    );
    assert_iri_triple(triples, &verdict, PROV_WAS_GENERATED_BY, &evaluation);
    assert_iri_triple(triples, &verdict, PROV_WAS_DERIVED_FROM, &requirement_node);
    for analysis in &answer.analyses {
        assert_iri_triple(
            triples,
            &verdict,
            PROV_WAS_DERIVED_FROM,
            &node_entity_iri(snapshot_id, &analysis.analysis_id),
        );
    }
}

fn assert_sample_requirement(
    requirement_id: &str,
    expected_verdict: &str,
    expected_reason: Option<&str>,
) {
    let (answer, turtle, triples) = emitted_for_requirement(requirement_id);
    assert_eq!(
        emit_answer_provenance(
            &answer,
            &ProvenanceOptions {
                snapshot_id: DEFAULT_SNAPSHOT_ID,
                generated_at: None,
            },
        ),
        turtle,
        "two emissions differ for {requirement_id}"
    );
    assert_answer_provenance_shape(&triples, &answer, DEFAULT_SNAPSHOT_ID);
    let verdict = verdict_entity_iri(DEFAULT_SNAPSHOT_ID, requirement_id);
    assert_literal_triple(&triples, &verdict, ENGRAPHIA_VERDICT, expected_verdict);
    if let Some(reason) = expected_reason {
        assert_literal_triple(&triples, &verdict, ENGRAPHIA_VERDICT_REASON, reason);
    }
    let generated = (
        verdict,
        PROV_GENERATED_AT_TIME.to_string(),
        typed_literal_object("2024-01-01T00:00:00Z", XSD_DATE_TIME),
    );
    assert!(
        !triples
            .iter()
            .any(|triple| triple.0 == generated.0 && triple.1 == generated.1),
        "caller-independent output must not contain a generated timestamp"
    );
}

#[test]
fn eng_req_001_provenance_parses_and_links_the_passing_answer() {
    assert_sample_requirement("ENG-REQ-001", "pass", None);
}

#[test]
fn eng_req_002_provenance_parses_and_links_the_failing_answer() {
    assert_sample_requirement("ENG-REQ-002", "fail", None);
}

#[test]
fn eng_req_003_provenance_parses_and_links_the_not_evaluated_answer() {
    assert_sample_requirement(
        "ENG-REQ-003",
        "not_evaluated",
        Some("requirement has no threshold and no verifying analysis"),
    );
}

#[test]
fn node_and_file_iris_use_priora_percent_encoding_and_literals_are_escaped() {
    let weird_source = source("dir/a file#.txt", "line\n\"quoted\"", "abc123");
    let answer = RequirementAnswer {
        requirement: RequirementDetails {
            id: "REQ/ strange #1".to_string(),
            threshold_value: Some(1.0),
            threshold_unit: Some("mm".to_string()),
            threshold_operator: Some("le".to_string()),
            threshold_min: None,
            threshold_max: None,
            source: weird_source.clone(),
        },
        parts: vec![PartAnswerRow {
            part_id: "PART/ odd one".to_string(),
            requirement_threshold_value: Some(1.0),
            requirement_threshold_unit: Some("mm".to_string()),
            source: weird_source.clone(),
        }],
        analyses: vec![AnalysisAnswerRow {
            analysis_id: "ANALYSIS/ odd one".to_string(),
            maximum_displacement: 0.5,
            displacement_unit: "mm".to_string(),
            requirement_threshold_value: Some(1.0),
            requirement_threshold_unit: Some("mm".to_string()),
            requirement_threshold_operator: Some("le".to_string()),
            source: weird_source,
            verdict: Verdict::Pass,
        }],
        priora_nodes: Vec::new(),
        overall_verdict: Verdict::Pass,
    };
    let turtle = emitted_for_answer(&answer);
    assert!(turtle.contains("REQ%2F%20strange%20%231"), "{turtle}");
    assert!(turtle.contains("PART%2F%20odd%20one"), "{turtle}");
    assert!(turtle.contains("dir%2Fa%20file%23.txt"), "{turtle}");
    let triples = parse_turtle(&turtle);
    for node_id in ["REQ/ strange #1", "PART/ odd one", "ANALYSIS/ odd one"] {
        let node_iri = node_entity_iri(DEFAULT_SNAPSHOT_ID, node_id);
        assert_eq!(node_iri, priora_node_iri(DEFAULT_SNAPSHOT_ID, node_id));
        assert_literal_triple(&triples, &node_iri, DCTERMS_IDENTIFIER, node_id);
        assert_literal_triple(
            &triples,
            &node_iri,
            ENGRAPHIA_SOURCE_IDENTIFIER,
            "line\n\"quoted\"",
        );
    }
    assert!(
        turtle.contains(r#"engraphia:sourceIdentifier "line\n\"quoted\"""#),
        "raw Turtle should escape newlines and quotes: {turtle}"
    );
}

#[test]
fn caller_supplied_intents_dir_matches_the_committed_default_behavior() {
    let base = root();
    let ontology = load_engineering_ontology().expect("ontology should load");
    let graph = build_engineering_graph(&base, "samples/mapping.json").expect("graph should build");
    let database = load_graph_into_relate(&graph, &ontology).expect("Relate graph should load");
    for requirement_id in ["ENG-REQ-001", "ENG-REQ-002", "ENG-REQ-003"] {
        let custom = answer_requirement_question_with_intents_dir(
            &database,
            &ontology,
            &base.join("intents"),
            requirement_id,
        )
        .expect("caller-supplied intents should answer");
        let default = answer_requirement_question(&database, requirement_id)
            .expect("committed intents should answer");
        assert_eq!(custom, default, "{requirement_id} answers differ");
    }
}

fn run_cli(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_engraphia"))
        .args(args)
        .current_dir(root())
        .output()
        .expect("engraphia CLI should start")
}

fn successful_stdout(args: &[&str]) -> Vec<u8> {
    let output = run_cli(args);
    assert!(
        output.status.success(),
        "CLI failed with status {:?}: {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

fn expected_file(path: &str) -> Vec<u8> {
    fs::read(root().join(path)).unwrap_or_else(|error| panic!("cannot read {path}: {error}"))
}

fn cli_base_args(requirement_id: &str) -> Vec<String> {
    [
        "--samples-dir",
        "samples",
        "--intents-dir",
        "intents",
        "--requirement",
        requirement_id,
    ]
    .into_iter()
    .map(str::to_string)
    .collect()
}

fn cli_arg_refs(args: &[String]) -> Vec<&str> {
    args.iter().map(String::as_str).collect()
}

#[test]
fn cli_default_and_prov_only_outputs_match_expected_files_byte_for_byte() {
    for (requirement_id, json_path) in [
        ("ENG-REQ-001", "tests/expected/eng_req_001.json"),
        ("ENG-REQ-002", "tests/expected/eng_req_002.json"),
        ("ENG-REQ-003", "tests/expected/eng_req_003.json"),
    ] {
        let args = cli_base_args(requirement_id);
        let stdout = successful_stdout(&cli_arg_refs(&args));
        assert_eq!(
            stdout,
            expected_file(json_path),
            "{requirement_id} JSON stdout differs"
        );
    }
    for (requirement_id, turtle_path) in [
        ("ENG-REQ-001", "tests/expected/eng_req_001.prov.ttl"),
        ("ENG-REQ-002", "tests/expected/eng_req_002.prov.ttl"),
    ] {
        let mut args = cli_base_args(requirement_id);
        args.push("--prov-only".to_string());
        let stdout = successful_stdout(&cli_arg_refs(&args));
        assert_eq!(
            stdout,
            expected_file(turtle_path),
            "{requirement_id} PROV-O stdout differs"
        );
    }
}

#[test]
fn cli_combined_prov_output_and_prov_out_file_are_exact_and_parseable() {
    let json = expected_file("tests/expected/eng_req_001.json");
    let turtle = expected_file("tests/expected/eng_req_001.prov.ttl");
    let mut expected_combined = json.clone();
    expected_combined.extend_from_slice(b"\n# --- PROV-O ---\n");
    expected_combined.extend_from_slice(&turtle);

    let mut args = cli_base_args("ENG-REQ-001");
    args.push("--prov-o".to_string());
    let stdout = successful_stdout(&cli_arg_refs(&args));
    assert_eq!(stdout, expected_combined, "combined output differs");

    struct TempFileGuard(std::path::PathBuf);
    impl Drop for TempFileGuard {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }
    let out_path =
        std::env::temp_dir().join(format!("engraphia-prov-o-test-{}.ttl", std::process::id()));
    let _guard = TempFileGuard(out_path.clone());
    let out_path_text = out_path.to_string_lossy().into_owned();
    let mut args = cli_base_args("ENG-REQ-001");
    args.push("--prov-out".to_string());
    args.push(out_path_text);
    let stdout = successful_stdout(&cli_arg_refs(&args));
    assert_eq!(stdout, json, "--prov-out should keep stdout as answer JSON");
    let written = fs::read(&out_path).expect("PROV-O output file should exist");
    assert_eq!(written, turtle, "written PROV-O file differs");
    parse_turtle(&String::from_utf8(written).expect("PROV-O file should be UTF-8"));
}

#[test]
fn consecutive_cli_runs_are_byte_identical_for_json_and_prov_o() {
    for requirement_id in ["ENG-REQ-001", "ENG-REQ-002", "ENG-REQ-003"] {
        for extra in [Vec::new(), vec!["--prov-only".to_string()]] {
            let mut first_args = cli_base_args(requirement_id);
            first_args.extend(extra.iter().cloned());
            let mut second_args = cli_base_args(requirement_id);
            second_args.extend(extra);
            let first = successful_stdout(&cli_arg_refs(&first_args));
            let second = successful_stdout(&cli_arg_refs(&second_args));
            assert_eq!(
                first, second,
                "{requirement_id} CLI output is not byte-identical"
            );
        }
    }
}

#[test]
fn caller_supplied_snapshot_and_generated_at_are_deterministic_in_prov_o() {
    let snapshot = "snapshot/with space";
    let generated_at = "2024-03-04T05:06:07Z";
    let make_args = || {
        let mut args = cli_base_args("ENG-REQ-001");
        for value in [
            "--prov-only",
            "--snapshot-id",
            snapshot,
            "--generated-at",
            generated_at,
        ] {
            args.push(value.to_string());
        }
        args
    };
    let first = successful_stdout(&cli_arg_refs(&make_args()));
    let second = successful_stdout(&cli_arg_refs(&make_args()));
    assert_eq!(first, second, "custom PROV-O output is not deterministic");
    let text = String::from_utf8(first).expect("PROV-O should be UTF-8");
    assert!(text.contains("snapshot%2Fwith%20space"), "{text}");
    let triples = parse_turtle(&text);
    let snapshot_iri = snapshot_iri(snapshot);
    assert_literal_triple(&triples, &snapshot_iri, DCTERMS_IDENTIFIER, snapshot);
    let verdict = verdict_entity_iri(snapshot, "ENG-REQ-001");
    assert_triple(
        &triples,
        &verdict,
        PROV_GENERATED_AT_TIME,
        &typed_literal_object(generated_at, XSD_DATE_TIME),
    );
    assert_iri_triple(
        &triples,
        &verdict,
        PROV_WAS_GENERATED_BY,
        &evaluation_activity_iri(snapshot, "ENG-REQ-001"),
    );
}

#[test]
fn cli_errors_are_nonzero_and_help_is_successful() {
    let output = run_cli(&cli_arg_refs(&cli_base_args("ENG-REQ-999")));
    assert!(!output.status.success(), "unknown requirement must fail");
    assert!(output.stdout.is_empty(), "error path must not print stdout");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("unknown requirement id ENG-REQ-999"),
        "unexpected stderr: {stderr}"
    );

    let output = run_cli(&[]);
    assert!(!output.status.success(), "missing arguments must fail");
    assert!(output.stdout.is_empty(), "error path must not print stdout");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("missing required option"),
        "unexpected stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let output = run_cli(&["--definitely-unknown"]);
    assert!(!output.status.success(), "an unknown option must fail");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("unknown option"),
        "unexpected stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let output = run_cli(&["--help"]);
    assert!(output.status.success(), "--help should succeed");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("Usage: engraphia"),
        "unexpected help: {stdout}"
    );
}

#[test]
fn expected_sample_hashes_are_present_in_golden_prov_files() {
    for (path, requirement_id, verdict) in [
        ("tests/expected/eng_req_001.prov.ttl", "ENG-REQ-001", "pass"),
        ("tests/expected/eng_req_002.prov.ttl", "ENG-REQ-002", "fail"),
    ] {
        let bytes = expected_file(path);
        let text = String::from_utf8(bytes).expect("expected Turtle should be UTF-8");
        for sha256 in [STEP_SHA256, REQIF_SHA256, INP_SHA256] {
            assert!(text.contains(sha256), "{path} misses hash {sha256}");
        }
        for file in [STEP_FILE, REQIF_FILE, INP_FILE] {
            assert!(text.contains(file), "{path} misses file {file}");
        }
        let triples = parse_turtle(&text);
        let verdict_iri = verdict_entity_iri(DEFAULT_SNAPSHOT_ID, requirement_id);
        assert_literal_triple(&triples, &verdict_iri, ENGRAPHIA_VERDICT, verdict);
    }
}

#[test]
fn paths_used_by_tests_exist() {
    for path in [
        "samples/step/bracket_assembly.step",
        "samples/reqif/bracket_requirements.reqif",
        "samples/calculix/plate.inp",
        "samples/calculix/plate.dat",
        "samples/mapping.json",
    ] {
        assert!(Path::new(&root().join(path)).is_file(), "{path} is missing");
    }
}
