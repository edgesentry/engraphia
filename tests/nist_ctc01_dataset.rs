use engraphia::{
    answer_requirement_question_with_query_traces, build_engineering_graph, emit_joined_provenance,
    load_engineering_ontology, load_graph_into_relate, parse_qif_document, parse_step_records,
    ProvenanceOptions, QifDocumentKind,
};
use rio_api::parser::TriplesParser;
use rio_turtle::TurtleParser;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

fn repo_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>()
}

#[test]
fn nist_ctc01_manifest_sha256_and_sizes_match() {
    let root = repo_root();
    let manifest_text =
        fs::read_to_string(root.join("samples/public/nist_ctc_01/manifest.json")).unwrap();
    let manifest: Value = serde_json::from_str(&manifest_text).unwrap();
    let files = manifest["files"].as_array().unwrap();
    assert_eq!(files.len(), 4);

    for entry in files {
        let rel = entry["path"].as_str().unwrap();
        let expected_sha = entry["sha256"].as_str().unwrap();
        let expected_size = entry["size_bytes"].as_u64().unwrap();
        let bytes = fs::read(root.join(rel)).unwrap();
        assert_eq!(bytes.len() as u64, expected_size, "size mismatch for {rel}");
        assert_eq!(
            sha256_hex(&bytes),
            expected_sha,
            "sha256 mismatch for {rel}"
        );
    }
    let notes = manifest["notes"].as_str().unwrap();
    assert!(notes.contains("PMI tolerance definitions only"));
}

#[test]
fn nist_ctc01_step_parses_single_part_product() {
    let records = parse_step_records(
        repo_root(),
        "samples/public/nist_ctc_01/nist_ctc_01_asme1_ap242-e1.stp",
    )
    .expect("NIST CTC-01 STEP AP242 ed.1 should parse cleanly");

    assert_eq!(records.assembly.product_id, "NIST Test Case 1");
    assert_eq!(records.assembly.entity_name, "#4374");
    assert_eq!(records.assembly.formation_entity_name, "#4369");
    assert_eq!(records.assembly.definition_entity_name, "#4368");
    assert!(records.assembly.part_links.is_empty());
    assert_eq!(records.parts.len(), 1);
    assert_eq!(records.parts[0].product_id, "NIST Test Case 1");
}

#[test]
fn nist_ctc01_qif_parses_all_14_pmi_definitions() {
    let xml = fs::read_to_string(
        repo_root().join("samples/public/nist_ctc_01/nist_ctc_01_asme1_ap242.qif"),
    )
    .unwrap();
    let doc = parse_qif_document(&xml).expect("NIST CTC-01 QIF 3.0 should parse cleanly");

    assert_eq!(doc.qpid, "6e206109-f027-4a5e-8138-99308066435b");
    assert_eq!(doc.document_kind, QifDocumentKind::PmiDefinitionsOnly);
    assert_eq!(doc.pmi_definitions.len(), 14);
    assert!(doc.characteristic_items.is_empty());
    assert!(doc.plans.is_empty());
    assert!(doc.measurements.is_empty());

    let flatness = doc
        .pmi_definitions
        .iter()
        .find(|d| d.definition_id == "1469")
        .expect("Flatness.1 definition 1469");
    assert_eq!(flatness.nominal_id.as_deref(), Some("1470"));
    assert_eq!(flatness.name, "Flatness.1");
    assert_eq!(flatness.tolerance_value, Some(0.2));
    assert_eq!(flatness.tolerance_unit.as_deref(), Some("mm"));

    let size_1 = doc
        .pmi_definitions
        .iter()
        .find(|d| d.definition_id == "1472")
        .expect("Linear Size.1 definition 1472");
    assert_eq!(size_1.nominal_id.as_deref(), Some("1473"));
    assert_eq!(size_1.target_value, Some(35.0));
    assert_eq!(size_1.target_unit.as_deref(), Some("mm"));
    assert_eq!(size_1.tolerance_min, Some(-0.2));
    assert_eq!(size_1.tolerance_max, Some(0.0));
    assert_eq!(size_1.defined_as_limit, Some(false));

    let size_7 = doc
        .pmi_definitions
        .iter()
        .find(|d| d.definition_id == "1484")
        .expect("Linear Size.7 definition 1484");
    assert_eq!(size_7.defined_as_limit, Some(true));
    assert_eq!(size_7.tolerance_min, Some(34.8));
    assert_eq!(size_7.tolerance_max, Some(35.2));

    let angle = doc
        .pmi_definitions
        .iter()
        .find(|d| d.definition_id == "1490")
        .expect("Angular Size.1 definition 1490");
    assert_eq!(angle.nominal_id.as_deref(), Some("1491"));
    assert_eq!(angle.target_value, Some(60.0));
    assert_eq!(angle.target_unit.as_deref(), Some("deg"));
    assert_eq!(angle.tolerance_min, Some(-0.5));
    assert_eq!(angle.tolerance_max, Some(0.5));
    assert_eq!(angle.tolerance_unit.as_deref(), Some("deg"));
}

#[test]
fn qif_rejects_empty_document_with_zero_items() {
    let empty_qif = r#"<?xml version="1.0" encoding="UTF-8"?>
<QIFDocument idMax="1" versionQIF="3.0.0">
  <QPId>11111111-1111-4111-8111-111111111111</QPId>
</QIFDocument>"#;
    let err = parse_qif_document(empty_qif).unwrap_err();
    assert!(
        err.contains("0 definitions") && err.contains("0 results"),
        "empty QIF error did not contain expected zero-count message"
    );
}

#[test]
fn nist_ctc01_end_to_end_relate_intent_and_joined_prov_o() {
    let root = repo_root();
    let ontology = load_engineering_ontology().expect("load engineering ontology");
    let graph = build_engineering_graph(root, "samples/public/nist_ctc_01/mapping.json")
        .expect("build NIST CTC-01 engineering graph");

    let pmi_count = graph
        .nodes
        .iter()
        .filter(|n| n.label == "PmiCharacteristicDefinition")
        .count();
    assert_eq!(pmi_count, 14);
    assert!(graph
        .nodes
        .iter()
        .any(|n| n.label == "Part" && n.id == "NIST Test Case 1"));
    assert!(graph
        .edges
        .iter()
        .any(|e| e.rel_type == "defines_pmi_for_part" && e.to_id == "NIST Test Case 1"));
    assert!(graph.edges.iter().any(|e| {
        e.rel_type == "specifies_pmi_for_requirement" && e.to_id == "NIST-CTC01-REQ-FLATNESS-001"
    }));

    let db = load_graph_into_relate(&graph, &ontology).expect("load NIST graph into Relate");
    let (answer, traces) = answer_requirement_question_with_query_traces(
        &db,
        &ontology,
        &root.join("intents"),
        "NIST-CTC01-REQ-FLATNESS-001",
    )
    .expect("run Ontographia Intent queries on NIST CTC-01");

    assert_eq!(answer.requirement.id, "NIST-CTC01-REQ-FLATNESS-001");
    assert_eq!(answer.parts.len(), 1);
    assert_eq!(answer.parts[0].part_id, "NIST Test Case 1");
    assert!(answer.analyses.is_empty());

    let opts = ProvenanceOptions {
        snapshot_id: "nist-ctc-01-test",
        generated_at: Some("2026-12-20T00:00:00Z"),
    };
    let ttl_1 = emit_joined_provenance(&answer, &traces, &ontology, &opts)
        .expect("emit joined PROV-O Turtle");
    let ttl_2 = emit_joined_provenance(&answer, &traces, &ontology, &opts)
        .expect("emit joined PROV-O Turtle deterministically");
    assert_eq!(ttl_1, ttl_2, "joined PROV-O output must be deterministic");

    let mut parser = TurtleParser::new(ttl_1.as_bytes(), None);
    let mut triple_count = 0usize;
    let mut subjects = BTreeSet::new();
    parser
        .parse_all(&mut |triple| {
            triple_count += 1;
            subjects.insert(triple.subject.to_string());
            Ok::<(), rio_turtle::TurtleError>(())
        })
        .expect("joined PROV-O Turtle must parse cleanly with rio_turtle");
    assert!(triple_count > 10, "expected substantive PROV-O triples");
    assert!(ttl_1.contains("NIST-CTC01-REQ-FLATNESS-001"));
    assert!(ttl_1.contains("NIST Test Case 1") || ttl_1.contains("NIST%20Test%20Case%201"));
}
