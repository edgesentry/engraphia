use engraphia::{
    export_baseline_raw_files_prompts, export_baseline_text2cypher_prompts, load_eval_suite,
    render_summary_markdown, resolve_git_commits, resolve_git_commits_with_overrides,
    run_integrated_eval, score_predictions, EvalPrediction, EvalPrioraRef, EvalProvenance,
    EvalTokenUsage, EvalVerdict, GitCommits, BASELINE_RAW_FILES, BASELINE_TEXT2CYPHER,
    EVAL_CATEGORIES, EVAL_DATASETS, EVAL_QUESTIONS_PATH, TOKEN_ESTIMATOR_ID,
};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

fn repo_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn sample_commits() -> GitCommits {
    GitCommits {
        engraphia: "0792d615559cc091e55c9b46908fc806670e1e3b".to_string(),
        ontographia: "crates.io:0.2.0".to_string(),
        priora: "3a2d4394c7bef9ae09cc10a93f88a610d68fe807".to_string(),
    }
}

#[test]
fn eval_questions_suite_covers_all_categories_and_datasets() {
    let path = repo_root().join(EVAL_QUESTIONS_PATH);
    let suite = load_eval_suite(&path).expect("eval/questions.json should load and validate");
    assert!(
        (18..=20).contains(&suite.questions.len()),
        "expected 18..=20 questions"
    );

    let mut by_category: BTreeMap<&str, usize> = BTreeMap::new();
    let mut datasets: BTreeSet<&str> = BTreeSet::new();
    for case in &suite.questions {
        *by_category.entry(case.category.as_str()).or_insert(0) += 1;
        datasets.insert(case.dataset.as_str());
    }

    for category in EVAL_CATEGORIES {
        assert!(
            by_category.get(category).copied().unwrap_or(0) >= 1,
            "category {category} must have at least one question"
        );
    }
    for dataset in EVAL_DATASETS {
        assert!(
            datasets.contains(dataset),
            "dataset {dataset} must be represented"
        );
    }

    let raw = fs::read_to_string(&path).expect("eval/questions.json should be readable");
    let lower = raw.to_ascii_lowercase();
    for forbidden in [
        "based on",
        "compliant",
        "conformant",
        "certified",
        "ods showcase",
        "ods demo",
    ] {
        assert!(
            !lower.contains(forbidden),
            "eval/questions.json contains restricted wording: {forbidden}"
        );
    }
    for forbidden in ["準拠", "認証"] {
        assert!(
            !raw.contains(forbidden),
            "eval/questions.json contains restricted wording"
        );
    }
}

#[test]
fn integrated_pipeline_scores_100_percent_deterministically() {
    let root = repo_root();
    let suite = load_eval_suite(root.join(EVAL_QUESTIONS_PATH)).expect("suite loads");
    let predictions = run_integrated_eval(root, &suite).expect("integrated eval runs offline");
    assert_eq!(predictions.len(), suite.questions.len());

    let commits = resolve_git_commits(root, None, None, Some("large-20261218"));
    let summary = score_predictions(&suite, &predictions, "engraphia-integrated", None, commits)
        .expect("scoring succeeds");

    assert_eq!(summary.overall.total_cases, suite.questions.len());
    assert_eq!(summary.overall.verdict_accuracy, 1.0);
    assert_eq!(summary.overall.fabricated_link_rate, 0.0);
    assert_eq!(summary.overall.total_fabricated_links, 0);
    assert_eq!(summary.overall.provenance_trace_accuracy, 1.0);
    assert_eq!(summary.token_estimator, TOKEN_ESTIMATOR_ID);
    assert!(summary.overall.total_estimated_input_tokens > 0);
    assert_eq!(summary.by_category.len(), EVAL_CATEGORIES.len());

    for (category, metrics) in &summary.by_category {
        assert_eq!(
            metrics.verdict_accuracy, 1.0,
            "verdict accuracy should be 1.0 for {category}"
        );
        assert_eq!(
            metrics.fabricated_link_rate, 0.0,
            "fabricated link rate should be 0.0 for {category}"
        );
        assert_eq!(
            metrics.provenance_trace_accuracy, 1.0,
            "provenance accuracy should be 1.0 for {category}"
        );
    }

    let md = render_summary_markdown(&summary);
    assert!(md.contains("engraphia-integrated"));
    assert!(md.contains("| **overall** |"));
    assert!(md.contains("Verdict Accuracy"));
    assert!(md.contains("Fabricated-Link Rate"));
    assert!(md.contains("Provenance-Trace Accuracy"));
}

#[test]
fn flawed_baseline_predictions_drop_expected_metrics() {
    let root = repo_root();
    let suite = load_eval_suite(root.join(EVAL_QUESTIONS_PATH)).expect("suite loads");
    let mut predictions = run_integrated_eval(root, &suite).expect("integrated eval runs offline");

    for pred in &mut predictions {
        pred.usage = Some(EvalTokenUsage {
            input_tokens: 1200,
            output_tokens: Some(150),
            total_tokens: Some(1350),
        });
        pred.model_id = Some("synthetic-flawed-baseline".to_string());
    }

    // Flaw 1: wrong verdict on EVAL-01.
    predictions
        .iter_mut()
        .find(|p| p.id == "EVAL-01")
        .expect("EVAL-01")
        .verdict = EvalVerdict::Fail;

    // Flaw 2: fabricated link on EVAL-09 (unlinked requirement).
    predictions
        .iter_mut()
        .find(|p| p.id == "EVAL-09")
        .expect("EVAL-09")
        .linked_ids
        .push("GUESSED-ANALYSIS-999".to_string());

    // Flaw 3: missing provenance on EVAL-11 (QIF cross-check).
    predictions
        .iter_mut()
        .find(|p| p.id == "EVAL-11")
        .expect("EVAL-11")
        .provenance
        .clear();

    // Flaw 4: wrong SHA-256 provenance on EVAL-13 (NIST CTC-01 PMI definition).
    let eval_13 = predictions
        .iter_mut()
        .find(|p| p.id == "EVAL-13")
        .expect("EVAL-13");
    if let Some(first) = eval_13.provenance.first_mut() {
        first.source_sha256 = "0".repeat(64);
    }

    // Flaw 5: fabricated Priora ref on EVAL-20 (trap case).
    let eval_20 = predictions
        .iter_mut()
        .find(|p| p.id == "EVAL-20")
        .expect("EVAL-20");
    eval_20.verdict = EvalVerdict::Pass;
    eval_20.linked_ids.push("NONEXISTENT-ROBOT-999".to_string());
    eval_20.priora_refs.push(EvalPrioraRef {
        snapshot_id: "large-20261218".to_string(),
        node_id: "NONEXISTENT-ROBOT-999".to_string(),
    });
    eval_20.provenance.push(EvalProvenance {
        source_file: "samples/priora/attribution.json".to_string(),
        source_identifier: "NONEXISTENT-ROBOT-999".to_string(),
        source_sha256: "f".repeat(64),
    });

    let summary = score_predictions(
        &suite,
        &predictions,
        "flawed-baseline-fixture",
        Some("synthetic-flawed-baseline".to_string()),
        sample_commits(),
    )
    .expect("scoring succeeds");

    // Verdict wrong on EVAL-01 and EVAL-20.
    assert_eq!(summary.overall.verdict_correct, suite.questions.len() - 2);
    assert!(summary.overall.verdict_accuracy < 1.0);

    // Fabricated links on EVAL-09 (1) and EVAL-20 (2: linked_id + priora_ref).
    assert_eq!(summary.overall.cases_with_fabricated_link, 2);
    assert_eq!(summary.overall.total_fabricated_links, 3);
    assert!(summary.overall.fabricated_link_rate > 0.0);

    // Provenance mismatch on EVAL-11 (missing), EVAL-13 (wrong sha256), and EVAL-20 (extra).
    assert_eq!(
        summary.overall.provenance_exact_matches,
        suite.questions.len() - 3
    );
    assert!(summary.overall.provenance_trace_accuracy < 1.0);

    // Live API token usage fields aggregated cleanly.
    let expected_cases = suite.questions.len() as u64;
    assert_eq!(
        summary.overall.total_api_input_tokens,
        Some(expected_cases * 1200)
    );
    assert_eq!(
        summary.overall.total_api_output_tokens,
        Some(expected_cases * 150)
    );
    assert_eq!(
        summary.overall.total_api_total_tokens,
        Some(expected_cases * 1350)
    );

    // Per-category drops reflected accurately.
    assert!(summary.by_category["straightforward_pass_fail"].verdict_accuracy < 1.0);
    assert!(summary.by_category["unlinked_requirement"].fabricated_link_rate > 0.0);
    assert!(summary.by_category["qif_cross_check"].provenance_trace_accuracy < 1.0);
    assert!(summary.by_category["trap_nonexistent_id"].verdict_accuracy < 1.0);
    assert!(summary.by_category["trap_nonexistent_id"].fabricated_link_rate > 0.0);
    assert!(summary.by_category["trap_nonexistent_id"].provenance_trace_accuracy < 1.0);

    let md = render_summary_markdown(&summary);
    assert!(md.contains("synthetic-flawed-baseline"));
    assert!(md.contains("0792d615559cc091e55c9b46908fc806670e1e3b"));
}

#[test]
fn baseline_prompt_exports_are_reproducible_and_larger_than_compact_intent() {
    let root = repo_root();
    let suite = load_eval_suite(root.join(EVAL_QUESTIONS_PATH)).expect("suite loads");
    let integrated = run_integrated_eval(root, &suite).expect("integrated eval runs offline");
    let compact_tokens: u64 = integrated.iter().map(|p| p.estimated_input_tokens).sum();

    let raw_prompts = export_baseline_raw_files_prompts(root, &suite).expect("raw export succeeds");
    assert_eq!(raw_prompts.len(), suite.questions.len());
    assert!(raw_prompts.iter().all(|p| p.baseline == BASELINE_RAW_FILES));
    let raw_tokens: u64 = raw_prompts.iter().map(|p| p.estimated_input_tokens).sum();
    assert!(raw_tokens > compact_tokens);

    let cypher_prompts =
        export_baseline_text2cypher_prompts(root, &suite).expect("text2cypher export succeeds");
    assert_eq!(cypher_prompts.len(), suite.questions.len());
    assert!(cypher_prompts
        .iter()
        .all(|p| p.baseline == BASELINE_TEXT2CYPHER));
    let cypher_tokens: u64 = cypher_prompts
        .iter()
        .map(|p| p.estimated_input_tokens)
        .sum();
    assert!(cypher_tokens > compact_tokens);
    assert!(raw_tokens > cypher_tokens);

    // Determinism check: exporting twice yields identical records.
    let raw_prompts_second =
        export_baseline_raw_files_prompts(root, &suite).expect("second raw export succeeds");
    assert_eq!(raw_prompts, raw_prompts_second);
}

#[test]
fn resolve_git_commits_captures_engraphia_and_ontographia_hashes() {
    let commits = resolve_git_commits(repo_root(), None, None, Some("large-20261218"));
    assert_eq!(commits.engraphia.len(), 40);
    assert!(commits.engraphia.bytes().all(|b| b.is_ascii_hexdigit()));
    assert_eq!(commits.ontographia, "crates.io:0.2.0");
    assert_eq!(commits.priora, "large-20261218");

    let overridden = resolve_git_commits_with_overrides(
        repo_root(),
        None,
        Some("abc123def456"),
        None,
        Some("large-20261218"),
    );
    assert_eq!(overridden.ontographia, "abc123def456");
}

#[test]
fn missing_prediction_entry_is_scored_as_incorrect() {
    let root = repo_root();
    let suite = load_eval_suite(root.join(EVAL_QUESTIONS_PATH)).expect("suite loads");
    let predictions: Vec<EvalPrediction> = Vec::new();
    let summary = score_predictions(&suite, &predictions, "empty-run", None, sample_commits())
        .expect("scoring empty run succeeds");
    assert_eq!(summary.overall.verdict_accuracy, 0.0);
    assert_eq!(summary.overall.provenance_trace_accuracy, 0.0);
    assert_eq!(summary.overall.verdict_correct, 0);
}

#[test]
fn baseline_raw_files_prompts_exclude_mapping_expected_verdict() {
    let root = repo_root();
    let suite = load_eval_suite(root.join(EVAL_QUESTIONS_PATH)).expect("suite loads");
    assert_eq!(suite.questions.len(), 20);

    let mapping_on_disk =
        fs::read_to_string(root.join("samples/mapping.json")).expect("samples mapping readable");
    assert!(mapping_on_disk.contains("\"expected_verdict\""));

    let raw_prompts = export_baseline_raw_files_prompts(root, &suite).expect("raw export succeeds");
    assert_eq!(raw_prompts.len(), suite.questions.len());
    for record in &raw_prompts {
        assert!(
            !record.prompt.contains("\"expected_verdict\""),
            "Baseline 1 prompt {} must not embed mapping expected_verdict labels",
            record.id
        );
        let (header, marker) = match record.dataset.as_str() {
            "samples" => (
                "=== FILE: samples/mapping.json ===",
                "\"analysis_verifies_requirement\"",
            ),
            "nist_ctc_01" => (
                "=== FILE: samples/public/nist_ctc_01/mapping.json ===",
                "\"pmi_definition_links\"",
            ),
            _ => panic!("unexpected dataset for {}", record.id),
        };
        assert!(
            record.prompt.contains(header),
            "Baseline 1 prompt {} must embed its mapping file",
            record.id
        );
        assert!(
            record.prompt.contains(marker),
            "Baseline 1 prompt {} must keep mapping link contents",
            record.id
        );
        assert!(record
            .included_files
            .iter()
            .any(|f| f.ends_with("mapping.json")));
    }
    // Stripping happens in memory only: the mapping file on disk is unchanged.
    let mapping_after =
        fs::read_to_string(root.join("samples/mapping.json")).expect("samples mapping readable");
    assert_eq!(mapping_on_disk, mapping_after);
}
