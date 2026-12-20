mod common;

use common::root;
use engraphia::{
    build_engineering_graph, build_engineering_graph_from_mapping, canonical_graph_json_bytes,
    engineering_ontology_path, export_relate_graph, export_relate_graph_json_bytes,
    load_engineering_ontology, load_graph_into_relate, query_requirement_relations, read_mapping,
    sha256_file, validate_graph_against_ontology, GraphProperties, GraphScalar,
    SourceFileProvenance, ENGINEERING_CLASSES, ENGINEERING_ONTOLOGY_PATH,
    ENGINEERING_RELATIONSHIPS, RELATIONSHIP_PROVENANCE_PROPERTIES,
};
use std::collections::BTreeMap;
use std::fs;

fn prop_str<'a>(properties: &'a GraphProperties, key: &str) -> &'a str {
    match properties.get(key) {
        Some(GraphScalar::String(value)) => value.as_str(),
        other => panic!("expected string property {key}, got {other:?}"),
    }
}

#[test]
fn linkml_schema_loads_with_ontographia_adapter() {
    let ontology = load_engineering_ontology().expect("LinkML schema should load via Ontographia");
    let raw = fs::read(engineering_ontology_path()).expect("LinkML file should be readable");
    let direct = ontographia_adapters::load_ontology(&raw, Some(ENGINEERING_ONTOLOGY_PATH))
        .expect("direct ontographia_adapters::load_ontology should succeed");
    assert_eq!(ontology.classes.len(), direct.classes.len());
    assert_eq!(ontology.relationships.len(), direct.relationships.len());

    for class_name in ENGINEERING_CLASSES {
        assert!(
            ontology.resolve_class(class_name).is_some(),
            "missing LinkML class {class_name}"
        );
    }
    for (rel_name, from_class, to_class) in ENGINEERING_RELATIONSHIPS {
        let rel = ontology
            .resolve_relationship(rel_name)
            .unwrap_or_else(|| panic!("missing LinkML relationship {rel_name}"));
        assert_eq!(rel.from_class.as_deref(), Some(from_class));
        assert_eq!(rel.to_class.as_deref(), Some(to_class));
        for prop_name in RELATIONSHIP_PROVENANCE_PROPERTIES {
            assert!(
                rel.properties
                    .iter()
                    .any(|prop| prop.name == prop_name && prop.required),
                "relationship {rel_name} missing required property {prop_name}"
            );
        }
    }
}

#[test]
fn mapped_records_load_into_relate_with_full_provenance_and_join_queries() {
    let base = root();
    let ontology = load_engineering_ontology().expect("LinkML ontology should load");
    let graph = build_engineering_graph(&base, "samples/mapping.json")
        .expect("engineering graph should build from committed samples");
    validate_graph_against_ontology(&graph, &ontology)
        .expect("built graph should validate against LinkML ontology");

    let db = load_graph_into_relate(&graph, &ontology)
        .expect("graph should load cleanly into embedded Relate");
    let exported = export_relate_graph(&db).expect("Relate graph should export cleanly");

    // Expected counts:
    // Nodes: 1 Assembly + 2 Parts + 5 PartAttributes + 3 Requirements + 1 Analysis + 2 BoundaryConditions
    //        + 2 InspectionCharacteristics + 1 InspectionPlan + 2 InspectionResults + 2 PrioraNodes = 21
    // Edges: 2 has_part + 5 has_attribute + 3 applies_to + 1 analyzes + 2 verifies + 2 has_boundary_condition
    //        + 2 plans_characteristic + 2 verifies_characteristic + 2 measures_part + 2 executes_plan
    //        + 2 verifies_requirement + 2 references_priora = 27
    assert_eq!(exported.nodes.len(), graph.nodes.len());
    assert_eq!(exported.edges.len(), graph.edges.len());
    assert_eq!(exported.nodes.len(), 21);
    assert_eq!(exported.edges.len(), 27);

    // Precompute exact file SHA-256 values for every sample file.
    let expected_hashes: BTreeMap<&str, String> = [
        "samples/step/bracket_assembly.step",
        "samples/reqif/bracket_requirements.reqif",
        "samples/calculix/plate.inp",
        "samples/calculix/plate.dat",
        "samples/calculix/plate.frd",
        "samples/qif/bracket_inspection.qif",
        "samples/priora/attribution.json",
        "samples/mapping.json",
    ]
    .into_iter()
    .map(|rel| (rel, sha256_file(&base.join(rel)).expect("hash sample file")))
    .collect();

    // Every node in Relate carries non-empty source_file, source_identifier, and exact source_sha256.
    for node in &exported.nodes {
        let source_file = prop_str(&node.properties, "source_file");
        let source_identifier = prop_str(&node.properties, "source_identifier");
        let source_sha256 = prop_str(&node.properties, "source_sha256");
        assert!(!source_file.is_empty());
        assert!(!source_identifier.is_empty());
        let expected = expected_hashes
            .get(source_file)
            .unwrap_or_else(|| panic!("unexpected node source_file {source_file}"));
        assert_eq!(
            source_sha256, expected,
            "node {}:{} sha256 mismatch",
            node.label, node.id
        );
    }

    // Every edge in Relate carries non-empty source_file, source_identifier, and exact source_sha256.
    for edge in &exported.edges {
        let source_file = prop_str(&edge.properties, "source_file");
        let source_identifier = prop_str(&edge.properties, "source_identifier");
        let source_sha256 = prop_str(&edge.properties, "source_sha256");
        assert!(!source_file.is_empty());
        assert!(!source_identifier.is_empty());
        let expected = expected_hashes
            .get(source_file)
            .unwrap_or_else(|| panic!("unexpected edge source_file {source_file}"));
        assert_eq!(
            source_sha256, expected,
            "edge {}:{}->{} sha256 mismatch",
            edge.rel_type, edge.from_id, edge.to_id
        );

        // Mapping-only edges must record samples/mapping.json as their source.
        if matches!(
            edge.rel_type.as_str(),
            "applies_to" | "analyzes" | "verifies"
        ) {
            assert_eq!(source_file, "samples/mapping.json");
        }
    }

    // Verify expected join identifiers on Assembly, Part, Requirement, Analysis nodes.
    let assembly = exported
        .nodes
        .iter()
        .find(|n| n.label == "Assembly")
        .expect("Assembly node");
    assert_eq!(assembly.id, "ENG-BRACKET-ASSY");
    assert_eq!(prop_str(&assembly.properties, "entity_name"), "#10");

    let plate = exported
        .nodes
        .iter()
        .find(|n| n.label == "Part" && n.id == "ENG-PLATE")
        .expect("ENG-PLATE node");
    assert_eq!(prop_str(&plate.properties, "entity_name"), "#20");

    let rib = exported
        .nodes
        .iter()
        .find(|n| n.label == "Part" && n.id == "ENG-RIB")
        .expect("ENG-RIB node");
    assert_eq!(prop_str(&rib.properties, "entity_name"), "#30");

    // Cypher join queries on Relate.
    let req1 = query_requirement_relations(&db, "ENG-REQ-001").expect("query ENG-REQ-001");
    assert_eq!(
        req1.parts.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
        vec!["ENG-PLATE"]
    );
    assert_eq!(
        req1.analyses
            .iter()
            .map(|a| a.id.as_str())
            .collect::<Vec<_>>(),
        vec!["ENG-CCX-PLATE-STATIC-001"]
    );

    let req2 = query_requirement_relations(&db, "ENG-REQ-002").expect("query ENG-REQ-002");
    assert_eq!(
        req2.parts.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
        vec!["ENG-PLATE"]
    );
    assert_eq!(
        req2.analyses
            .iter()
            .map(|a| a.id.as_str())
            .collect::<Vec<_>>(),
        vec!["ENG-CCX-PLATE-STATIC-001"]
    );

    let req3 = query_requirement_relations(&db, "ENG-REQ-003").expect("query ENG-REQ-003");
    assert_eq!(
        req3.parts.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
        vec!["ENG-RIB"]
    );
    assert!(
        req3.analyses.is_empty(),
        "ENG-REQ-003 has no verifying analysis and must not be guessed"
    );
}

#[test]
fn unlinked_cases_are_reported_and_never_guessed() {
    let base = root();
    let ontology = load_engineering_ontology().expect("LinkML ontology should load");

    // 1. Committed samples naturally leave ENG-REQ-003 unverified and ENG-RIB unanalyzed.
    let committed_graph = build_engineering_graph(&base, "samples/mapping.json")
        .expect("committed graph should build");
    assert!(committed_graph
        .unlinked
        .requirements_without_part
        .is_empty());
    assert_eq!(
        committed_graph
            .unlinked
            .requirements_without_verifying_analysis,
        vec!["ENG-REQ-003"]
    );
    assert_eq!(
        committed_graph.unlinked.parts_without_analysis,
        vec!["ENG-RIB"]
    );
    assert!(committed_graph
        .unlinked
        .analyses_without_analyzed_part
        .is_empty());
    assert!(committed_graph
        .unlinked
        .analyses_without_verified_requirement
        .is_empty());

    // 2. Modified mapping omitting ENG-REQ-003 -> part and analysis -> analyzed_part:
    //    must remain unlinked in Relate and be explicitly reported, never guessed.
    let mut modified =
        read_mapping(&base.join("samples/mapping.json")).expect("read committed mapping");
    modified
        .requirement_applies_to_part
        .retain(|link| link.reqif_spec_object_identifier != "ENG-REQ-003");
    for analysis in &mut modified.analyses {
        analysis.analyzed_part_step_product_id.clear();
    }
    let modified_source = SourceFileProvenance {
        file_name: "samples/mapping.json".to_string(),
        sha256: sha256_file(&base.join("samples/mapping.json")).expect("hash mapping"),
    };

    let modified_graph = build_engineering_graph_from_mapping(
        &base,
        "samples/mapping.json",
        &modified,
        &modified_source,
    )
    .expect("modified graph should build without guessing links");
    assert_eq!(
        modified_graph.unlinked.requirements_without_part,
        vec!["ENG-REQ-003"]
    );
    assert_eq!(
        modified_graph
            .unlinked
            .requirements_without_verifying_analysis,
        vec!["ENG-REQ-003"]
    );
    assert_eq!(
        modified_graph.unlinked.parts_without_analysis,
        vec!["ENG-PLATE", "ENG-RIB"]
    );
    assert_eq!(
        modified_graph.unlinked.analyses_without_analyzed_part,
        vec!["ENG-CCX-PLATE-STATIC-001"]
    );
    assert!(modified_graph
        .unlinked
        .analyses_without_verified_requirement
        .is_empty());

    let db = load_graph_into_relate(&modified_graph, &ontology)
        .expect("modified graph should load into Relate");
    let exported = export_relate_graph(&db).expect("export modified Relate graph");
    assert_eq!(exported.unlinked, modified_graph.unlinked);

    let req3 = query_requirement_relations(&db, "ENG-REQ-003").expect("query ENG-REQ-003");
    assert!(
        req3.parts.is_empty(),
        "unmapped ENG-REQ-003 must not have a guessed applies_to edge"
    );
    assert!(
        req3.analyses.is_empty(),
        "unmapped ENG-REQ-003 must not have a guessed verifies edge"
    );
}

#[test]
fn rebuilding_graph_twice_is_order_and_byte_identical() {
    let base = root();
    let ontology = load_engineering_ontology().expect("LinkML ontology should load");

    let graph_a =
        build_engineering_graph(&base, "samples/mapping.json").expect("first build should succeed");
    let graph_b = build_engineering_graph(&base, "samples/mapping.json")
        .expect("second build should succeed");
    assert_eq!(graph_a, graph_b);
    assert_eq!(
        canonical_graph_json_bytes(&graph_a).expect("serialize first build"),
        canonical_graph_json_bytes(&graph_b).expect("serialize second build")
    );

    let db_a = load_graph_into_relate(&graph_a, &ontology).expect("first Relate load");
    let db_b = load_graph_into_relate(&graph_b, &ontology).expect("second Relate load");

    let exported_a = export_relate_graph(&db_a).expect("first Relate export");
    let exported_b = export_relate_graph(&db_b).expect("second Relate export");
    assert_eq!(exported_a.nodes, exported_b.nodes);
    assert_eq!(exported_a.edges, exported_b.edges);
    assert_eq!(exported_a.unlinked, exported_b.unlinked);

    let bytes_a = export_relate_graph_json_bytes(&db_a).expect("first Relate JSON bytes");
    let bytes_b = export_relate_graph_json_bytes(&db_b).expect("second Relate JSON bytes");
    assert_eq!(
        bytes_a, bytes_b,
        "serialized Relate graphs must be byte-identical"
    );
    assert_eq!(
        bytes_a,
        canonical_graph_json_bytes(&graph_a).expect("canonical JSON bytes"),
        "Relate round-trip serialization must match canonical graph bytes"
    );
}
