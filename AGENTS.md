# AGENTS.md

Instructions and conventions for coding agents working in `edgesentry/engraphia`.

## Repository overview

`engraphia` is a Rust library and CLI for offline engineering traceability, deterministic requirement verdict evaluation, and W3C PROV-O provenance emission across STEP AP242, ReqIF, CalculiX, QIF, and Priora snapshot samples using Ontographia LinkML/Intent queries and an embedded Relate graph. See [README.md](README.md) for sample details, join identifiers, and standards scope boundaries.

### Key directories

- `src/`: Rust library and CLI (`engraphia`), including format parsers, UCUM unit normalization, Relate graph store, Ontographia Intent queries, Priora snapshot loading, PROV-O emission, and the evaluation runner.
- `tests/`: Integration tests and expected outputs (`tests/expected/`).
- `samples/`: Committed offline engineering fixtures (`step/`, `reqif/`, `calculix/`, `qif/`, `priora/`, `public/nist_ctc_01/`), `mapping.json`, and `manifest.json`.
- `ontology/`: LinkML engineering schema ([`ontology/engineering.linkml.yaml`](ontology/engineering.linkml.yaml)).
- `intents/`: Ontographia Intent JSON templates for requirement, part, analysis, and Priora queries.
- `eval/`: Deterministic design-review evaluation suite ([`eval/questions.json`](eval/questions.json)).

## Local verification commands

Run all commands from the repository root before pushing. They match [`.github/workflows/ci.yml`](.github/workflows/ci.yml):

```bash
cargo fetch --locked
cargo build --locked --offline
cargo test --locked --offline
cargo fmt --check
cargo clippy --locked --offline --all-targets -- -D warnings
```

All tests must remain offline and deterministic, reading only committed files with no network calls or external solver invocations.

## Contribution guardrails

- Keep changes minimal and strictly scoped to the task.
- Do not modify `.github/workflows/` without explicit human approval.
- Never push directly to `main`, merge pull requests, close issues/PRs, or edit repository settings/secrets.
- Always open **Draft PRs** (`gh pr create --draft`) from a feature branch branched off `main`, and include the verification commands and exact results in the PR body.
