mod common;

use engraphia::{
    parse_calculix_analysis, parse_reqif_records, parse_step_records, CalculixBoundaryCondition,
    StepPartAttributeValue,
};
use std::fs;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const STEP_PATH: &str = "samples/step/bracket_assembly.step";
const REQIF_PATH: &str = "samples/reqif/bracket_requirements.reqif";
const INP_PATH: &str = "samples/calculix/plate.inp";
const DAT_PATH: &str = "samples/calculix/plate.dat";
const FRD_PATH: &str = "samples/calculix/plate.frd";
const MAPPING_PATH: &str = "samples/mapping.json";

fn temp_directory(test_name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system time should be after the epoch")
        .as_nanos();
    let directory = std::env::temp_dir().join(format!(
        "engraphia-{test_name}-{}-{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&directory).expect("temporary test directory should be created");
    directory
}

fn copy_calculix_samples(directory: &Path) {
    for (source, target) in [
        (INP_PATH, "plate.inp"),
        (DAT_PATH, "plate.dat"),
        (FRD_PATH, "plate.frd"),
    ] {
        fs::write(directory.join(target), common::sample_text(source))
            .expect("sample copy should be written");
    }
}

fn error_without_panic<T, F>(function: F) -> String
where
    F: FnOnce() -> Result<T, String>,
{
    match catch_unwind(AssertUnwindSafe(function)) {
        Ok(Err(error)) => error,
        Ok(Ok(_)) => panic!("parser unexpectedly accepted malformed input"),
        Err(_) => panic!("parser panicked on malformed input"),
    }
}

#[test]
fn step_records_keep_entity_names_product_ids_links_and_attributes() {
    let root = common::root();
    let records = parse_step_records(&root, STEP_PATH).expect("STEP sample should parse");

    assert_eq!(records.assembly.entity_name, "#10");
    assert_eq!(records.assembly.formation_entity_name, "#11");
    assert_eq!(records.assembly.definition_entity_name, "#12");
    assert_eq!(records.assembly.product_id, "ENG-BRACKET-ASSY");
    assert_eq!(records.assembly.name, "Bracket assembly");
    assert_eq!(
        records.assembly.description,
        "Self-made parent assembly of plate and rib"
    );
    assert_eq!(
        records.assembly.source.file_name,
        "samples/step/bracket_assembly.step"
    );
    assert_eq!(
        records.assembly.source.sha256,
        "adfc524fe6ad2d52f1f93502e35cfc5f9c747d93f82cfe145b02bf2164fe11ac"
    );

    let links = &records.assembly.part_links;
    assert_eq!(links.len(), 2);
    assert_eq!(links[0].usage_entity_name, "#40");
    assert_eq!(links[0].assembly_definition_entity_name, "#12");
    assert_eq!(links[0].part_definition_entity_name, "#22");
    assert_eq!(links[0].part_product_entity_name, "#20");
    assert_eq!(links[0].part_product_id, "ENG-PLATE");
    assert_eq!(links[0].source.file_name, STEP_PATH);
    assert_eq!(
        links[0].source.sha256,
        "adfc524fe6ad2d52f1f93502e35cfc5f9c747d93f82cfe145b02bf2164fe11ac"
    );
    assert_eq!(links[1].usage_entity_name, "#41");
    assert_eq!(links[1].assembly_definition_entity_name, "#12");
    assert_eq!(links[1].part_definition_entity_name, "#32");
    assert_eq!(links[1].part_product_entity_name, "#30");
    assert_eq!(links[1].part_product_id, "ENG-RIB");

    assert_eq!(records.parts.len(), 2);
    let plate = &records.parts[0];
    assert_eq!(plate.entity_name, "#20");
    assert_eq!(plate.formation_entity_name, "#21");
    assert_eq!(plate.definition_entity_name, "#22");
    assert_eq!(plate.product_id, "ENG-PLATE");
    assert_eq!(plate.name, "Plate");
    assert_eq!(
        plate.description,
        "Self-made cantilever plate, 100 x 10 x 5 mm"
    );
    let rib = &records.parts[1];
    assert_eq!(rib.entity_name, "#30");
    assert_eq!(rib.formation_entity_name, "#31");
    assert_eq!(rib.definition_entity_name, "#32");
    assert_eq!(rib.product_id, "ENG-RIB");
    assert_eq!(rib.name, "Rib");
    assert_eq!(rib.description, "Self-made stiffening rib");

    assert_eq!(records.part_attributes.len(), 5);
    let plate_material = &records.part_attributes[0];
    assert_eq!(plate_material.property_definition_entity_name, "#50");
    assert_eq!(plate_material.representation_item_entity_name, "#51");
    assert_eq!(plate_material.part_definition_entity_name, "#22");
    assert_eq!(plate_material.part_product_entity_name, "#20");
    assert_eq!(plate_material.part_product_id, "ENG-PLATE");
    assert_eq!(plate_material.property_name, "material");
    assert_eq!(plate_material.attribute_name, "material");
    assert_eq!(
        plate_material.value,
        StepPartAttributeValue::Descriptive {
            value: "steel".to_string()
        }
    );

    let rib_material = &records.part_attributes[1];
    assert_eq!(rib_material.property_definition_entity_name, "#54");
    assert_eq!(rib_material.representation_item_entity_name, "#55");
    assert_eq!(rib_material.part_definition_entity_name, "#32");
    assert_eq!(rib_material.part_product_entity_name, "#30");
    assert_eq!(rib_material.part_product_id, "ENG-RIB");
    assert_eq!(
        rib_material.value,
        StepPartAttributeValue::Descriptive {
            value: "steel".to_string()
        }
    );

    let expected_dimensions = [
        ("#61", "length", 100.0),
        ("#62", "width", 10.0),
        ("#63", "thickness", 5.0),
    ];
    for (attribute, (item_entity, name, measure)) in
        records.part_attributes[2..].iter().zip(expected_dimensions)
    {
        assert_eq!(attribute.property_definition_entity_name, "#60");
        assert_eq!(attribute.representation_item_entity_name, item_entity);
        assert_eq!(attribute.part_definition_entity_name, "#22");
        assert_eq!(attribute.part_product_entity_name, "#20");
        assert_eq!(attribute.part_product_id, "ENG-PLATE");
        assert_eq!(attribute.property_name, "dimensions");
        assert_eq!(attribute.attribute_name, name);
        assert_eq!(
            attribute.value,
            StepPartAttributeValue::LengthMeasure {
                measure,
                unit_entity_name: "#70".to_string(),
                unit_name: "millimetre".to_string(),
            }
        );
    }
}

#[test]
fn reqif_records_have_handwritten_text_and_thresholds() {
    let root = common::root();
    let records = parse_reqif_records(&root, REQIF_PATH).expect("ReqIF sample should parse");
    let expected = [
        (
            "ENG-REQ-001",
            "The maximum displacement magnitude of the plate shall not exceed 0.20 mm under the tip load.",
            Some(0.20),
        ),
        (
            "ENG-REQ-002",
            "The maximum displacement magnitude of the plate shall not exceed 0.10 mm under the tip load.",
            Some(0.10),
        ),
        ("ENG-REQ-003", "The rib shall be made of steel.", None),
    ];
    assert_eq!(records.len(), expected.len());
    for (record, (identifier, text, threshold)) in records.iter().zip(expected) {
        assert_eq!(record.identifier, identifier);
        assert_eq!(record.text, text);
        assert_eq!(record.threshold_value, threshold);
        assert_eq!(
            record.source.file_name,
            "samples/reqif/bracket_requirements.reqif"
        );
        assert_eq!(
            record.source.sha256,
            "6c68dc10d0df0f38b1fb087206f5670bf68e6e093828c78c0095ade1a689e819"
        );
    }
}

#[test]
fn calculix_record_combines_input_results_and_mapping() {
    let root = common::root();
    let record = parse_calculix_analysis(&root, INP_PATH, DAT_PATH, FRD_PATH, Some(MAPPING_PATH))
        .expect("CalculiX sample files should parse");

    assert_eq!(record.analysis_case_id, "ENG-CCX-PLATE-STATIC-001");
    assert_eq!(
        record.boundary_conditions,
        vec![
            CalculixBoundaryCondition::DisplacementRestraint {
                node_set_name: Some("FIXED".to_string()),
                nodes: vec![1, 6, 11, 16],
                first_degree_of_freedom: 1,
                last_degree_of_freedom: 3,
            },
            CalculixBoundaryCondition::ConcentratedLoad {
                node_set_name: Some("TIP".to_string()),
                nodes: vec![5, 10, 15, 20],
                degree_of_freedom: 3,
                value: -25.0,
            },
        ]
    );
    assert!(
        (record.maximum_displacement - 0.14057238068413694).abs() < 1e-15,
        "unexpected maximum displacement {}",
        record.maximum_displacement
    );
    assert_eq!(record.displacement_unit, "mm");
    assert!(
        (record.maximum_stress_component - 23.40133).abs() < 1e-8,
        "unexpected maximum stress component {}",
        record.maximum_stress_component
    );
    assert_eq!(record.stress_unit, "MPa");
    assert_eq!(
        record.analyzed_part_step_product_id.as_deref(),
        Some("ENG-PLATE")
    );

    let expected_hashes = [
        (
            &record.input_file,
            INP_PATH,
            "cca70dc6b21b2f381ea718391a3bbc4bdfeebc3a1ea584599e15c250e8265bf0",
        ),
        (
            &record.dat_file,
            DAT_PATH,
            "a3222dced6df021c12d719999f8a8226abcf286eebfefe3a30b496092e684366",
        ),
        (
            &record.frd_file,
            FRD_PATH,
            "9a7f9b4512a93857abf22af5cdb78f24f8e080d31a2bdddde7c8db3ab17fc25a",
        ),
    ];
    for (source, file_name, sha256) in expected_hashes {
        assert_eq!(source.file_name, file_name);
        assert_eq!(source.sha256, sha256);
    }
    let mapping = record
        .mapping_file
        .as_ref()
        .expect("mapping provenance should be present");
    assert_eq!(mapping.file_name, MAPPING_PATH);
    assert_eq!(
        mapping.sha256,
        "bec44ca811d916f60d9c678e678278c73e7e19ed06b14176168bf16bd16bae48"
    );
}

#[test]
fn calculix_mapping_without_analyzed_part_gives_none() {
    let directory = temp_directory("mapping-without-part");
    copy_calculix_samples(&directory);
    fs::write(
        directory.join("mapping.json"),
        r#"{"analyses":[{"analysis_case_id":"ENG-CCX-PLATE-STATIC-001"}]}"#,
    )
    .expect("mapping copy should be written");
    let record = parse_calculix_analysis(
        &directory,
        "plate.inp",
        "plate.dat",
        "plate.frd",
        Some("mapping.json"),
    )
    .expect("analysis files should parse even when the part is absent");
    assert_eq!(record.analyzed_part_step_product_id, None);
    assert_eq!(
        record.mapping_file.map(|source| source.file_name),
        Some("mapping.json".to_string())
    );
    fs::remove_dir_all(directory).expect("temporary test directory should be removed");
}

#[test]
fn truncated_step_returns_file_error_without_panic() {
    let directory = temp_directory("bad-step");
    let text = common::sample_text(STEP_PATH);
    let truncated: String = text.lines().take(12).collect::<Vec<_>>().join("\n");
    fs::write(directory.join("bad.step"), truncated).expect("bad STEP file should be written");
    let error = error_without_panic(|| parse_step_records(&directory, "bad.step"));
    assert!(error.contains("bad.step"), "{error}");
    fs::remove_dir_all(directory).expect("temporary test directory should be removed");
}

#[test]
fn truncated_reqif_returns_file_error_without_panic() {
    let directory = temp_directory("bad-reqif");
    let text = common::sample_text(REQIF_PATH);
    let truncated: String = text.lines().take(45).collect::<Vec<_>>().join("\n");
    fs::write(directory.join("bad.reqif"), truncated).expect("bad ReqIF file should be written");
    let error = error_without_panic(|| parse_reqif_records(&directory, "bad.reqif"));
    assert!(error.contains("bad.reqif"), "{error}");
    fs::remove_dir_all(directory).expect("temporary test directory should be removed");
}

#[test]
fn semantically_invalid_step_and_reqif_return_file_errors_without_panic() {
    let directory = temp_directory("semantic-format-errors");
    let bad_step = common::sample_text(STEP_PATH).replacen("#12,#22,$);", "#12,#99,$);", 1);
    fs::write(directory.join("bad.step"), bad_step).expect("bad STEP file should be written");
    let error = error_without_panic(|| parse_step_records(&directory, "bad.step"));
    assert!(error.contains("bad.step"), "{error}");
    assert!(error.contains("#99"), "{error}");

    let bad_reqif =
        common::sample_text(REQIF_PATH).replacen("THE-VALUE=\"0.20\"", "THE-VALUE=\"abc\"", 1);
    fs::write(directory.join("bad.reqif"), bad_reqif).expect("bad ReqIF file should be written");
    let error = error_without_panic(|| parse_reqif_records(&directory, "bad.reqif"));
    assert!(error.contains("bad.reqif"), "{error}");
    assert!(error.contains("not numeric"), "{error}");
    fs::remove_dir_all(directory).expect("temporary test directory should be removed");
}

#[test]
fn truncated_calculix_files_return_file_errors_without_panic() {
    for (target, source, line_count) in [
        ("plate.inp", INP_PATH, 10),
        ("plate.dat", DAT_PATH, 4),
        ("plate.frd", FRD_PATH, 10),
    ] {
        let directory = temp_directory("bad-calculix");
        copy_calculix_samples(&directory);
        let truncated: String = common::sample_text(source)
            .lines()
            .take(line_count)
            .collect::<Vec<_>>()
            .join("\n");
        fs::write(directory.join(target), truncated).expect("bad CalculiX file should be written");
        let error = error_without_panic(|| {
            parse_calculix_analysis(&directory, "plate.inp", "plate.dat", "plate.frd", None)
        });
        assert!(error.contains(target), "{error}");
        fs::remove_dir_all(directory).expect("temporary test directory should be removed");
    }
}

#[test]
fn corrupted_calculix_numeric_fields_return_file_errors_without_panic() {
    for (target, source, original, replacement) in [
        ("plate.inp", INP_PATH, "1, 6, 11, 16", "1, six"),
        ("plate.dat", DAT_PATH, "-1.404739E-01", "not-a-number"),
        ("plate.frd", FRD_PATH, "-1.40474E-01", "XXXXXXXXXXXX"),
    ] {
        let directory = temp_directory("corrupt-calculix");
        copy_calculix_samples(&directory);
        let corrupted = common::sample_text(source).replacen(original, replacement, 1);
        fs::write(directory.join(target), corrupted)
            .expect("corrupted CalculiX file should be written");
        let error = error_without_panic(|| {
            parse_calculix_analysis(&directory, "plate.inp", "plate.dat", "plate.frd", None)
        });
        assert!(error.contains(target), "{error}");
        fs::remove_dir_all(directory).expect("temporary test directory should be removed");
    }
}

#[test]
fn inconsistent_input_and_frd_case_ids_are_rejected() {
    let directory = temp_directory("inconsistent-case");
    copy_calculix_samples(&directory);
    let input = common::sample_text(INP_PATH)
        .replace("ENG-CCX-PLATE-STATIC-001", "ENG-CCX-PLATE-STATIC-999");
    fs::write(directory.join("plate.inp"), input).expect("modified input should be written");
    let error = error_without_panic(|| {
        parse_calculix_analysis(&directory, "plate.inp", "plate.dat", "plate.frd", None)
    });
    assert!(error.contains("plate.inp"), "{error}");
    assert!(error.contains("plate.frd"), "{error}");
    assert!(error.contains("inconsistent"), "{error}");
    fs::remove_dir_all(directory).expect("temporary test directory should be removed");
}

#[test]
fn calculix_dat_cut_after_displacements_or_inside_stress_block_is_rejected() {
    let dat = common::sample_text(DAT_PATH);
    let lines: Vec<&str> = dat.lines().collect();
    let after_displacements = lines[..14].join("\n") + "\n";
    let inside_stress_block = lines[..30].join("\n") + "\n";
    let inside_last_number = dat[..dat.trim_end().len() - 7].to_string();
    assert!(
        inside_last_number.ends_with("-2.031"),
        "{inside_last_number:?}"
    );
    for (case, content) in [
        ("after displacements", after_displacements),
        ("inside stress block", inside_stress_block),
        ("inside last number", inside_last_number),
    ] {
        let directory = temp_directory("cut-dat");
        copy_calculix_samples(&directory);
        fs::write(directory.join("plate.dat"), content).expect("cut .dat should be written");
        let error = error_without_panic(|| {
            parse_calculix_analysis(&directory, "plate.inp", "plate.dat", "plate.frd", None)
        });
        assert!(error.contains("plate.dat"), "{case}: {error}");
        fs::remove_dir_all(directory).expect("temporary test directory should be removed");
    }
}
