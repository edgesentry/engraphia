mod common;

use engraphia::{
    evaluate_analysis_verdicts, maximum_tip_displacement_magnitude, parse_tip_displacements,
    validate_analysis_results, within_relative_tolerance, RELATIVE_TOLERANCE,
};

const EXPECTED_MAXIMUM: f64 = 0.14057238068413694;

#[test]
fn tip_displacement_metric_matches_handwritten_expectation() {
    let root = common::root();
    let mapping = common::mapping_value();
    let dat = common::sample_text("samples/calculix/plate.dat");
    let rows = parse_tip_displacements(&dat).expect("TIP displacement block should parse");
    assert_eq!(rows.len(), 4);
    assert_eq!(
        rows.iter().map(|row| row.node).collect::<Vec<_>>(),
        vec![5, 10, 15, 20]
    );
    let maximum = maximum_tip_displacement_magnitude(&dat).expect("maximum should parse");
    assert!(
        within_relative_tolerance(maximum, EXPECTED_MAXIMUM, RELATIVE_TOLERANCE),
        "maximum {maximum:.17} differs from expected {EXPECTED_MAXIMUM:.17}"
    );
    if let Err(error) = validate_analysis_results(&mapping, &root) {
        panic!("analysis validation failed:\n{error}");
    }
}

#[test]
fn one_requirement_passes_and_one_fails() {
    let root = common::root();
    let mapping = common::mapping_value();
    let evaluations =
        evaluate_analysis_verdicts(&mapping, &root).expect("analysis verdicts should evaluate");
    assert_eq!(evaluations.len(), 2);
    let first = evaluations
        .iter()
        .find(|evaluation| evaluation.reqif_spec_object_identifier == "ENG-REQ-001")
        .expect("ENG-REQ-001 evaluation should exist");
    assert_eq!(first.threshold_value, 0.2);
    assert_eq!(first.threshold_unit, "mm");
    assert_eq!(first.threshold_operator, "le");
    assert_eq!(first.actual_verdict, "pass");
    assert_eq!(first.expected_verdict, "pass");
    let second = evaluations
        .iter()
        .find(|evaluation| evaluation.reqif_spec_object_identifier == "ENG-REQ-002")
        .expect("ENG-REQ-002 evaluation should exist");
    assert_eq!(second.threshold_value, 0.1);
    assert_eq!(second.threshold_unit, "mm");
    assert_eq!(second.threshold_operator, "le");
    assert_eq!(second.actual_verdict, "fail");
    assert_eq!(second.expected_verdict, "fail");
    assert_eq!(
        evaluations
            .iter()
            .filter(|evaluation| evaluation.actual_verdict == "pass")
            .count(),
        1
    );
    assert_eq!(
        evaluations
            .iter()
            .filter(|evaluation| evaluation.actual_verdict == "fail")
            .count(),
        1
    );
    for evaluation in evaluations {
        assert!(
            within_relative_tolerance(
                evaluation.measured_value,
                EXPECTED_MAXIMUM,
                RELATIVE_TOLERANCE
            ),
            "evaluation maximum differs from the handwritten value"
        );
    }
}
