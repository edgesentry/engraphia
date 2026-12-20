# AGENTS.md

Guide for automated and interactive coding agents working in `edgesentry/engraphia`.
See [README.md](README.md) for sample datasets, join identifiers, and standards scope boundaries.

## Repository overview

`engraphia` performs offline integrity, provenance (W3C PROV-O), and identifier checks across joined engineering artifacts (STEP AP242, ReqIF, CalculiX, QIF, and Priora snapshots). Records map through a LinkML schema into an embedded Relate graph and are queried deterministically via Ontographia Intent JSON templates.

### Key directories

| Path | Purpose |
| --- | --- |
| `src/` | Rust library and CLI (`engraphia`): format parsers, UCUM unit normalization, manifest/mapping validation, LinkML/Relate graph construction, verdict evaluation, Intent query execution, PROV-O emission, and eval harness. |
| `tests/` | Offline integration tests (`tests/*.rs`) and golden expected outputs (`tests/expected/`). Tests read only committed files and make no network calls. |
| `samples/` | Committed engineering fixtures (`step/`, `reqif/`, `calculix/`, `qif/`, `priora/`, `public/nist_ctc_01/`), `mapping.json`, and `manifest.json` (with SHA-256 digests). CalculiX outputs are pre-generated; CI never runs CalculiX. |
| `ontology/` | LinkML engineering schema (`engineering.linkml.yaml`) loaded via `ontographia-adapters`. |
| `intents/` | Deterministic Intent JSON templates (`requirement_by_id.json`, `parts_for_requirement.json`, `analyses_verifying_requirement.json`, `priora_for_requirement.json`). |
| `eval/` | Ground-truth 20-question design-review benchmark (`questions.json`). |
| `scripts/` | Offline helper scripts (e.g., `generate_calculix_samples.sh` for regenerating CalculiX samples outside CI). |
| `.github/workflows/` | GitHub Actions CI (`ci.yml`). Protected; do not edit without explicit human approval. |

## Local verification

Run all checks matching [`.github/workflows/ci.yml`](.github/workflows/ci.yml) before pushing:

```bash
cargo fetch --locked
cargo build --locked --offline
cargo test --locked --offline
cargo fmt --check
cargo clippy --locked --offline --all-targets -- -D warnings
```

All build, test, and lint checks run with `--locked --offline` after dependencies are fetched.

## Contribution guardrails

- **Keep changes minimal:** Limit edits strictly to what the issue or task requires.
- **Protect CI workflows:** Do not modify `.github/workflows/` without explicit human approval.
- **Branching and PRs:** Never push directly to `main`. Create a feature branch from `main` and open **Draft PRs only** (`gh pr create --draft`). Include the verification commands and exact results in the PR body.
- **No privileged actions:** Never merge a PR, mark a Draft PR ready for review, close or delete issues/PRs, edit labels, create releases, or change repository settings or secrets.
- **Preserve offline determinism:** Keep tests and core execution free of network calls, and avoid unintended changes to `Cargo.lock` or `samples/manifest.json`.
