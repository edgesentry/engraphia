#!/usr/bin/env python3
import argparse
import re
import sys
from pathlib import Path

FORMULA_DESC = "Offline integrity and provenance checks across engineering samples"

FORMULA_TEMPLATE = """class Engraphia < Formula
  desc "DESC_PLACEHOLDER"
  homepage "https://github.com/edgesentry/engraphia"
  license "Apache-2.0"

  on_macos do
    on_arm do
      url "MACOS_URL_PLACEHOLDER"
      sha256 "MACOS_SHA_PLACEHOLDER"
    end
  end

  on_linux do
    on_intel do
      url "LINUX_URL_PLACEHOLDER"
      sha256 "LINUX_SHA_PLACEHOLDER"
    end
    on_arm do
      url "LINUX_ARM64_URL_PLACEHOLDER"
      sha256 "LINUX_ARM64_SHA_PLACEHOLDER"
    end
  end

  def install
    bin.install "engraphia"
  end

  test do
    assert_match "engraphia #{version}", shell_output("#{bin}/engraphia --version")
    help = shell_output("#{bin}/engraphia --help")
    assert_match "--samples-dir", help
  end
end
"""

README_ROW = (
    "| [`engraphia`](Formula/engraphia.rb) | "
    f"{FORMULA_DESC} "
    "([engraphia](https://github.com/edgesentry/engraphia)) |\n"
)

SHA256_RE = re.compile(r"^[0-9a-fA-F]{64}$")
VERSION_RE = re.compile(r"^[0-9]+\.[0-9]+\.[0-9]+(?:[.-][0-9A-Za-z.-]+)?$")


def die(message: str) -> None:
    sys.exit(f"error: {message}")


def require_sha256(value: str, label: str) -> str:
    if not SHA256_RE.fullmatch(value):
        die(f"{label} must be a 64-character hex sha256, got {value!r}")
    return value


def require_url(value: str, label: str) -> str:
    if not value.startswith("https://"):
        die(f"{label} must be an https URL, got {value!r}")
    return value


def render_formula(
    *,
    macos_url: str,
    macos_sha256: str,
    linux_url: str,
    linux_sha256: str,
    linux_arm64_url: str,
    linux_arm64_sha256: str,
) -> str:
    if len(FORMULA_DESC) > 80:
        die(f"formula desc must be at most 80 characters, got {len(FORMULA_DESC)}")
    replacements = {
        "DESC_PLACEHOLDER": FORMULA_DESC,
        "MACOS_URL_PLACEHOLDER": macos_url,
        "MACOS_SHA_PLACEHOLDER": macos_sha256,
        "LINUX_URL_PLACEHOLDER": linux_url,
        "LINUX_SHA_PLACEHOLDER": linux_sha256,
        "LINUX_ARM64_URL_PLACEHOLDER": linux_arm64_url,
        "LINUX_ARM64_SHA_PLACEHOLDER": linux_arm64_sha256,
    }
    text = FORMULA_TEMPLATE
    for placeholder, value in replacements.items():
        count = text.count(placeholder)
        if count != 1:
            die(f"expected exactly one {placeholder} in the formula template, found {count}")
        text = text.replace(placeholder, value)
    if "PLACEHOLDER" in text:
        die("unreplaced placeholder left in the formula")
    if re.search(r'depends_on\s+"rust"', text):
        die("rendered formula must not depend on rust")
    return text


def plan_readme_row(path: Path) -> tuple[str, str]:
    """Return (status, new_text) without writing."""
    if not path.is_file():
        die(f"README not found: {path}")
    text = path.read_text(encoding="utf-8")
    if re.search(r"\[`engraphia`\]|\(Formula/engraphia\.rb\)", text):
        return "unchanged", text
    matches = list(re.finditer(r"(^\| \[`priora`\].*\n)", text, flags=re.M))
    if len(matches) != 1:
        die(f"expected exactly one priora table row in {path}, found {len(matches)}")
    match = matches[0]
    return "inserted", text[: match.end()] + README_ROW + text[match.end() :]


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description=(
            "Write a binary Homebrew formula for engraphia and ensure the tap README "
            "has one engraphia table row after priora."
        )
    )
    parser.add_argument("--formula", required=True, type=Path, help="Path to Formula/engraphia.rb")
    parser.add_argument("--readme", required=True, type=Path, help="Path to the tap README.md")
    parser.add_argument("--version", required=True, help="Package version without a v prefix")
    parser.add_argument("--macos-url", required=True, help="macOS Apple Silicon archive URL")
    parser.add_argument("--macos-sha256", required=True, help="sha256 of the macOS archive")
    parser.add_argument("--linux-url", required=True, help="Linux x86_64 archive URL")
    parser.add_argument("--linux-sha256", required=True, help="sha256 of the Linux x86_64 archive")
    parser.add_argument("--linux-arm64-url", required=True, help="Linux arm64 archive URL")
    parser.add_argument(
        "--linux-arm64-sha256", required=True, help="sha256 of the Linux arm64 archive"
    )
    args = parser.parse_args(argv)

    version = args.version
    if version.startswith("v"):
        die(f"version must not start with v (got {version}); pass 0.1.0, not v0.1.0")
    if not VERSION_RE.fullmatch(version):
        die(f"invalid version: {version}")

    macos_url = require_url(args.macos_url, "macos url")
    linux_url = require_url(args.linux_url, "linux url")
    linux_arm64_url = require_url(args.linux_arm64_url, "linux arm64 url")
    macos_sha = require_sha256(args.macos_sha256, "macos sha256")
    linux_sha = require_sha256(args.linux_sha256, "linux sha256")
    linux_arm64_sha = require_sha256(args.linux_arm64_sha256, "linux arm64 sha256")
    if len({macos_sha, linux_sha, linux_arm64_sha}) != 3:
        die("macos, linux, and linux-arm64 sha256 values must differ")

    readme_status, readme_text = plan_readme_row(args.readme)
    formula = render_formula(
        macos_url=macos_url,
        macos_sha256=macos_sha,
        linux_url=linux_url,
        linux_sha256=linux_sha,
        linux_arm64_url=linux_arm64_url,
        linux_arm64_sha256=linux_arm64_sha,
    )
    args.formula.parent.mkdir(parents=True, exist_ok=True)
    args.formula.write_text(formula, encoding="utf-8")
    args.readme.write_text(readme_text, encoding="utf-8")
    print(f"wrote {args.formula}")
    print(f"readme {readme_status}")
    print(f"version {version}")
    print(f"macos {macos_url} sha256 {macos_sha}")
    print(f"linux-x86_64 {linux_url} sha256 {linux_sha}")
    print(f"linux-arm64 {linux_arm64_url} sha256 {linux_arm64_sha}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
