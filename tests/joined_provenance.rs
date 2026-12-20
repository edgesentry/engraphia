mod common;

use common::{manifest_value, root};
use engraphia::{
    answer_requirement_question_with_query_traces, build_engineering_graph, emit_answer_provenance,
    emit_intent_query_provenance, emit_joined_provenance, evaluation_activity_iri,
    load_engineering_ontology, load_graph_into_relate, node_entity_iri, snapshot_iri,
    source_file_entity_iri, verdict_entity_iri, ExecutedIntentQuery, ProvenanceOptions,
    RequirementAnswer, SourceReference, ANALYSES_VERIFYING_REQUIREMENT_ROLE, DEFAULT_SNAPSHOT_ID,
    PARTS_FOR_REQUIREMENT_ROLE, PRIORA_FOR_REQUIREMENT_ROLE, REQUIREMENT_BY_ID_ROLE,
};
use ontographia_core::com::CanonicalOntology;
use ontographia_core::emit::Dialect;
use ontographia_core::intent::Intent;
use ontographia_core::prov::{
    emit_query_provenance, percent_encode, QueryProvenance, QueryProvenanceInput, ReferencedNode,
    ONTOGRAPHIA_QUERY_BASE_IRI,
};
use rio_api::model::{Literal, Subject, Term, Triple};
use rio_api::parser::TriplesParser;
use rio_turtle::{TurtleError, TurtleParser};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

const REQUIRED_ONTOGRAPHIA_VERSION: &str = "0.2.0";
const STEP_SHA256: &str = "adfc524fe6ad2d52f1f93502e35cfc5f9c747d93f82cfe145b02bf2164fe11ac";
const REQIF_SHA256: &str = "6c68dc10d0df0f38b1fb087206f5670bf68e6e093828c78c0095ade1a689e819";
const INP_SHA256: &str = "cca70dc6b21b2f381ea718391a3bbc4bdfeebc3a1ea584599e15c250e8265bf0";
const STEP_FILE: &str = "samples/step/bracket_assembly.step";
const REQIF_FILE: &str = "samples/reqif/bracket_requirements.reqif";
const INP_FILE: &str = "samples/calculix/plate.inp";
const GENERATED_AT: &str = "2024-03-04T05:06:07Z";

const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const PROV_ENTITY: &str = "http://www.w3.org/ns/prov#Entity";
const PROV_USED: &str = "http://www.w3.org/ns/prov#used";
const PROV_WAS_GENERATED_BY: &str = "http://www.w3.org/ns/prov#wasGeneratedBy";
const PROV_WAS_DERIVED_FROM: &str = "http://www.w3.org/ns/prov#wasDerivedFrom";
const PROV_GENERATED_AT_TIME: &str = "http://www.w3.org/ns/prov#generatedAtTime";
const DCTERMS_IDENTIFIER: &str = "http://purl.org/dc/terms/identifier";
const XSD_DATE_TIME: &str = "http://www.w3.org/2001/XMLSchema#dateTime";
const XSD_INTEGER: &str = "http://www.w3.org/2001/XMLSchema#integer";
const OTG_CONTENT_HASH: &str = "https://edgesentry.io/ontographia/ontology/provenance#contentHash";
const OTG_CONTENT_JSON: &str = "https://edgesentry.io/ontographia/ontology/provenance#contentJson";
const OTG_CYPHER: &str = "https://edgesentry.io/ontographia/ontology/provenance#cypher";
const OTG_PARAMETERS_JSON: &str =
    "https://edgesentry.io/ontographia/ontology/provenance#parametersJson";
const OTG_ROW_COUNT: &str = "https://edgesentry.io/ontographia/ontology/provenance#rowCount";
const OTG_VALIDATION_STATUS: &str =
    "https://edgesentry.io/ontographia/ontology/provenance#validationStatus";
const ENGRAPHIA_FILE_PATH: &str = "https://edgesentry.io/engraphia/ontology/provenance#filePath";
const ENGRAPHIA_SHA256: &str = "https://edgesentry.io/engraphia/ontology/provenance#sha256";
const ENGRAPHIA_VERDICT: &str = "https://edgesentry.io/engraphia/ontology/provenance#verdict";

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
        other => panic!("PROV-O object is unsupported: {other}"),
    };
    (subject, triple.predicate.iri.to_string(), object)
}

fn parse_turtle(text: &str) -> TripleSet {
    let mut triples = TripleSet::new();
    let mut parser = TurtleParser::new(text.as_bytes(), None);
    parser
        .parse_all(&mut |triple| {
            let triple = owned_triple(triple);
            assert!(
                triples.insert(triple.clone()),
                "duplicate RDF triple {triple:?}"
            );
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

fn assert_iri(triples: &TripleSet, subject: &str, predicate: &str, object: &str) {
    assert_triple(triples, subject, predicate, &iri_object(object));
}

fn assert_literal(triples: &TripleSet, subject: &str, predicate: &str, value: &str) {
    assert_triple(triples, subject, predicate, &literal_object(value));
}

fn one_literal<'a>(triples: &'a TripleSet, subject: &str, predicate: &str) -> &'a str {
    let values = triples
        .iter()
        .filter(|triple| triple.0 == subject && triple.1 == predicate)
        .filter_map(|triple| triple.2.strip_prefix("literal:simple:"))
        .collect::<BTreeSet<_>>();
    assert_eq!(
        values.len(),
        1,
        "expected one literal for {subject} {predicate}, got {values:?}"
    );
    values.into_iter().next().expect("length was checked")
}

fn iri_objects<'a>(triples: &'a TripleSet, subject: &str, predicate: &str) -> BTreeSet<&'a str> {
    triples
        .iter()
        .filter(|triple| triple.0 == subject && triple.1 == predicate)
        .filter_map(|triple| triple.2.strip_prefix("iri:"))
        .collect()
}

fn query_base(provenance: &QueryProvenance) -> String {
    format!(
        "{ONTOGRAPHIA_QUERY_BASE_IRI}/{}",
        percent_encode(&provenance.run_id)
    )
}

fn expected_nodes(answer: &RequirementAnswer, trace: &ExecutedIntentQuery) -> BTreeSet<String> {
    let mut ids = BTreeSet::from([answer.requirement.id.clone()]);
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
        role => panic!("unexpected query role {role}"),
    }
    ids
}

fn referenced_nodes(triples: &TripleSet, base: &str, snapshot: &str) -> BTreeSet<String> {
    let execution = format!("{base}#execution");
    let answer = format!("{base}#answer");
    let node_prefix = format!("{snapshot}/nodes/");
    triples
        .iter()
        .filter(|triple| {
            (triple.0 == execution && triple.1 == PROV_USED)
                || (triple.0 == answer && triple.1 == PROV_WAS_DERIVED_FROM)
        })
        .filter_map(|triple| triple.2.strip_prefix("iri:"))
        .filter(|object| object.starts_with(&node_prefix))
        .map(str::to_string)
        .collect()
}

fn manifest_hashes() -> BTreeMap<String, String> {
    manifest_value()["files"]
        .as_array()
        .expect("manifest files should be an array")
        .iter()
        .map(|file| {
            (
                file["path"].as_str().expect("file path").to_string(),
                file["sha256"].as_str().expect("file hash").to_string(),
            )
        })
        .collect()
}

fn assert_item_source(
    triples: &TripleSet,
    hashes: &BTreeMap<String, String>,
    snapshot_id: &str,
    node_id: &str,
    source: &SourceReference,
) {
    let node = node_entity_iri(snapshot_id, node_id);
    let file = source_file_entity_iri(snapshot_id, &source.source_file);
    assert_iri(triples, &node, PROV_WAS_DERIVED_FROM, &file);
    assert_iri(triples, &file, RDF_TYPE, PROV_ENTITY);
    assert_literal(triples, &file, ENGRAPHIA_FILE_PATH, &source.source_file);
    assert_literal(triples, &file, ENGRAPHIA_SHA256, &source.source_sha256);
    assert_eq!(hashes.get(&source.source_file), Some(&source.source_sha256));
}

struct Fixture {
    ontology: CanonicalOntology,
    answer: RequirementAnswer,
    traces: Vec<ExecutedIntentQuery>,
    engraphia: String,
    queries: Vec<QueryProvenance>,
    joined: String,
}

fn run_pipeline(requirement_id: &str, snapshot_id: &str, generated_at: Option<&str>) -> Fixture {
    let base = root();
    let ontology = load_engineering_ontology().expect("ontology should load");
    let graph = build_engineering_graph(&base, "samples/mapping.json").expect("graph should build");
    let database = load_graph_into_relate(&graph, &ontology).expect("Relate graph should load");
    let (answer, traces) = answer_requirement_question_with_query_traces(
        &database,
        &ontology,
        &base.join("intents"),
        requirement_id,
    )
    .expect("question with traces should answer");
    assert_eq!(
        traces.iter().map(|trace| trace.role).collect::<Vec<_>>(),
        vec![
            REQUIREMENT_BY_ID_ROLE,
            PARTS_FOR_REQUIREMENT_ROLE,
            ANALYSES_VERIFYING_REQUIREMENT_ROLE,
            PRIORA_FOR_REQUIREMENT_ROLE,
        ]
    );
    let options = ProvenanceOptions {
        snapshot_id,
        generated_at,
    };
    let engraphia = emit_answer_provenance(&answer, &options);
    let queries = traces
        .iter()
        .map(|trace| {
            emit_intent_query_provenance(&answer, trace, &ontology, &options)
                .expect("query provenance should emit")
        })
        .collect::<Vec<_>>();
    let joined = emit_joined_provenance(&answer, &traces, &ontology, &options)
        .expect("joined provenance should emit");
    parse_turtle(&engraphia);
    for query in &queries {
        parse_turtle(&query.turtle);
    }
    parse_turtle(&joined);
    Fixture {
        ontology,
        answer,
        traces,
        engraphia,
        queries,
        joined,
    }
}

#[test]
fn pinned_ontographia_emits_every_query_run_entity() {
    let lock = include_str!("../Cargo.lock");
    for pkg in ["ontographia-core", "ontographia-adapters"] {
        let needle = format!(
            "name = \"{pkg}\"\nversion = \"{REQUIRED_ONTOGRAPHIA_VERSION}\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\""
        );
        assert_eq!(
            lock.matches(&needle).count(),
            1,
            "missing crates.io lock entry for {pkg}"
        );
    }

    let fixture = run_pipeline("ENG-REQ-001", DEFAULT_SNAPSHOT_ID, None);
    let trace = &fixture.traces[0];
    let intent: Intent = serde_json::from_value(trace.compiled.bound_intent.clone())
        .expect("bound Intent should decode");
    let nodes = [ReferencedNode::new(fixture.answer.requirement.id.clone())];
    let direct = emit_query_provenance(QueryProvenanceInput {
        ontology: &fixture.ontology,
        intent: &intent,
        dialect: Dialect::Cypher25,
        snapshot_id: DEFAULT_SNAPSHOT_ID,
        referenced_nodes: &nodes,
        answer_rows: &trace.answer_rows,
        run_id: None,
        generated_at: None,
    })
    .expect("direct query provenance should emit");
    assert!(direct.validation_passed);
    assert_eq!(direct.turtle, fixture.queries[0].turtle);
    let base = query_base(&direct);
    for fragment in [
        "#intent",
        "#validation",
        "#validation-activity",
        "#query",
        "#execution",
        "#answer",
    ] {
        assert!(direct.turtle.contains(&format!("{base}{fragment}")));
    }
    parse_turtle(&direct.turtle);
}

#[test]
fn joined_graph_traverses_runs_nodes_and_source_files_for_all_verdicts() {
    let hashes = manifest_hashes();
    for (file, expected) in [
        (STEP_FILE, STEP_SHA256),
        (REQIF_FILE, REQIF_SHA256),
        (INP_FILE, INP_SHA256),
    ] {
        assert_eq!(hashes.get(file).map(String::as_str), Some(expected));
    }

    for (requirement_id, expected_verdict) in [
        ("ENG-REQ-001", "pass"),
        ("ENG-REQ-002", "fail"),
        ("ENG-REQ-003", "not_evaluated"),
    ] {
        let fixture = run_pipeline(requirement_id, DEFAULT_SNAPSHOT_ID, None);
        let engraphia = parse_turtle(&fixture.engraphia);
        let joined = parse_turtle(&fixture.joined);
        let snapshot = snapshot_iri(DEFAULT_SNAPSHOT_ID);
        for document in [&engraphia, &joined] {
            assert_iri(document, &snapshot, RDF_TYPE, PROV_ENTITY);
            assert_literal(document, &snapshot, DCTERMS_IDENTIFIER, DEFAULT_SNAPSHOT_ID);
        }

        let verdict = verdict_entity_iri(DEFAULT_SNAPSHOT_ID, requirement_id);
        let evaluation = evaluation_activity_iri(DEFAULT_SNAPSHOT_ID, requirement_id);
        assert_literal(&joined, &verdict, ENGRAPHIA_VERDICT, expected_verdict);
        assert_iri(&joined, &verdict, PROV_WAS_GENERATED_BY, &evaluation);

        for (trace, query) in fixture.traces.iter().zip(&fixture.queries) {
            let query_document = parse_turtle(&query.turtle);
            assert_iri(&query_document, &snapshot, RDF_TYPE, PROV_ENTITY);
            assert_literal(
                &query_document,
                &snapshot,
                DCTERMS_IDENTIFIER,
                DEFAULT_SNAPSHOT_ID,
            );
            let base = query_base(query);
            let answer_iri = format!("{base}#answer");
            let execution = format!("{base}#execution");
            let query_iri = format!("{base}#query");
            let validation = format!("{base}#validation");
            let validation_activity = format!("{base}#validation-activity");
            let intent = format!("{base}#intent");
            assert_iri(&joined, &evaluation, PROV_USED, &answer_iri);
            assert_iri(&joined, &verdict, PROV_WAS_DERIVED_FROM, &answer_iri);
            assert_iri(&joined, &answer_iri, PROV_WAS_GENERATED_BY, &execution);
            assert_iri(&joined, &execution, PROV_USED, &query_iri);
            assert_triple(
                &joined,
                &answer_iri,
                OTG_ROW_COUNT,
                &typed_literal_object(&trace.answer_rows.len().to_string(), XSD_INTEGER),
            );
            for row in &trace.answer_rows {
                let object = row.as_object().expect("answer row should be an object");
                assert_eq!(object.len(), trace.columns.len());
                for column in &trace.columns {
                    assert!(object.contains_key(column), "row misses {column}");
                }
            }

            let expected = expected_nodes(&fixture.answer, trace)
                .into_iter()
                .map(|id| node_entity_iri(DEFAULT_SNAPSHOT_ID, &id))
                .collect::<BTreeSet<_>>();
            assert_eq!(
                referenced_nodes(&query_document, &base, &snapshot),
                expected
            );
            for node in expected {
                assert_iri(&engraphia, &node, RDF_TYPE, PROV_ENTITY);
                let id = one_literal(&engraphia, &node, DCTERMS_IDENTIFIER);
                assert_eq!(node, node_entity_iri(DEFAULT_SNAPSHOT_ID, id));
                assert_iri(&joined, &execution, PROV_USED, &node);
                assert_iri(&joined, &answer_iri, PROV_WAS_DERIVED_FROM, &node);
            }

            let cypher = one_literal(&joined, &query_iri, OTG_CYPHER);
            assert_eq!(cypher, trace.compiled.query);
            assert!(cypher.contains("MATCH"));
            one_literal(&joined, &query_iri, OTG_PARAMETERS_JSON);
            assert_iri(&joined, &query_iri, PROV_WAS_DERIVED_FROM, &validation);
            assert_literal(&joined, &validation, OTG_VALIDATION_STATUS, "pass");
            assert_iri(
                &joined,
                &validation,
                PROV_WAS_GENERATED_BY,
                &validation_activity,
            );
            assert_iri(&joined, &validation_activity, PROV_USED, &intent);
            assert_literal(&joined, &intent, OTG_CONTENT_HASH, &query.intent_hash);
            let content_json = one_literal(&joined, &intent, OTG_CONTENT_JSON);
            assert!(content_json.contains(requirement_id));
            let ontology = iri_objects(&joined, &validation_activity, PROV_USED)
                .into_iter()
                .filter(|iri| *iri != intent)
                .collect::<Vec<_>>();
            assert_eq!(ontology.len(), 1);
            assert_literal(&joined, ontology[0], OTG_CONTENT_HASH, &query.ontology_hash);
        }

        assert_item_source(
            &joined,
            &hashes,
            DEFAULT_SNAPSHOT_ID,
            &fixture.answer.requirement.id,
            &fixture.answer.requirement.source,
        );
        for part in &fixture.answer.parts {
            assert_item_source(
                &joined,
                &hashes,
                DEFAULT_SNAPSHOT_ID,
                &part.part_id,
                &part.source,
            );
        }
        for analysis in &fixture.answer.analyses {
            assert_item_source(
                &joined,
                &hashes,
                DEFAULT_SNAPSHOT_ID,
                &analysis.analysis_id,
                &analysis.source,
            );
        }
    }
}

#[test]
fn repeated_library_runs_are_byte_identical() {
    for requirement_id in ["ENG-REQ-001", "ENG-REQ-002", "ENG-REQ-003"] {
        let first = run_pipeline(requirement_id, DEFAULT_SNAPSHOT_ID, None);
        let second = run_pipeline(requirement_id, DEFAULT_SNAPSHOT_ID, None);
        assert_eq!(first.answer, second.answer);
        assert_eq!(first.traces, second.traces);
        assert_eq!(first.engraphia, second.engraphia);
        assert_eq!(first.joined, second.joined, "{requirement_id} differs");
        for (left, right) in first.queries.iter().zip(&second.queries) {
            assert_eq!(left.run_id, right.run_id);
            assert_eq!(left.turtle, right.turtle);
        }
    }
}

#[test]
fn caller_options_change_library_output_deterministically_in_both_graphs() {
    let default = run_pipeline("ENG-REQ-001", DEFAULT_SNAPSHOT_ID, None);
    let snapshot_id = "snapshot/with space";
    let first = run_pipeline("ENG-REQ-001", snapshot_id, Some(GENERATED_AT));
    let second = run_pipeline("ENG-REQ-001", snapshot_id, Some(GENERATED_AT));
    assert_eq!(first.joined, second.joined);
    assert_ne!(first.joined, default.joined);
    assert!(first.joined.contains("snapshot%2Fwith%20space"));
    let joined = parse_turtle(&first.joined);
    let snapshot = snapshot_iri(snapshot_id);
    assert_literal(&joined, &snapshot, DCTERMS_IDENTIFIER, snapshot_id);
    let verdict = verdict_entity_iri(snapshot_id, "ENG-REQ-001");
    assert_triple(
        &joined,
        &verdict,
        PROV_GENERATED_AT_TIME,
        &typed_literal_object(GENERATED_AT, XSD_DATE_TIME),
    );
    for (query, default_query) in first.queries.iter().zip(&default.queries) {
        assert_ne!(query.run_id, default_query.run_id);
        let base = query_base(query);
        for fragment in ["#intent", "#validation", "#query", "#answer"] {
            assert_triple(
                &joined,
                &format!("{base}{fragment}"),
                PROV_GENERATED_AT_TIME,
                &typed_literal_object(GENERATED_AT, XSD_DATE_TIME),
            );
        }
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
        "CLI failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

fn cli_args(requirement_id: &str) -> Vec<String> {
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

fn arg_refs(args: &[String]) -> Vec<&str> {
    args.iter().map(String::as_str).collect()
}

struct TempOutput(PathBuf);

impl Drop for TempOutput {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

#[test]
fn cli_joined_output_and_output_files_are_byte_identical() {
    for (requirement_id, json_path) in [
        ("ENG-REQ-001", "tests/expected/eng_req_001.json"),
        ("ENG-REQ-002", "tests/expected/eng_req_002.json"),
        ("ENG-REQ-003", "tests/expected/eng_req_003.json"),
    ] {
        let mut args = cli_args(requirement_id);
        args.push("--prov-joined".to_string());
        let first = successful_stdout(&arg_refs(&args));
        let second = successful_stdout(&arg_refs(&args));
        assert_eq!(first, second, "{requirement_id} CLI output differs");
        parse_turtle(std::str::from_utf8(&first).expect("joined output should be UTF-8"));

        let path = root().join("target").join(format!(
            "joined-prov-test-{}-{requirement_id}.ttl",
            std::process::id()
        ));
        let _guard = TempOutput(path.clone());
        let path_text = path.to_str().expect("output path should be UTF-8");
        let mut file_args = cli_args(requirement_id);
        file_args.extend(["--prov-joined-out".to_string(), path_text.to_string()]);
        let stdout = successful_stdout(&arg_refs(&file_args));
        assert_eq!(
            stdout,
            fs::read(root().join(json_path)).expect("expected JSON")
        );
        assert_eq!(fs::read(&path).expect("joined output file"), first);
    }

    let mut args = cli_args("ENG-REQ-001");
    args.push("--prov-joined".to_string());
    let joined = successful_stdout(&arg_refs(&args));
    args.push("--prov-only".to_string());
    assert_eq!(successful_stdout(&arg_refs(&args)), joined);
}

#[test]
fn cli_caller_options_are_deterministic_and_reach_both_graphs() {
    let make_args = |joined: bool| {
        let mut args = cli_args("ENG-REQ-001");
        if joined {
            args.push("--prov-joined".to_string());
        }
        args.extend(
            [
                "--snapshot-id",
                "snapshot/with space",
                "--generated-at",
                GENERATED_AT,
            ]
            .into_iter()
            .map(str::to_string),
        );
        args
    };
    let default = successful_stdout(&arg_refs(&make_args(false)));
    let first = successful_stdout(&arg_refs(&make_args(true)));
    let second = successful_stdout(&arg_refs(&make_args(true)));
    assert_eq!(first, second);
    assert_ne!(first, default);
    let text = String::from_utf8(first).expect("joined output should be UTF-8");
    let triples = parse_turtle(&text);
    let snapshot_id = "snapshot/with space";
    let snapshot = snapshot_iri(snapshot_id);
    assert_literal(&triples, &snapshot, DCTERMS_IDENTIFIER, snapshot_id);
    let verdict = verdict_entity_iri(snapshot_id, "ENG-REQ-001");
    assert_triple(
        &triples,
        &verdict,
        PROV_GENERATED_AT_TIME,
        &typed_literal_object(GENERATED_AT, XSD_DATE_TIME),
    );
    let evaluation = evaluation_activity_iri(snapshot_id, "ENG-REQ-001");
    let answers = iri_objects(&triples, &evaluation, PROV_USED)
        .into_iter()
        .filter(|iri| iri.starts_with(ONTOGRAPHIA_QUERY_BASE_IRI) && iri.ends_with("#answer"))
        .collect::<Vec<_>>();
    assert_eq!(answers.len(), 4);
    for answer in answers {
        assert_triple(
            &triples,
            answer,
            PROV_GENERATED_AT_TIME,
            &typed_literal_object(GENERATED_AT, XSD_DATE_TIME),
        );
    }
}
