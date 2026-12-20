use engraphia::{
    answer_requirement_question_with_intents_dir, answer_requirement_question_with_query_traces,
    build_engineering_graph_with_priora_bundle, emit_answer_provenance, emit_joined_provenance,
    engineering_ontology_path, load_engineering_ontology_from_path, load_graph_into_relate,
    read_mapping, ProvenanceOptions, DEFAULT_SNAPSHOT_ID, ENGINEERING_ONTOLOGY_PATH,
};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

const USAGE: &str = "Usage: engraphia --samples-dir <path> --intents-dir <path> --requirement <id> [--ontology <path>] [--priora-bundle <dir>] [--snapshot-id <id>] [--generated-at <iso8601>] [--prov-o] [--prov-out <path>] [--prov-only] [--prov-joined] [--prov-joined-out <path>]

Evaluate a requirement against the joined engineering samples.

Options:
  --samples-dir <path>    Directory containing mapping.json and sample inputs
  --intents-dir <path>    Directory containing the four Intent JSON files
  --requirement <id>      Requirement identifier to evaluate
  --ontology <path>       LinkML ontology path (default: ontology/engineering.linkml.yaml)
  --priora-bundle <dir>   External Priora snapshot directory (manifest.json + attribution.json)
  --snapshot-id <id>      PROV-O snapshot identifier (default: engraphia-samples)
  --generated-at <stamp>  Timestamp for prov:generatedAtTime
  --prov-o                Append PROV-O Turtle after the answer JSON
  --prov-out <path>       Write PROV-O Turtle to a file
  --prov-only             Print only PROV-O Turtle
  --prov-joined           Print only joined engraphia/Ontographia PROV-O Turtle;
                          overrides --prov-o and --prov-only stdout modes
  --prov-joined-out <path>
                          Write joined PROV-O Turtle to a file
  -V, --version           Print version
  -h, --help              Print this help
";

#[derive(Debug)]
struct CliArgs {
    samples_dir: PathBuf,
    intents_dir: PathBuf,
    requirement: String,
    ontology: Option<PathBuf>,
    priora_bundle: Option<PathBuf>,
    snapshot_id: String,
    generated_at: Option<String>,
    prov_o: bool,
    prov_out: Option<PathBuf>,
    prov_only: bool,
    prov_joined: bool,
    prov_joined_out: Option<PathBuf>,
}

enum CliAction {
    Help,
    Version,
    Run(Box<CliArgs>),
}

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

fn parse_args(args: &[String]) -> Result<CliAction, String> {
    let mut samples_dir = None;
    let mut intents_dir = None;
    let mut requirement = None;
    let mut ontology = None;
    let mut priora_bundle = None;
    let mut snapshot_id = DEFAULT_SNAPSHOT_ID.to_string();
    let mut generated_at = None;
    let mut prov_o = false;
    let mut prov_out = None;
    let mut prov_only = false;
    let mut prov_joined = false;
    let mut prov_joined_out = None;

    let mut index = 0usize;
    while index < args.len() {
        match args[index].as_str() {
            "--samples-dir" => {
                samples_dir = Some(PathBuf::from(value_after(
                    args,
                    &mut index,
                    "--samples-dir",
                )?))
            }
            "--intents-dir" => {
                intents_dir = Some(PathBuf::from(value_after(
                    args,
                    &mut index,
                    "--intents-dir",
                )?))
            }
            "--requirement" => requirement = Some(value_after(args, &mut index, "--requirement")?),
            "--ontology" => {
                ontology = Some(PathBuf::from(value_after(args, &mut index, "--ontology")?))
            }
            "--priora-bundle" => {
                priora_bundle = Some(PathBuf::from(value_after(
                    args,
                    &mut index,
                    "--priora-bundle",
                )?))
            }
            "--snapshot-id" => snapshot_id = value_after(args, &mut index, "--snapshot-id")?,
            "--generated-at" => {
                generated_at = Some(value_after(args, &mut index, "--generated-at")?)
            }
            "--prov-o" => prov_o = true,
            "--prov-out" => {
                prov_out = Some(PathBuf::from(value_after(args, &mut index, "--prov-out")?))
            }
            "--prov-only" => prov_only = true,
            "--prov-joined" => prov_joined = true,
            "--prov-joined-out" => {
                prov_joined_out = Some(PathBuf::from(value_after(
                    args,
                    &mut index,
                    "--prov-joined-out",
                )?))
            }
            "--version" | "-V" => return Ok(CliAction::Version),
            "--help" | "-h" => return Ok(CliAction::Help),
            unknown if unknown.starts_with('-') => return Err(format!("unknown option {unknown}")),
            positional => return Err(format!("unexpected positional argument {positional}")),
        }
        index += 1;
    }

    let missing = [
        ("--samples-dir", samples_dir.is_none()),
        ("--intents-dir", intents_dir.is_none()),
        ("--requirement", requirement.is_none()),
    ]
    .into_iter()
    .filter_map(|(flag, missing)| missing.then_some(flag))
    .collect::<Vec<_>>();
    if !missing.is_empty() {
        return Err(format!("missing required option {}", missing.join(", ")));
    }
    let requirement = requirement.expect("required option was checked");
    if requirement.is_empty() {
        return Err("--requirement must not be empty".to_string());
    }
    if snapshot_id.is_empty() {
        return Err("--snapshot-id must not be empty".to_string());
    }

    Ok(CliAction::Run(Box::new(CliArgs {
        samples_dir: samples_dir.expect("required option was checked"),
        intents_dir: intents_dir.expect("required option was checked"),
        requirement,
        ontology,
        priora_bundle,
        snapshot_id,
        generated_at,
        prov_o,
        prov_out,
        prov_only,
        prov_joined,
        prov_joined_out,
    })))
}

fn canonical_directory(path: &Path, flag: &str) -> Result<PathBuf, String> {
    if !path.is_dir() {
        return Err(format!(
            "{flag} directory {} does not exist",
            path.display()
        ));
    }
    fs::canonicalize(path).map_err(|error| {
        format!(
            "cannot resolve {flag} directory {}: {error}",
            path.display()
        )
    })
}

fn mapping_data_paths(mapping: &engraphia::Mapping) -> Vec<&str> {
    let mut paths = BTreeSet::new();
    paths.insert(mapping.files.step.as_str());
    paths.insert(mapping.files.reqif.as_str());
    if let Some(path) = mapping.files.calculix_input.as_deref() {
        paths.insert(path);
    }
    if let Some(path) = mapping.files.calculix_result_dat.as_deref() {
        paths.insert(path);
    }
    if let Some(path) = mapping.files.calculix_result_frd.as_deref() {
        paths.insert(path);
    }
    if let Some(qif) = mapping.files.qif.as_deref() {
        paths.insert(qif);
    }
    for analysis in &mapping.analyses {
        paths.insert(analysis.input_file.as_str());
        paths.insert(analysis.metric_source_file.as_str());
        for result_file in &analysis.result_files {
            paths.insert(result_file.as_str());
        }
    }
    paths.into_iter().collect()
}

fn existing_count(base_dir: &Path, relative_paths: &[&str]) -> usize {
    relative_paths
        .iter()
        .filter(|relative_path| base_dir.join(relative_path).is_file())
        .count()
}

fn resolve_mapping_location(samples_dir: &Path) -> Result<(PathBuf, String), String> {
    let mapping_file = samples_dir.join("mapping.json");
    if !mapping_file.is_file() {
        return Err(format!(
            "samples directory {} does not contain mapping.json",
            samples_dir.display()
        ));
    }
    let mapping = read_mapping(&mapping_file)?;
    let relative_paths = mapping_data_paths(&mapping);
    let inside_count = existing_count(samples_dir, &relative_paths);
    let parent = samples_dir.parent().unwrap_or_else(|| Path::new("/"));
    let parent_count = existing_count(parent, &relative_paths);
    if parent_count == 0 && inside_count == 0 {
        return Err(format!(
            "cannot locate sample files referenced by {}",
            mapping_file.display()
        ));
    }
    let base_dir = if parent_count > inside_count {
        parent.to_path_buf()
    } else {
        samples_dir.to_path_buf()
    };
    let mapping_path = mapping_file
        .strip_prefix(&base_dir)
        .map_err(|error| format!("cannot resolve mapping.json below the sample base: {error}"))?
        .to_str()
        .ok_or_else(|| "mapping.json path is not valid UTF-8".to_string())?
        .to_string();
    Ok((base_dir, mapping_path))
}

fn default_ontology_path() -> PathBuf {
    let cwd_relative = PathBuf::from(ENGINEERING_ONTOLOGY_PATH);
    if cwd_relative.is_file() {
        cwd_relative
    } else {
        engineering_ontology_path()
    }
}

fn execute(args: CliArgs) -> Result<(), String> {
    let samples_dir = canonical_directory(&args.samples_dir, "--samples-dir")?;
    let intents_dir = canonical_directory(&args.intents_dir, "--intents-dir")?;
    let ontology_path = args.ontology.unwrap_or_else(default_ontology_path);
    let ontology = load_engineering_ontology_from_path(&ontology_path)?;
    let (base_dir, mapping_path) = resolve_mapping_location(&samples_dir)?;
    let priora_bundle_dir = args
        .priora_bundle
        .as_deref()
        .map(|dir| canonical_directory(dir, "--priora-bundle"))
        .transpose()?;
    let graph = build_engineering_graph_with_priora_bundle(
        &base_dir,
        &mapping_path,
        priora_bundle_dir.as_deref(),
    )?;
    let database = load_graph_into_relate(&graph, &ontology)?;
    let joined_needed = args.prov_joined || args.prov_joined_out.is_some();
    let (answer, traces) = if joined_needed {
        let (answer, traces) = answer_requirement_question_with_query_traces(
            &database,
            &ontology,
            &intents_dir,
            &args.requirement,
        )?;
        (answer, Some(traces))
    } else {
        let answer = answer_requirement_question_with_intents_dir(
            &database,
            &ontology,
            &intents_dir,
            &args.requirement,
        )?;
        (answer, None)
    };

    let mut answer_json = serde_json::to_string_pretty(&answer)
        .map_err(|error| format!("cannot serialize requirement answer: {error}"))?;
    answer_json.push('\n');

    let provenance_options = ProvenanceOptions {
        snapshot_id: &args.snapshot_id,
        generated_at: args.generated_at.as_deref(),
    };
    let provenance_needed = args.prov_o || args.prov_out.is_some() || args.prov_only;
    let provenance =
        provenance_needed.then(|| emit_answer_provenance(&answer, &provenance_options));
    if let (Some(path), Some(turtle)) = (&args.prov_out, &provenance) {
        fs::write(path, turtle)
            .map_err(|error| format!("cannot write PROV-O Turtle {}: {error}", path.display()))?;
    }

    let joined = if joined_needed {
        Some(emit_joined_provenance(
            &answer,
            traces
                .as_deref()
                .expect("joined output requires query traces"),
            &ontology,
            &provenance_options,
        )?)
    } else {
        None
    };
    if let (Some(path), Some(turtle)) = (&args.prov_joined_out, &joined) {
        fs::write(path, turtle).map_err(|error| {
            format!(
                "cannot write joined PROV-O Turtle {}: {error}",
                path.display()
            )
        })?;
    }

    if args.prov_joined {
        print!(
            "{}",
            joined.expect("--prov-joined requests joined provenance")
        );
    } else if args.prov_only {
        print!("{}", provenance.expect("prov-only requests provenance"));
    } else if args.prov_o && args.prov_out.is_none() {
        print!(
            "{answer_json}\n# --- PROV-O ---\n{}",
            provenance.expect("--prov-o requests provenance")
        );
    } else {
        print!("{answer_json}");
    }
    Ok(())
}

pub fn run(args: &[String]) -> Result<i32, String> {
    match parse_args(args)? {
        CliAction::Help => {
            print!("{USAGE}");
            Ok(0)
        }
        CliAction::Version => {
            println!("engraphia {}", env!("CARGO_PKG_VERSION"));
            Ok(0)
        }
        CliAction::Run(args) => {
            execute(*args)?;
            Ok(0)
        }
    }
}
