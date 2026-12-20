#!/usr/bin/env bash
# Regenerate the CalculiX sample results for engraphia (issue #2).
# This script is run by hand outside CI. CI never runs CalculiX; it only reads
# the committed outputs samples/calculix/plate.dat and samples/calculix/plate.frd.
#
# Solver
#   CalculiX CrunchiX (ccx) Version 2.24, built from source on Debian 13 x86_64
#   with SPOOLES 2.2, LAPACK/BLAS 3.12.1 and ARPACK 3.9.1 (SPOOLES solver).
#   Check: ccx -v   prints "This is Version 2.24".
#
# Command (from the repository root)
#   bash scripts/generate_calculix_samples.sh
#   which copies samples/calculix/plate.inp to a temporary directory and runs
#     ccx plate
#   there, then copies plate.dat and plate.frd back to samples/calculix/.
#
# Input conditions (samples/calculix/plate.inp, analysis case ENG-CCX-PLATE-STATIC-001)
#   Cantilever plate 100 x 10 x 5 mm, 4 C3D8 elements, 20 nodes; units mm, N, MPa.
#   Material STEEL, linear elastic, E = 210000 MPa, nu = 0.3.
#   NSET FIXED (nodes 1, 6, 11, 16) fixed in directions 1-3.
#   NSET TIP (nodes 5, 10, 15, 20) loaded with *CLOAD TIP, 3, -25.0 (-100 N total, -z).
#   *STATIC step; *NODE PRINT NSET=TIP U, *EL PRINT ELSET=PLATE S (.dat);
#   *NODE FILE U, *EL FILE S (.frd).
#
# Expected result
#   TIP displacements in plate.dat: vx = -/+5.260949E-03, vy = -/+6.753911E-06,
#   vz = -1.404739E-01 mm, so the maximum displacement magnitude is
#   0.14057238068413694 mm.
#
# Note: the .frd header stores the run date and time, so a regenerated .frd has a
# different SHA-256. After regenerating, update the sha256 values in
# samples/manifest.json.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
CCX="${CCX:-ccx}"

if ! command -v "$CCX" >/dev/null 2>&1; then
  echo "ccx not found: set CCX to the CalculiX executable" >&2
  exit 1
fi

"$CCX" -v 2>&1 || true

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
cp "$ROOT/samples/calculix/plate.inp" "$WORK/plate.inp"
(cd "$WORK" && "$CCX" plate)
cp "$WORK/plate.dat" "$WORK/plate.frd" "$ROOT/samples/calculix/"
sha256sum "$ROOT/samples/calculix/plate.dat" "$ROOT/samples/calculix/plate.frd"
