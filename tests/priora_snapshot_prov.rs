mod common;

use common::root;
use engraphia::{
    answer_requirement_question, build_engineering_graph,
    build_engineering_graph_with_priora_bundle, evaluation_activity_iri, load_engineering_ontology,
    load_graph_into_relate, load_priora_bundle_from_dir, read_mapping, sha256_file,
    validate_priora_mapping, verdict_entity_iri, DEFAULT_SNAPSHOT_ID, PRIORA_ATTRIBUTION_FORMAT,
    PRIORA_BUNDLE_FORMAT,
};
use ontographia_core::prov::{priora_node_iri, priora_snapshot_iri};
use rio_api::model::{NamedNode, Subject, Term};
use rio_api::parser::TriplesParser;
use rio_turtle::{TurtleError, TurtleParser};
use serde_json::json;
use std::collections::{BTreeSet, VecDeque};
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

const DCTERMS_IS_PART_OF: &str = "http://purl.org/dc/terms/isPartOf";
const ENGRAPHIA_SOURCE_URL: &str = "https://edgesentry.io/engraphia/ontology/provenance#sourceUrl";
const ENGRAPHIA_SOURCE_SHA256: &str =
    "https://edgesentry.io/engraphia/ontology/provenance#sourceSha256";
const PROV_USED: &str = "http://www.w3.org/ns/prov#used";
const PROV_WAS_DERIVED_FROM: &str = "http://www.w3.org/ns/prov#wasDerivedFrom";

static TEMP_COUNTER: AtomicUsize = AtomicUsize::new(0);

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(label: &str) -> Self {
        let id = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "engraphia-priora-test-{label}-{}-{id}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temp test dir");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Triple {
    subject: String,
    predicate: String,
    object: String,
}

fn parse_turtle(turtle: &str) -> Vec<Triple> {
    let mut triples = Vec::new();
    let mut parser = TurtleParser::new(Cursor::new(turtle.as_bytes()), None);
    let result: Result<(), TurtleError> = parser.parse_all(&mut |triple| {
        let subject = match triple.subject {
            Subject::NamedNode(NamedNode { iri }) => iri.to_string(),
            Subject::BlankNode(node) => format!("_:{}", node.id),
            Subject::Triple(_) => panic!("unexpected RDF-star subject"),
        };
        let predicate = triple.predicate.iri.to_string();
        let object = match triple.object {
            Term::NamedNode(NamedNode { iri }) => iri.to_string(),
            Term::BlankNode(node) => format!("_:{}", node.id),
            Term::Literal(lit) => match lit {
                rio_api::model::Literal::Simple { value } => value.to_string(),
                rio_api::model::Literal::LanguageTaggedString { value, .. } => value.to_string(),
                rio_api::model::Literal::Typed { value, .. } => value.to_string(),
            },
            Term::Triple(_) => panic!("unexpected RDF-star object"),
        };
        triples.push(Triple {
            subject,
            predicate,
            object,
        });
        Ok(())
    });
    assert!(result.is_ok(), "turtle output should parse cleanly");
    triples
}

fn has_triple(triples: &[Triple], subject: &str, predicate: &str, object: &str) -> bool {
    triples
        .iter()
        .any(|t| t.subject == subject && t.predicate == predicate && t.object == object)
}

fn is_reachable(triples: &[Triple], start: &str, target: &str) -> bool {
    let mut visited = BTreeSet::new();
    let mut queue = VecDeque::new();
    visited.insert(start.to_string());
    queue.push_back(start.to_string());
    while let Some(current) = queue.pop_front() {
        if current == target {
            return true;
        }
        for triple in triples {
            if triple.subject == current && visited.insert(triple.object.clone()) {
                queue.push_back(triple.object.clone());
            }
        }
    }
    false
}

#[test]
fn builtin_priora_excerpt_matches_large_20261218_records() {
    let base = root();
    let bundle = load_priora_bundle_from_dir(&base.join("samples/priora"))
        .expect("builtin Priora excerpt should load");
    assert_eq!(bundle.manifest.format, PRIORA_BUNDLE_FORMAT);
    assert_eq!(bundle.manifest.format_version, "1");
    assert_eq!(bundle.manifest.snapshot_id, "large-20261218");
    assert_eq!(bundle.manifest.excerpt, Some(true));
    assert_eq!(
        bundle.manifest.source_manifest_url.as_deref(),
        Some("https://snapshots.edgesentry.io/v1/latest/manifest.json")
    );
    assert_eq!(bundle.attribution.format, PRIORA_ATTRIBUTION_FORMAT);
    assert_eq!(bundle.attribution.version, "1");
    assert_eq!(bundle.attribution.sources.len(), 4);

    let expected = [
        (
            "SO-101",
            "Robot",
            "https://github.com/TheRobotStudio/SO-ARM100/tree/141aea7bcac2744d92998e30268c413202a56f96",
        ),
        (
            "robotstudio_so101",
            "SimulationAsset",
            "https://github.com/google-deepmind/mujoco_menagerie/tree/3abca2e302625cec9429c49806121ea2855cef81/robotstudio_so101",
        ),
        (
            "BabyAlex/act_so101_policy",
            "Model",
            "https://huggingface.co/BabyAlex/act_so101_policy",
        ),
        (
            "0mrrabbit0/so101_place_block_in_drawer",
            "Dataset",
            "https://huggingface.co/datasets/0mrrabbit0/so101_place_block_in_drawer",
        ),
    ];
    for (id, kind, url) in expected {
        let record = bundle
            .sources_by_id
            .get(id)
            .expect("expected real excerpt node id");
        assert_eq!(record.kind, kind);
        assert_eq!(record.source_url, url);
        assert_eq!(record.license, "Apache-2.0");
    }
}

#[test]
fn external_priora_bundle_override_works_via_library_and_cli() {
    let base = root();
    let temp = TempDirGuard::new("override");
    let manifest = json!({
        "format": "priora-static-bundle",
        "format_version": "1",
        "snapshot_id": "large-20261218",
        "node_counts": {
            "Robot": 1,
            "SimulationAsset": 1,
            "Dataset": 1
        },
        "tables": {
            "nodes.parquet": { "rows": 3 },
            "edges.parquet": { "rows": 0 },
            "conflicts.parquet": { "rows": 0 }
        }
    });
    let attribution = json!({
        "format": "priora-attribution",
        "version": "1",
        "catalogs": [],
        "sources": [
            {
                "id": "SO-101",
                "kind": "Robot",
                "source_url": "https://github.com/TheRobotStudio/SO-ARM100/tree/141aea7bcac2744d92998e30268c413202a56f96",
                "license": "Apache-2.0"
            },
            {
                "id": "robotstudio_so101",
                "kind": "SimulationAsset",
                "source_url": "https://github.com/google-deepmind/mujoco_menagerie/tree/3abca2e302625cec9429c49806121ea2855cef81/robotstudio_so101",
                "license": "Apache-2.0"
            },
            {
                "id": "unreferenced/extra_dataset",
                "kind": "Dataset",
                "source_url": "https://huggingface.co/datasets/unreferenced/extra_dataset",
                "license": "Apache-2.0"
            }
        ]
    });
    fs::write(
        temp.path().join("manifest.json"),
        serde_json::to_vec_pretty(&manifest).expect("serialize temp manifest"),
    )
    .expect("write temp manifest");
    fs::write(
        temp.path().join("attribution.json"),
        serde_json::to_vec_pretty(&attribution).expect("serialize temp attribution"),
    )
    .expect("write temp attribution");

    let graph = build_engineering_graph_with_priora_bundle(
        &base,
        "samples/mapping.json",
        Some(temp.path()),
    )
    .expect("graph build should accept external Priora bundle dir");
    let priora_nodes: Vec<_> = graph
        .nodes
        .iter()
        .filter(|node| node.label == "PrioraNode")
        .collect();
    assert_eq!(
        priora_nodes.len(),
        2,
        "only explicitly linked Priora nodes should be loaded"
    );

    let output = Command::new(env!("CARGO_BIN_EXE_engraphia"))
        .args([
            "--samples-dir",
            base.join("samples").to_str().expect("samples dir utf8"),
            "--intents-dir",
            base.join("intents").to_str().expect("intents dir utf8"),
            "--priora-bundle",
            temp.path().to_str().expect("temp dir utf8"),
            "--requirement",
            "ENG-REQ-001",
        ])
        .output()
        .expect("run engraphia CLI with --priora-bundle");
    assert!(output.status.success(), "CLI with --priora-bundle failed");
    let parsed: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("parse CLI JSON output");
    let nodes = parsed["priora_nodes"]
        .as_array()
        .expect("priora_nodes array");
    assert_eq!(nodes.len(), 2);
}

#[test]
fn invalid_priora_mappings_are_explicitly_rejected() {
    let base = root();
    let original = read_mapping(&base.join("samples/mapping.json")).expect("read mapping");

    // 1. Missing file
    let mut missing = original.clone();
    missing
        .priora_snapshot
        .as_mut()
        .expect("priora_snapshot present")
        .attribution_file = "samples/priora/does_not_exist.json".to_string();
    assert!(
        validate_priora_mapping(&missing, &base, None).is_err(),
        "missing Priora attribution file must fail"
    );

    // 2. SHA-256 mismatch
    let mut bad_sha = original.clone();
    bad_sha
        .priora_snapshot
        .as_mut()
        .expect("priora_snapshot present")
        .attribution_sha256 = Some("0".repeat(64));
    assert!(
        validate_priora_mapping(&bad_sha, &base, None).is_err(),
        "Priora SHA-256 mismatch must fail"
    );

    // 3. snapshot_id mismatch
    let mut bad_snapshot = original.clone();
    bad_snapshot
        .priora_snapshot
        .as_mut()
        .expect("priora_snapshot present")
        .snapshot_id = "other-snapshot-id".to_string();
    assert!(
        validate_priora_mapping(&bad_snapshot, &base, None).is_err(),
        "Priora snapshot_id mismatch must fail"
    );

    // 4. Unknown priora_node_id
    let mut unknown_node = original;
    unknown_node.part_references_priora[0].priora_node_id = "unknown/robot".to_string();
    assert!(
        validate_priora_mapping(&unknown_node, &base, None).is_err(),
        "unknown Priora node_id must fail"
    );
}

#[test]
fn intent_query_returns_linked_priora_nodes_and_empty_for_unlinked_requirement() {
    let base = root();
    let ontology = load_engineering_ontology().expect("load ontology");
    let graph = build_engineering_graph(&base, "samples/mapping.json").expect("build graph");
    let db = load_graph_into_relate(&graph, &ontology).expect("load relate db");

    for req_id in ["ENG-REQ-001", "ENG-REQ-002"] {
        let answer = answer_requirement_question(&db, req_id).expect("answer requirement");
        let ids: Vec<&str> = answer
            .priora_nodes
            .iter()
            .map(|n| n.node_id.as_str())
            .collect();
        assert_eq!(ids, vec!["SO-101", "robotstudio_so101"]);
        assert!(answer
            .priora_nodes
            .iter()
            .all(|n| n.snapshot_id == "large-20261218"));
    }

    let req3 = answer_requirement_question(&db, "ENG-REQ-003").expect("answer ENG-REQ-003");
    assert!(
        req3.priora_nodes.is_empty(),
        "unlinked requirement must return empty priora_nodes"
    );
}

#[test]
fn prov_joined_links_to_priora_snapshot_and_nodes_deterministically() {
    let base = root();
    let run = || {
        let output = Command::new(env!("CARGO_BIN_EXE_engraphia"))
            .args([
                "--samples-dir",
                base.join("samples").to_str().expect("samples dir utf8"),
                "--intents-dir",
                base.join("intents").to_str().expect("intents dir utf8"),
                "--requirement",
                "ENG-REQ-001",
                "--generated-at",
                "2026-12-20T00:00:00Z",
                "--prov-joined",
            ])
            .output()
            .expect("run engraphia --prov-joined");
        assert!(output.status.success(), "--prov-joined exited non-zero");
        String::from_utf8(output.stdout).expect("stdout utf8")
    };

    let first = run();
    let second = run();
    assert_eq!(first, second, "--prov-joined output must be byte-identical");

    let triples = parse_turtle(&first);
    let expected_sha =
        sha256_file(&base.join("samples/priora/attribution.json")).expect("hash attribution");
    let snapshot_iri = priora_snapshot_iri("large-20261218");
    let so101_iri = priora_node_iri("large-20261218", "SO-101");
    let sim_iri = priora_node_iri("large-20261218", "robotstudio_so101");
    let eval_iri = evaluation_activity_iri(DEFAULT_SNAPSHOT_ID, "ENG-REQ-001");
    let verdict_iri = verdict_entity_iri(DEFAULT_SNAPSHOT_ID, "ENG-REQ-001");

    assert!(has_triple(
        &triples,
        &so101_iri,
        DCTERMS_IS_PART_OF,
        &snapshot_iri
    ));
    assert!(has_triple(
        &triples,
        &sim_iri,
        DCTERMS_IS_PART_OF,
        &snapshot_iri
    ));
    assert!(has_triple(
        &triples,
        &so101_iri,
        ENGRAPHIA_SOURCE_URL,
        "https://github.com/TheRobotStudio/SO-ARM100/tree/141aea7bcac2744d92998e30268c413202a56f96"
    ));
    assert!(has_triple(
        &triples,
        &so101_iri,
        ENGRAPHIA_SOURCE_SHA256,
        &expected_sha
    ));
    assert!(has_triple(&triples, &eval_iri, PROV_USED, &so101_iri));
    assert!(has_triple(&triples, &eval_iri, PROV_USED, &sim_iri));
    assert!(has_triple(&triples, &eval_iri, PROV_USED, &snapshot_iri));
    assert!(
        has_triple(&triples, &verdict_iri, PROV_WAS_DERIVED_FROM, &eval_iri)
            || is_reachable(&triples, &verdict_iri, &so101_iri)
    );
    assert!(is_reachable(&triples, &verdict_iri, &snapshot_iri));
    assert!(is_reachable(&triples, &verdict_iri, &so101_iri));
    assert!(is_reachable(&triples, &verdict_iri, &sim_iri));
}
