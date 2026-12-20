mod calculix;
mod common;
mod eval;
mod eval_runner;
mod graph;
mod graph_priora;
mod graph_qif;
mod graph_types;
mod intent_query;
mod io;
mod manifest;
mod mapping;
mod model;
mod ontology;
mod parse_calculix;
mod parse_qif;
mod parse_reqif;
mod parse_step;
mod priora;
mod prov;
mod qif;
mod qif_pmi;
mod query_prov;
mod records;
mod relate_store;
mod reqif;
mod step;
mod turtle_merge;
mod units;
mod verdict;

pub const RELATIVE_TOLERANCE: f64 = 1e-12;

pub use calculix::{
    evaluate_analysis_verdicts, maximum_tip_displacement_magnitude, parse_tip_displacements,
    validate_analysis_results, within_relative_tolerance,
};
pub use eval::{
    estimate_tokens, is_valid_sha256_hex, load_eval_suite, render_summary_markdown, score_case,
    score_predictions, validate_eval_suite, CaseScore, CategoryMetrics, EvalCase, EvalPrediction,
    EvalPrioraRef, EvalProvenance, EvalQuerySpec, EvalSuite, EvalSummary, EvalTokenUsage,
    EvalVerdict, GitCommits, EVAL_CATEGORIES, EVAL_DATASETS, EVAL_QUESTIONS_PATH,
    TOKEN_ESTIMATOR_ID,
};
pub use eval_runner::{
    export_baseline_raw_files_prompts, export_baseline_text2cypher_prompts, read_predictions_jsonl,
    resolve_git_commits, resolve_git_commits_with_overrides, run_integrated_eval, write_jsonl,
    ExportedPromptRecord, BASELINE_RAW_FILES, BASELINE_TEXT2CYPHER,
};
pub use graph::{
    build_engineering_graph, build_engineering_graph_from_mapping,
    build_engineering_graph_from_mapping_with_priora_bundle,
    build_engineering_graph_with_priora_bundle,
};
pub use graph_types::{
    validate_graph_against_ontology, EngineeringGraph, GraphEdge, GraphNode, GraphProperties,
    GraphScalar, MappedGraph, UnlinkedReport,
};
pub use intent_query::{
    answer_requirement_question, answer_requirement_question_with_intents_dir, bind_requirement_id,
    compile_analyses_verifying_requirement, compile_intent_file, compile_intent_file_with_ontology,
    compile_intent_json_with_ontology, compile_parts_for_requirement,
    compile_priora_for_requirement, compile_requirement_by_id, CompiledIntentQuery,
    ANALYSES_VERIFYING_REQUIREMENT_INTENT_PATH, PARTS_FOR_REQUIREMENT_INTENT_PATH,
    PRIORA_FOR_REQUIREMENT_INTENT_PATH, REQUIREMENT_BY_ID_INTENT_PATH, REQUIREMENT_ID_PLACEHOLDER,
};
pub use io::{read_json_value, read_manifest, read_mapping, sha256_file, sha256_hex_bytes};
pub use manifest::{
    validate_manifest, validate_manifest_file_presence, validate_manifest_metadata,
    validate_manifest_sample_coverage, validate_manifest_sha256,
};
pub use mapping::{validate_mapping_identifiers, validate_mapping_links, validate_priora_mapping};
pub use model::{
    AnalysisEvaluation, AnalysisMapping, AnalysisRequirementLink, AssemblyMapping, InspectionLink,
    Manifest, ManifestFile, Mapping, MappingFiles, PartMapping, PartPrioraLink,
    PrioraSnapshotMapping, ReqIfRealValue, ReqIfSpecObject, ReqIfStringValue, RequirementMapping,
    RequirementPartLink, StepEntity, TipDisplacement,
};
pub use ontology::{
    engineering_ontology_path, load_engineering_ontology, load_engineering_ontology_from_path,
    validate_engineering_ontology, ENGINEERING_CLASSES, ENGINEERING_ONTOLOGY_PATH,
    ENGINEERING_RELATIONSHIPS, RELATIONSHIP_PROVENANCE_PROPERTIES,
};
pub use parse_calculix::parse_calculix_analysis;
pub use parse_qif::parse_qif_records;
pub use parse_reqif::parse_reqif_records;
pub use parse_step::parse_step_records;
pub use priora::{
    load_priora_bundle_from_dir, load_priora_bundle_from_files, LoadedPrioraBundle,
    PrioraAttribution, PrioraBundleManifest, PrioraCatalog, PrioraSourceRecord,
    PRIORA_ATTRIBUTION_FORMAT, PRIORA_ATTRIBUTION_VERSION, PRIORA_BUNDLE_FORMAT,
    PRIORA_BUNDLE_FORMAT_VERSION,
};
pub use prov::{
    emit_answer_provenance, engraphia_tool_iri, evaluation_activity_iri, node_entity_iri,
    snapshot_iri, source_file_entity_iri, verdict_entity_iri, ProvenanceOptions,
    DEFAULT_SNAPSHOT_ID, ENGRAPHIA_PROV_BASE_IRI, ENGRAPHIA_TOOL_BASE_IRI,
};
pub use qif::{
    is_valid_uuid, parse_qif_document, QifCharacteristicDefinition, QifCharacteristicItem,
    QifCharacteristicMeasurement, QifDocument, QifDocumentKind, QifMeasurementPlan,
};
pub use qif_pmi::QifPmiDefinition;
pub use query_prov::{
    answer_requirement_question_with_query_traces, emit_intent_query_provenance,
    emit_joined_provenance, ExecutedIntentQuery, ANALYSES_VERIFYING_REQUIREMENT_ROLE,
    PARTS_FOR_REQUIREMENT_ROLE, PRIORA_FOR_REQUIREMENT_ROLE, REQUIREMENT_BY_ID_ROLE,
};
pub use records::{
    CalculixAnalysisRecord, CalculixBoundaryCondition, QifCharacteristicRecord, QifPlanRecord,
    QifPmiDefinitionRecord, QifRecords, QifResultRecord, RequirementRecord, SourceFileProvenance,
    StepAssemblyPartLink, StepAssemblyRecord, StepPartAttributeRecord, StepPartAttributeValue,
    StepPartRecord, StepRecords,
};
pub use relate_store::{
    canonical_graph_json, canonical_graph_json_bytes, export_relate_graph,
    export_relate_graph_json, export_relate_graph_json_bytes, load_graph_into_relate,
    load_mapped_graph_into_relate, query_requirement_relations, RelatedEntity,
    RequirementRelations,
};
pub use reqif::{parse_reqif_spec_objects, validate_reqif_document};
pub use step::{parse_step_entities, validate_step_document};
pub use units::{
    evaluate_threshold, parse_comparison_op, parse_ucum_unit, ComparisonOp, Dimension, Quantity,
    Threshold, UcumUnit,
};
pub use verdict::{
    evaluate_requirement_verdict, verdict_for_analysis, verdict_for_quantity, AnalysisAnswerRow,
    PartAnswerRow, PrioraNodeAnswerRow, RequirementAnswer, RequirementDetails, SourceReference,
    Verdict,
};
