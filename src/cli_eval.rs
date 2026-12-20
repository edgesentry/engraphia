use engraphia::{
    export_baseline_raw_files_prompts, export_baseline_text2cypher_prompts, load_eval_suite,
    read_predictions_jsonl, render_summary_markdown, resolve_git_commits_with_overrides,
    run_integrated_eval, score_predictions, write_jsonl, BASELINE_RAW_FILES, BASELINE_TEXT2CYPHER,
    EVAL_QUESTIONS_PATH,
};
use std::fs;
use std::path::{Path, PathBuf};

const EVAL_USAGE: &str = "Usage:
  engraphia eval export-prompts --baseline <raw_files|text2cypher> --out <path.jsonl> [--questions <path>] [--repo-root <path>]
  engraphia eval run-integrated --out <predictions.jsonl> [--questions <path>] [--repo-root <path>] [--summary-json <path>] [--summary-md <path>] [--ontographia-dir <dir>] [--ontographia-commit <sha>] [--priora-dir <dir>] [--priora-commit <sha>]
  engraphia eval score --predictions <path.jsonl> --run-label <label> [--questions <path>] [--repo-root <path>] [--model-id <id>] [--summary-json <path>] [--summary-md <path>] [--ontographia-dir <dir>] [--ontographia-commit <sha>] [--priora-dir <dir>] [--priora-commit <sha>]
";

fn value_after(args: &[String], index: &mut usize, flag: &str) -> Result<String, String> {
    *index += 1;
    let value = args
        .get(*index)
        .ok_or_else(|| format!("{flag} requires a value"))?;
    if value.starts_with("--") {
        return Err(format!("{flag} requires a value"));
    }
    Ok(value.clone())
}

fn default_repo_root() -> PathBuf {
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

fn write_summary_files(
    summary: &engraphia::EvalSummary,
    summary_json: Option<&Path>,
    summary_md: Option<&Path>,
) -> Result<(), String> {
    let json_text = serde_json::to_string_pretty(summary)
        .map_err(|error| format!("cannot serialize eval summary JSON: {error}"))?;
    if let Some(path) = summary_json {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|error| {
                    format!("cannot create directory {}: {error}", parent.display())
                })?;
            }
        }
        fs::write(path, format!("{json_text}\n"))
            .map_err(|error| format!("cannot write summary JSON {}: {error}", path.display()))?;
    }
    let md_text = render_summary_markdown(summary);
    if let Some(path) = summary_md {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|error| {
                    format!("cannot create directory {}: {error}", parent.display())
                })?;
            }
        }
        fs::write(path, &md_text).map_err(|error| {
            format!("cannot write summary Markdown {}: {error}", path.display())
        })?;
    }
    if summary_json.is_none() && summary_md.is_none() {
        print!("{md_text}");
    }
    Ok(())
}

fn run_export_prompts(args: &[String]) -> Result<i32, String> {
    let mut baseline = None;
    let mut out = None;
    let mut questions = None;
    let mut repo_root = default_repo_root();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--baseline" => baseline = Some(value_after(args, &mut i, "--baseline")?),
            "--out" => out = Some(PathBuf::from(value_after(args, &mut i, "--out")?)),
            "--questions" => {
                questions = Some(PathBuf::from(value_after(args, &mut i, "--questions")?))
            }
            "--repo-root" => {
                repo_root = PathBuf::from(value_after(args, &mut i, "--repo-root")?);
            }
            "--help" | "-h" => {
                print!("{EVAL_USAGE}");
                return Ok(0);
            }
            other => return Err(format!("unknown eval export-prompts argument {other}")),
        }
        i += 1;
    }

    let baseline = baseline.ok_or_else(|| "missing required option --baseline".to_string())?;
    let out = out.ok_or_else(|| "missing required option --out".to_string())?;
    let questions_path = questions.unwrap_or_else(|| repo_root.join(EVAL_QUESTIONS_PATH));
    let suite = load_eval_suite(&questions_path)?;

    let prompts = match baseline.as_str() {
        BASELINE_RAW_FILES => export_baseline_raw_files_prompts(&repo_root, &suite)?,
        BASELINE_TEXT2CYPHER => export_baseline_text2cypher_prompts(&repo_root, &suite)?,
        other => {
            return Err(format!(
                "unsupported baseline '{other}' (expected {BASELINE_RAW_FILES} or {BASELINE_TEXT2CYPHER})"
            ));
        }
    };
    write_jsonl(&out, &prompts)?;
    let total_tokens: u64 = prompts.iter().map(|p| p.estimated_input_tokens).sum();
    let total_bytes: u64 = prompts.iter().map(|p| p.payload_bytes).sum();
    println!(
        "{}",
        serde_json::json!({
            "baseline": baseline,
            "questions": prompts.len(),
            "total_payload_bytes": total_bytes,
            "total_estimated_input_tokens": total_tokens,
            "out": out.display().to_string(),
        })
    );
    Ok(0)
}

fn run_integrated_cmd(args: &[String]) -> Result<i32, String> {
    let mut out = None;
    let mut questions = None;
    let mut repo_root = default_repo_root();
    let mut summary_json = None;
    let mut summary_md = None;
    let mut ontographia_dir = None;
    let mut ontographia_commit = None;
    let mut priora_dir = None;
    let mut priora_commit = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out" => out = Some(PathBuf::from(value_after(args, &mut i, "--out")?)),
            "--questions" => {
                questions = Some(PathBuf::from(value_after(args, &mut i, "--questions")?))
            }
            "--repo-root" => {
                repo_root = PathBuf::from(value_after(args, &mut i, "--repo-root")?);
            }
            "--summary-json" => {
                summary_json = Some(PathBuf::from(value_after(args, &mut i, "--summary-json")?))
            }
            "--summary-md" => {
                summary_md = Some(PathBuf::from(value_after(args, &mut i, "--summary-md")?))
            }
            "--ontographia-dir" => {
                ontographia_dir = Some(PathBuf::from(value_after(
                    args,
                    &mut i,
                    "--ontographia-dir",
                )?))
            }
            "--ontographia-commit" => {
                ontographia_commit = Some(value_after(args, &mut i, "--ontographia-commit")?)
            }
            "--priora-dir" => {
                priora_dir = Some(PathBuf::from(value_after(args, &mut i, "--priora-dir")?))
            }
            "--priora-commit" => {
                priora_commit = Some(value_after(args, &mut i, "--priora-commit")?)
            }
            "--help" | "-h" => {
                print!("{EVAL_USAGE}");
                return Ok(0);
            }
            other => return Err(format!("unknown eval run-integrated argument {other}")),
        }
        i += 1;
    }

    let out = out.ok_or_else(|| "missing required option --out".to_string())?;
    let questions_path = questions.unwrap_or_else(|| repo_root.join(EVAL_QUESTIONS_PATH));
    let suite = load_eval_suite(&questions_path)?;
    let predictions = run_integrated_eval(&repo_root, &suite)?;
    write_jsonl(&out, &predictions)?;

    let commits = resolve_git_commits_with_overrides(
        &repo_root,
        ontographia_dir.as_deref(),
        ontographia_commit.as_deref(),
        priora_dir.as_deref(),
        priora_commit.as_deref(),
    );
    let summary = score_predictions(&suite, &predictions, "engraphia-integrated", None, commits)?;
    write_summary_files(&summary, summary_json.as_deref(), summary_md.as_deref())?;
    Ok(0)
}

fn run_score_cmd(args: &[String]) -> Result<i32, String> {
    let mut predictions_path = None;
    let mut run_label = None;
    let mut questions = None;
    let mut repo_root = default_repo_root();
    let mut model_id = None;
    let mut summary_json = None;
    let mut summary_md = None;
    let mut ontographia_dir = None;
    let mut ontographia_commit = None;
    let mut priora_dir = None;
    let mut priora_commit = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--predictions" => {
                predictions_path = Some(PathBuf::from(value_after(args, &mut i, "--predictions")?))
            }
            "--run-label" => run_label = Some(value_after(args, &mut i, "--run-label")?),
            "--questions" => {
                questions = Some(PathBuf::from(value_after(args, &mut i, "--questions")?))
            }
            "--repo-root" => {
                repo_root = PathBuf::from(value_after(args, &mut i, "--repo-root")?);
            }
            "--model-id" => model_id = Some(value_after(args, &mut i, "--model-id")?),
            "--summary-json" => {
                summary_json = Some(PathBuf::from(value_after(args, &mut i, "--summary-json")?))
            }
            "--summary-md" => {
                summary_md = Some(PathBuf::from(value_after(args, &mut i, "--summary-md")?))
            }
            "--ontographia-dir" => {
                ontographia_dir = Some(PathBuf::from(value_after(
                    args,
                    &mut i,
                    "--ontographia-dir",
                )?))
            }
            "--ontographia-commit" => {
                ontographia_commit = Some(value_after(args, &mut i, "--ontographia-commit")?)
            }
            "--priora-dir" => {
                priora_dir = Some(PathBuf::from(value_after(args, &mut i, "--priora-dir")?))
            }
            "--priora-commit" => {
                priora_commit = Some(value_after(args, &mut i, "--priora-commit")?)
            }
            "--help" | "-h" => {
                print!("{EVAL_USAGE}");
                return Ok(0);
            }
            other => return Err(format!("unknown eval score argument {other}")),
        }
        i += 1;
    }

    let predictions_path =
        predictions_path.ok_or_else(|| "missing required option --predictions".to_string())?;
    let run_label = run_label.ok_or_else(|| "missing required option --run-label".to_string())?;
    let questions_path = questions.unwrap_or_else(|| repo_root.join(EVAL_QUESTIONS_PATH));
    let suite = load_eval_suite(&questions_path)?;
    let predictions = read_predictions_jsonl(&predictions_path)?;
    let commits = resolve_git_commits_with_overrides(
        &repo_root,
        ontographia_dir.as_deref(),
        ontographia_commit.as_deref(),
        priora_dir.as_deref(),
        priora_commit.as_deref(),
    );
    let summary = score_predictions(&suite, &predictions, &run_label, model_id, commits)?;
    write_summary_files(&summary, summary_json.as_deref(), summary_md.as_deref())?;
    Ok(0)
}

pub fn run_eval(args: &[String]) -> Result<i32, String> {
    let Some((sub, rest)) = args.split_first() else {
        print!("{EVAL_USAGE}");
        return Ok(0);
    };
    match sub.as_str() {
        "export-prompts" => run_export_prompts(rest),
        "run-integrated" => run_integrated_cmd(rest),
        "score" => run_score_cmd(rest),
        "--help" | "-h" => {
            print!("{EVAL_USAGE}");
            Ok(0)
        }
        other => Err(format!("unknown eval subcommand '{other}'\n{EVAL_USAGE}")),
    }
}
