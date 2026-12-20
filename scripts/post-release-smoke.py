#!/usr/bin/env python3
"""Post-release offline smoke checks for engraphia release archives and binaries."""

from __future__ import annotations

import argparse
import hashlib
import os
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
from pathlib import Path

SHA256_RE = re.compile(r"^[0-9a-fA-F]{64}$")
STRIPPED_ENV_VARS = (
    "HTTP_PROXY",
    "http_proxy",
    "HTTPS_PROXY",
    "https_proxy",
    "ALL_PROXY",
    "all_proxy",
)


class SmokeError(RuntimeError):
    """Raised when a smoke check fails."""


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(65536), b""):
            digest.update(chunk)
    return digest.hexdigest()


def parse_sha256_sidecar(sidecar_path: Path) -> str:
    text = sidecar_path.read_text(encoding="utf-8").strip()
    if not text:
        raise SmokeError(f"empty sha256 sidecar: {sidecar_path}")
    token = text.split()[0]
    if not SHA256_RE.fullmatch(token):
        raise SmokeError(f"invalid sha256 in {sidecar_path}: {token!r}")
    return token.lower()


def verify_archive_sha256(archive_path: Path, sidecar_path: Path) -> str:
    expected = parse_sha256_sidecar(sidecar_path)
    actual = sha256_file(archive_path).lower()
    if actual != expected:
        raise SmokeError(
            f"sha256 mismatch for {archive_path.name}: expected {expected}, got {actual}"
        )
    return actual


def extract_engraphia_from_archive(archive_path: Path, dest_dir: Path) -> Path:
    dest_dir.mkdir(parents=True, exist_ok=True)
    with tarfile.open(archive_path, "r:gz") as tar:
        candidates = []
        for member in tar.getmembers():
            if not member.isfile():
                continue
            member_path = Path(member.name)
            if member_path.is_absolute() or ".." in member_path.parts:
                raise SmokeError(f"unsafe archive member path: {member.name}")
            if member_path.name == "engraphia":
                candidates.append(member)
        if len(candidates) != 1:
            raise SmokeError(
                f"expected exactly one engraphia binary in {archive_path}, found {len(candidates)}"
            )
        target = dest_dir / "engraphia"
        extracted = tar.extractfile(candidates[0])
        if extracted is None:
            raise SmokeError(f"failed to extract engraphia from {archive_path}")
        with extracted, target.open("wb") as out:
            shutil.copyfileobj(extracted, out)
    target.chmod(0o755)
    return target


def clean_env() -> dict[str, str]:
    env = os.environ.copy()
    for key in STRIPPED_ENV_VARS:
        env.pop(key, None)
    return env


def run_engraphia(
    bin_path: Path,
    args: list[str],
    *,
    cwd: Path | None = None,
    expect_code: int = 0,
) -> subprocess.CompletedProcess[bytes]:
    proc = subprocess.run(
        [str(bin_path), *args],
        cwd=str(cwd) if cwd is not None else None,
        env=clean_env(),
        capture_output=True,
        check=False,
    )
    if proc.returncode != expect_code:
        stdout_text = proc.stdout.decode("utf-8", errors="replace")
        stderr_text = proc.stderr.decode("utf-8", errors="replace")
        raise SmokeError(
            f"engraphia {' '.join(args)} exited {proc.returncode} (expected {expect_code})\n"
            f"stdout:\n{stdout_text}\nstderr:\n{stderr_text}"
        )
    if expect_code == 0 and proc.stderr:
        stderr_text = proc.stderr.decode("utf-8", errors="replace")
        raise SmokeError(
            f"engraphia {' '.join(args)} wrote unexpected stderr:\n{stderr_text}"
        )
    return proc


def check_version(bin_path: Path, tag: str | None) -> None:
    proc = run_engraphia(bin_path, ["--version"])
    line = proc.stdout.decode("utf-8", errors="replace").strip()
    if tag is not None:
        expected_version = tag.removeprefix("v")
        expected = f"engraphia {expected_version}"
        if line != expected:
            raise SmokeError(f"version mismatch: expected {expected!r}, got {line!r}")
    elif not line.startswith("engraphia "):
        raise SmokeError(f"unexpected --version output: {line!r}")


def check_requirements(bin_path: Path, fixtures_dir: Path) -> None:
    cases = (
        ("ENG-REQ-001", "tests/expected/eng_req_001.json"),
        ("ENG-REQ-002", "tests/expected/eng_req_002.json"),
        ("ENG-REQ-003", "tests/expected/eng_req_003.json"),
    )
    for req_id, expected_rel in cases:
        expected_path = fixtures_dir / expected_rel
        expected = expected_path.read_bytes()
        proc = run_engraphia(
            bin_path,
            [
                "--samples-dir",
                "samples",
                "--intents-dir",
                "intents",
                "--ontology",
                "ontology/engineering.linkml.yaml",
                "--requirement",
                req_id,
            ],
            cwd=fixtures_dir,
        )
        if proc.stdout != expected:
            raise SmokeError(
                f"engraphia output for {req_id} did not match {expected_path}"
            )


def check_joined_provenance(bin_path: Path, fixtures_dir: Path) -> None:
    proc = run_engraphia(
        bin_path,
        [
            "--samples-dir",
            "samples",
            "--intents-dir",
            "intents",
            "--ontology",
            "ontology/engineering.linkml.yaml",
            "--requirement",
            "ENG-REQ-001",
            "--prov-joined",
        ],
        cwd=fixtures_dir,
    )
    text = proc.stdout.decode("utf-8", errors="replace")
    if "@prefix prov:" not in text or "#answer" not in text:
        raise SmokeError("joined PROV-O output missing expected Turtle markers")


def resolve_bin_path(raw_bin: str) -> Path:
    if os.sep in raw_bin or (os.altsep and os.altsep in raw_bin):
        resolved = Path(raw_bin).resolve()
    else:
        found = shutil.which(raw_bin)
        if found is None:
            raise SmokeError(f"--bin command not found on PATH: {raw_bin!r}")
        resolved = Path(found).resolve()

    if not resolved.exists():
        raise SmokeError(f"--bin path does not exist: {resolved}")
    if not resolved.is_file():
        raise SmokeError(f"--bin path is not a file: {resolved}")
    if not os.access(resolved, os.X_OK):
        raise SmokeError(f"--bin path is not executable: {resolved}")
    return resolved


def run_smoke(args: argparse.Namespace) -> None:
    for attr in ("fixtures_dir", "archive", "sha256"):
        val = getattr(args, attr, None)
        if val is not None:
            setattr(args, attr, val.resolve())

    if args.bin is None and args.archive is None:
        raise SmokeError("either --bin or --archive is required")
    if args.bin is not None and args.archive is not None:
        raise SmokeError("--bin and --archive are mutually exclusive")
    if args.bin is not None:
        args.bin = resolve_bin_path(args.bin)
    if args.archive is not None and args.sha256 is None:
        raise SmokeError("--archive requires --sha256")
    if args.fixtures_dir is None:
        raise SmokeError("--fixtures-dir is required")

    with tempfile.TemporaryDirectory(prefix="engraphia-smoke-") as tmp_str:
        work_dir = Path(tmp_str)
        if args.archive is not None:
            verify_archive_sha256(args.archive, args.sha256)
            bin_path = extract_engraphia_from_archive(args.archive, work_dir / "bin")
        else:
            bin_path = args.bin

        check_version(bin_path, args.tag)
        check_requirements(bin_path, args.fixtures_dir)
        check_joined_provenance(bin_path, args.fixtures_dir)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Run post-release offline smoke checks for engraphia."
    )
    parser.add_argument("--tag", help="Release tag (for example v0.1.0)")
    parser.add_argument("--archive", type=Path, help="Release .tar.gz archive")
    parser.add_argument("--sha256", type=Path, help="Release .tar.gz.sha256 sidecar")
    parser.add_argument(
        "--bin", help="Pre-installed engraphia binary path or command name"
    )
    parser.add_argument(
        "--fixtures-dir",
        type=Path,
        help="Repository checkout at the release tag for fixtures and expected outputs",
    )
    args = parser.parse_args(argv)
    try:
        run_smoke(args)
    except SmokeError as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 1
    print("post-release smoke checks passed")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
