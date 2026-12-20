# engraphia

engraphia answers "which parts and analyses relate to this requirement?" across a STEP AP242 product structure, a ReqIF requirements file and one CalculiX analysis result, and keeps the source file and the identifier inside that file for every returned item.

## Install

From the Homebrew tap (prebuilt `macos-arm64`, `linux-x86_64`, and `linux-arm64` binaries):

```bash
brew install edgesentry/tap/engraphia
```

With the shell installer (detects macOS arm64, Linux x86_64, and Linux arm64; verifies the `.sha256` sidecar before extracting):

```bash
curl -fsSL https://raw.githubusercontent.com/edgesentry/engraphia/main/install.sh | sh
```

From crates.io:

```bash
cargo install engraphia --locked
```

From GitHub Releases (prebuilt `macos-arm64`, `linux-x86_64`, and `linux-arm64` archives with `.sha256` sidecars):

```bash
# Example for v0.1.0 on linux-x86_64 (replace with macos-arm64 or linux-arm64 for other platforms)
curl -fsSLO https://github.com/edgesentry/engraphia/releases/download/v0.1.0/engraphia-0.1.0-linux-x86_64.tar.gz
curl -fsSLO https://github.com/edgesentry/engraphia/releases/download/v0.1.0/engraphia-0.1.0-linux-x86_64.tar.gz.sha256
sha256sum -c engraphia-0.1.0-linux-x86_64.tar.gz.sha256
tar -xzf engraphia-0.1.0-linux-x86_64.tar.gz
```

## Samples

All sample files are under `samples/`. `samples/manifest.json` records, for every sample file, its `source` (`self-made` or `self-generated`), its `license` (Apache-2.0, the repository license) and its SHA-256. The generated CalculiX outputs also record the CalculiX version.

| File | Format | Source |
| --- | --- | --- |
| `samples/step/bracket_assembly.step` | STEP AP242, hand-written | self-made |
| `samples/reqif/bracket_requirements.reqif` | ReqIF 1.0, hand-written | self-made |
| `samples/calculix/plate.inp` | CalculiX input deck, hand-written | self-made |
| `samples/calculix/plate.dat` | CalculiX printed results | self-generated (CalculiX 2.24) |
| `samples/calculix/plate.frd` | CalculiX results | self-generated (CalculiX 2.24) |
| `samples/qif/bracket_inspection.qif` | QIF (ISO 23952:2020) minimal Plans/Results subset, hand-written | self-made |
| `samples/mapping.json` | join identifiers | self-made |

### Join identifiers

`samples/mapping.json` names the identifiers that join the three formats and states which requirement applies to which part and which analysis verifies which requirement.

| Requirement (ReqIF `SPEC-OBJECT` `IDENTIFIER`) | Threshold (`MaxDisplacementMm`) | Applies to part (STEP `PRODUCT` id, `PRODUCT` entity) | Verified by analysis (case id) | Expected verdict |
| --- | --- | --- | --- | --- |
| `ENG-REQ-001` | 0.20 mm | `ENG-PLATE`, `#20` | `ENG-CCX-PLATE-STATIC-001` | pass |
| `ENG-REQ-002` | 0.10 mm | `ENG-PLATE`, `#20` | `ENG-CCX-PLATE-STATIC-001` | fail |
| `ENG-REQ-003` | none | `ENG-RIB`, `#30` | none | not evaluated |

The parent assembly is `ENG-BRACKET-ASSY` (`PRODUCT` entity `#10`). The plate and the rib are linked to it by `NEXT_ASSEMBLY_USAGE_OCCURRENCE` `#40` and `#41`.

The analysis metric is the maximum displacement magnitude over the `TIP` nodes printed in `samples/calculix/plate.dat`. The printed tip displacements are vx = -/+5.260949E-03, vy = -/+6.753911E-06 and vz = -1.404739E-01 mm, so the maximum magnitude is 0.14057238068413694 mm. It is below 0.20 mm (`ENG-REQ-001` passes) and above 0.10 mm (`ENG-REQ-002` fails).

The analysis case id `ENG-CCX-PLATE-STATIC-001` appears in the `*HEADING` of `plate.inp` and in the `1U` header line of `plate.frd`.

### CalculiX generation record

The committed `.dat` and `.frd` files were produced by running CalculiX outside CI. CI never runs CalculiX.

- Solver: CalculiX CrunchiX (ccx), `ccx -v` prints `This is Version 2.24`. Built from the official `ccx_2.24` source tarball with SPOOLES 2.2, LAPACK/BLAS 3.12.1 and ARPACK 3.9.1 on Debian 13 x86_64 (SPOOLES solver).
- Command: `ccx plate`, run in a directory that contains `plate.inp` (same as `bash scripts/generate_calculix_samples.sh`).
- Input conditions (`samples/calculix/plate.inp`): cantilever plate 100 x 10 x 5 mm, 4 `C3D8` elements, 20 nodes, units mm, N, MPa; material `STEEL`, linear elastic, E = 210000 MPa, nu = 0.3; `NSET FIXED` (nodes 1, 6, 11, 16) fixed in directions 1-3; `NSET TIP` (nodes 5, 10, 15, 20) loaded with `*CLOAD TIP, 3, -25.` (-100 N total in -z); one `*STATIC` step.
- Outputs: `*NODE PRINT, NSET=TIP` displacements and `*EL PRINT, ELSET=PLATE` stresses in `.dat`; `*NODE FILE` and `*EL FILE` in `.frd`.
- The `.frd` header stores the run date and time, so regenerating it changes its SHA-256 even when the numbers are the same. The `.dat` file regenerates byte-identically.

The same record is in `samples/manifest.json` (`calculix_generation`) and in the comments of `scripts/generate_calculix_samples.sh`.

## Ontology and embedded Relate graph

`ontology/engineering.linkml.yaml` defines the engineering classes (`Assembly`, `Part`, `PartAttribute`, `Requirement`, `Analysis`, `BoundaryCondition`) and relationships (`has_part`, `has_attribute`, `applies_to`, `analyzes`, `verifies`, `has_boundary_condition`). The schema loads through Ontographia's LinkML adapter (`ontographia-adapters`).

- Links stated by input files (`has_part`, `has_attribute`, `has_boundary_condition`) keep the input file's name, internal identifier, and SHA-256.
- Links not stated by any input file (`applies_to`, `analyzes`, `verifies`) come only from `samples/mapping.json` and keep `samples/mapping.json`, a deterministic entry identifier, and its SHA-256.
- Missing links are left unlinked and reported in `UnlinkedReport`, never guessed.
- Mapped records load into an in-memory embedded Relate database (`relate = 1.5.0`) with `source_file`, `source_identifier`, and `source_sha256` on every node and edge. Exporting and serializing the graph is deterministic and byte-identical across rebuilds.

## Standards scope boundaries

- **QIF (`ISO 23952:2020`) minimal subset**: `src/qif.rs` / `src/parse_qif.rs` parse only `<QIFDocument>`, `<QPId>` (UUID), `<Characteristics>` (`NominalValue`, `UnitName`, optional `LowerTolerance` / `UpperTolerance`), `<Plan>`, and `<Results>` using the `quick-xml` crate already locked in `Cargo.lock`.
- **UCUM (`v2.3`) minimal unit normalization**: `src/units.rs` handles length (`m`, `mm`, `um`), force (`N`, `kN`), and stress (`Pa`, `kPa`, `MPa`, `GPa`) with case-sensitive parsing and explicit comparison operators (`<=`, `<`, `>=`, `>`, `==`, `range`). Unknown codes and cross-dimension mismatches fail explicitly.
- **ReqIF v1.2 alignment (note only)**: Requirements are currently parsed from ReqIF 1.0/1.x `SPEC-OBJECT` records via `reqrs` using `ReqIF.Text` and explicit unit/operator metadata in `samples/mapping.json`. Full ReqIF v1.2 schema profile enforcement is not implemented here.
- **SysML v2 (JSON-LD / REST API) boundary (note only)**: Live REST API clients are intentionally kept outside the `engraphia` core to preserve offline determinism. Future SysML v2 integration should ingest offline-recorded JSON-LD files via a separate adapter mapped onto the LinkML `Requirement` / `verifies` classes.
- **Out of scope**: Full QIF 3.0 coverage, OpenUSD/glTF/JT geometry payloads, OPC UA/MTConnect streams, IOF Core ontology bodies, FMEA, commercial ECLASS dictionary bodies, and ODRL policies.

## Tests

```
cargo fetch --locked
cargo test --locked --offline
```

The tests read only committed files and make no network calls.
