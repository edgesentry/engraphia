mod common;

use common::root;
use engraphia::{
    answer_requirement_question, build_engineering_graph, build_engineering_graph_from_mapping,
    evaluate_threshold, load_engineering_ontology, load_graph_into_relate, parse_qif_document,
    parse_qif_records, parse_ucum_unit, read_mapping, sha256_file, validate_graph_against_ontology,
    verdict_for_analysis, Quantity, SourceFileProvenance, Threshold, Verdict,
};

const QIF_PATH: &str = "samples/qif/bracket_inspection.qif";
const QIF_SHA256: &str = "8a5755b9462bdfe888e4edaa142940782d089d75fa062ed88adc0c711f8453eb";

#[test]
fn committed_qif_sample_parses_with_provenance_and_unit_conversion() {
    let base = root();
    let records = parse_qif_records(&base, QIF_PATH).expect("QIF sample should parse");
    assert_eq!(
        records.document_qpid,
        "11111111-1111-4111-8111-111111111111"
    );
    assert_eq!(records.source.file_name, QIF_PATH);
    assert_eq!(records.source.sha256, QIF_SHA256);
    assert_eq!(records.characteristics.len(), 2);
    assert_eq!(records.plans.len(), 1);
    assert_eq!(records.results.len(), 2);

    let res1 = records
        .results
        .iter()
        .find(|r| r.id == "res-1")
        .expect("res-1 should exist");
    let ch1 = records
        .characteristics
        .iter()
        .find(|c| c.id == res1.characteristic_item_id)
        .expect("char-item-1 should exist");
    let measured1 = Quantity::parse(res1.measured_value, &res1.measured_unit).unwrap();
    let threshold1 =
        Threshold::from_parts("le", ch1.upper_tolerance, &ch1.nominal_unit, None, None).unwrap();
    assert!(evaluate_threshold(&measured1, &threshold1).unwrap());
    assert_eq!(res1.reported_status.as_deref(), Some("PASS"));

    let res2 = records
        .results
        .iter()
        .find(|r| r.id == "res-2")
        .expect("res-2 should exist");
    let ch2 = records
        .characteristics
        .iter()
        .find(|c| c.id == res2.characteristic_item_id)
        .expect("char-item-2 should exist");
    let measured2 = Quantity::parse(res2.measured_value, &res2.measured_unit).unwrap();
    let threshold2 =
        Threshold::from_parts("le", ch2.upper_tolerance, &ch2.nominal_unit, None, None).unwrap();
    assert!(!evaluate_threshold(&measured2, &threshold2).unwrap());
    assert_eq!(res2.reported_status.as_deref(), Some("FAIL"));
}

#[test]
fn engineering_graph_with_qif_validates_against_linkml_ontology() {
    let base = root();
    let ontology = load_engineering_ontology().expect("ontology should load");
    let graph = build_engineering_graph(&base, "samples/mapping.json").expect("graph builds");
    if let Err(error) = validate_graph_against_ontology(&graph, &ontology) {
        panic!("graph failed ontology validation:\n{error}");
    }

    for label in [
        "InspectionCharacteristic",
        "InspectionPlan",
        "InspectionResult",
    ] {
        assert!(
            graph.nodes.iter().any(|n| n.label == label),
            "missing {label} node in graph"
        );
    }
    for rel in [
        "plans_characteristic",
        "measures_part",
        "executes_plan",
        "verifies_characteristic",
        "verifies_requirement",
    ] {
        assert!(
            graph.edges.iter().any(|e| e.rel_type == rel),
            "missing {rel} edge in graph"
        );
    }
}

#[test]
fn qif_qpid_mismatch_in_mapping_is_rejected() {
    let base = root();
    let mut mapping = read_mapping(&base.join("samples/mapping.json")).expect("read mapping");
    mapping.inspection_links[0].qif_characteristic_qpid =
        "33333333-3333-4333-8333-333333333333".to_string();
    let mapping_source = SourceFileProvenance {
        file_name: "samples/mapping.json".to_string(),
        sha256: sha256_file(&base.join("samples/mapping.json")).expect("hash mapping"),
    };
    let error = build_engineering_graph_from_mapping(
        &base,
        "samples/mapping.json",
        &mapping,
        &mapping_source,
    )
    .expect_err("mismatched QPId must fail");
    assert!(
        error.contains("QPId mismatch"),
        "expected QPId mismatch error"
    );
}

#[test]
fn qif_rejects_missing_qpid_invalid_uuid_and_missing_elements() {
    let missing_qpid = r#"<QIFDocument><Characteristics/><Plan/><Results/></QIFDocument>"#;
    let err = parse_qif_document(missing_qpid).unwrap_err();
    assert!(err.contains("QPId"), "expected missing QPId error");

    let invalid_uuid = r#"<QIFDocument><QPId>not-a-uuid</QPId></QIFDocument>"#;
    let err = parse_qif_document(invalid_uuid).unwrap_err();
    assert!(
        err.contains("invalid QPId UUID"),
        "expected invalid QPId UUID error"
    );

    let missing_nominal = r#"<QIFDocument>
        <QPId>11111111-1111-4111-8111-111111111111</QPId>
        <Characteristics><CharacteristicItems>
            <CharacteristicItem id="c1">
                <QPId>22222222-2222-4222-8222-222222222222</QPId>
                <Name>Missing Nominal</Name>
                <UnitName>mm</UnitName>
            </CharacteristicItem>
        </CharacteristicItems></Characteristics>
    </QIFDocument>"#;
    let err = parse_qif_document(missing_nominal).unwrap_err();
    assert!(
        err.contains("NominalValue"),
        "expected missing NominalValue error"
    );

    let unresolved_ref = r#"<QIFDocument>
        <QPId>11111111-1111-4111-8111-111111111111</QPId>
        <Plan><MeasurementPlan id="p1">
            <QPId>44444444-4444-4444-8444-444444444444</QPId>
            <Name>Bad Plan</Name>
            <CharacteristicItemId>does-not-exist</CharacteristicItemId>
        </MeasurementPlan></Plan>
    </QIFDocument>"#;
    let err = parse_qif_document(unresolved_ref).unwrap_err();
    assert!(
        err.contains("unknown CharacteristicItemId"),
        "expected unknown CharacteristicItemId error"
    );
}

#[test]
fn ucum_rejects_unknown_unit_and_dimension_mismatch_explicitly() {
    assert!(parse_ucum_unit("MM").is_err());
    assert!(parse_ucum_unit("millimeter").is_err());

    let verdict = verdict_for_analysis(10.0, "mm", Some(20.0), Some("MPa"), Some("le"), None, None);
    assert!(
        matches!(verdict, Verdict::NotEvaluated { ref reason } if reason.contains("dimension mismatch")),
        "expected dimension mismatch NotEvaluated, got {verdict:?}"
    );
}

#[test]
fn range_threshold_evaluates_pass_and_fail_through_intent_query() {
    let base = root();
    let ontology = load_engineering_ontology().expect("ontology should load");
    let mapping_path = base.join("samples/mapping.json");
    let mapping_source = SourceFileProvenance {
        file_name: "samples/mapping.json".to_string(),
        sha256: sha256_file(&mapping_path).expect("hash mapping"),
    };

    for (min_um, max_um, expected_verdict) in
        [(100.0, 200.0, Verdict::Pass), (150.0, 200.0, Verdict::Fail)]
    {
        let mut mapping = read_mapping(&mapping_path).expect("read mapping");
        let req = mapping
            .requirements
            .iter_mut()
            .find(|r| r.reqif_spec_object_identifier == "ENG-REQ-001")
            .expect("ENG-REQ-001 in mapping");
        req.threshold_operator = Some("range".to_string());
        req.threshold_unit = Some("um".to_string());
        req.threshold_min = Some(min_um);
        req.threshold_max = Some(max_um);

        let graph = build_engineering_graph_from_mapping(
            &base,
            "samples/mapping.json",
            &mapping,
            &mapping_source,
        )
        .expect("graph should build");
        let database = load_graph_into_relate(&graph, &ontology).expect("graph loads into relate");
        let answer = answer_requirement_question(&database, "ENG-REQ-001")
            .expect("intent query answer should succeed");

        assert_eq!(
            answer.requirement.threshold_operator.as_deref(),
            Some("range")
        );
        assert_eq!(answer.requirement.threshold_unit.as_deref(), Some("um"));
        assert_eq!(answer.requirement.threshold_min, Some(min_um));
        assert_eq!(answer.requirement.threshold_max, Some(max_um));
        assert_eq!(answer.overall_verdict, expected_verdict);
        assert_eq!(answer.analyses.len(), 1);
        assert_eq!(answer.analyses[0].verdict, expected_verdict);
    }
}
