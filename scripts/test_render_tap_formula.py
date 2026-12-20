#!/usr/bin/env python3
"""Smoke and unit tests for scripts/render-tap-formula.py."""

from __future__ import annotations

import importlib.util
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).with_name("render-tap-formula.py")
REPO_ROOT = SCRIPT.parent.parent


def load_script_module():
    spec = importlib.util.spec_from_file_location("render_tap_formula", SCRIPT)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


TAP_README = """# EdgeSentry Homebrew Tap

| Formula | Description |
|---------|-------------|
| [`eds`](Formula/eds.rb) | EdgeSentry audit / IFC inspection CLI ([edgesentry-rs](https://github.com/edgesentry/edgesentry-rs)) |
| [`ontographia`](Formula/ontographia.rb) | Ontology → Intent → Cypher 25 CLI ([ontographia](https://github.com/edgesentry/ontographia)). Command: `otg`. |
| [`priora`](Formula/priora.rb) | Collect public robotics metadata into Parquet and query it as a local graph ([priora](https://github.com/edgesentry/priora)) |

### Install

```bash
brew install eds
brew install ontographia
otg --version
```
"""

VERSION = "1.2.3"
MACOS_URL = (
    "https://github.com/edgesentry/engraphia/releases/download/v1.2.3/"
    "engraphia-1.2.3-macos-arm64.tar.gz"
)
LINUX_URL = (
    "https://github.com/edgesentry/engraphia/releases/download/v1.2.3/"
    "engraphia-1.2.3-linux-x86_64.tar.gz"
)
LINUX_ARM64_URL = (
    "https://github.com/edgesentry/engraphia/releases/download/v1.2.3/"
    "engraphia-1.2.3-linux-arm64.tar.gz"
)
MACOS_SHA = "a" * 64
LINUX_SHA = "b" * 64
LINUX_ARM64_SHA = "c" * 64


def run_render(
    formula: Path,
    readme: Path,
    *,
    version: str = VERSION,
    macos_url: str = MACOS_URL,
    macos_sha: str = MACOS_SHA,
    linux_url: str = LINUX_URL,
    linux_sha: str = LINUX_SHA,
    linux_arm64_url: str = LINUX_ARM64_URL,
    linux_arm64_sha: str = LINUX_ARM64_SHA,
) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [
            sys.executable,
            str(SCRIPT),
            "--formula",
            str(formula),
            "--readme",
            str(readme),
            "--version",
            version,
            "--macos-url",
            macos_url,
            "--macos-sha256",
            macos_sha,
            "--linux-url",
            linux_url,
            "--linux-sha256",
            linux_sha,
            "--linux-arm64-url",
            linux_arm64_url,
            "--linux-arm64-sha256",
            linux_arm64_sha,
        ],
        capture_output=True,
        text=True,
        check=False,
    )


class RenderTapFormulaTest(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.root = Path(self.tmp.name)
        self.formula = self.root / "Formula" / "engraphia.rb"
        self.readme = self.root / "README.md"
        self.readme.write_text(TAP_README, encoding="utf-8")

    def tearDown(self) -> None:
        self.tmp.cleanup()

    def test_renders_formula_and_inserts_only_engraphia_row(self) -> None:
        result = run_render(self.formula, self.readme)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("readme inserted", result.stdout)

        formula = self.formula.read_text(encoding="utf-8")
        self.assertTrue(formula.startswith("class Engraphia < Formula\n"))
        self.assertIn('  homepage "https://github.com/edgesentry/engraphia"\n', formula)
        self.assertIn('  license "Apache-2.0"\n', formula)
        self.assertIn('    bin.install "engraphia"\n', formula)
        self.assertIn('shell_output("#{bin}/engraphia --version")', formula)
        self.assertIn('shell_output("#{bin}/engraphia --help")', formula)
        self.assertIn('assert_match "--samples-dir", help', formula)
        self.assertIn(MACOS_URL, formula)
        self.assertIn(MACOS_SHA, formula)
        self.assertIn(LINUX_URL, formula)
        self.assertIn(LINUX_SHA, formula)
        self.assertIn(LINUX_ARM64_URL, formula)
        self.assertIn(LINUX_ARM64_SHA, formula)
        self.assertIn(
            f"""  on_linux do
    on_intel do
      url "{LINUX_URL}"
      sha256 "{LINUX_SHA}"
    end
    on_arm do
      url "{LINUX_ARM64_URL}"
      sha256 "{LINUX_ARM64_SHA}"
    end
  end
""",
            formula,
        )
        self.assertNotIn("depends_on \"rust\"", formula)
        self.assertNotIn("PLACEHOLDER", formula)

        desc_line = next(
            line for line in formula.splitlines() if line.strip().startswith("desc ")
        )
        desc = desc_line.strip().removeprefix('desc "').removesuffix('"')
        self.assertLessEqual(len(desc), 80)

        readme = self.readme.read_text(encoding="utf-8")
        lines = readme.splitlines()
        priora_index = lines.index(
            next(line for line in lines if line.startswith("| [`priora`]"))
        )
        self.assertTrue(lines[priora_index + 1].startswith("| [`engraphia`]"))
        self.assertEqual(readme.count("[`engraphia`]"), 1)
        self.assertEqual(readme.count("[`eds`]"), 1)
        self.assertEqual(readme.count("[`ontographia`]"), 1)
        self.assertEqual(readme.count("[`priora`]"), 1)

        restored = list(lines)
        restored.pop(priora_index + 1)
        self.assertEqual("\n".join(restored) + "\n", TAP_README)

    def test_rendering_is_deterministic_and_idempotent(self) -> None:
        first = run_render(self.formula, self.readme)
        self.assertEqual(first.returncode, 0, first.stderr)
        formula_bytes = self.formula.read_bytes()
        readme_bytes = self.readme.read_bytes()

        second = run_render(self.formula, self.readme)
        self.assertEqual(second.returncode, 0, second.stderr)
        self.assertIn("readme unchanged", second.stdout)
        self.assertEqual(self.formula.read_bytes(), formula_bytes)
        self.assertEqual(self.readme.read_bytes(), readme_bytes)

        module = load_script_module()
        rendered_direct = module.render_formula(
            macos_url=MACOS_URL,
            macos_sha256=MACOS_SHA,
            linux_url=LINUX_URL,
            linux_sha256=LINUX_SHA,
            linux_arm64_url=LINUX_ARM64_URL,
            linux_arm64_sha256=LINUX_ARM64_SHA,
        )
        self.assertEqual(rendered_direct.encode("utf-8"), formula_bytes)
        self.assertEqual(
            rendered_direct,
            module.render_formula(
                macos_url=MACOS_URL,
                macos_sha256=MACOS_SHA,
                linux_url=LINUX_URL,
                linux_sha256=LINUX_SHA,
                linux_arm64_url=LINUX_ARM64_URL,
                linux_arm64_sha256=LINUX_ARM64_SHA,
            ),
        )

    def test_rejects_invalid_inputs_without_writing(self) -> None:
        cases = [
            ({"version": "v1.2.3"}, "must not start with v"),
            ({"macos_sha": "not-a-sha"}, "64-character hex"),
            ({"linux_arm64_sha": "not-a-sha"}, "64-character hex"),
            ({"linux_sha": MACOS_SHA}, "must differ"),
            ({"linux_arm64_sha": MACOS_SHA}, "must differ"),
            ({"linux_arm64_sha": LINUX_SHA}, "must differ"),
            ({"linux_arm64_url": "http://example.com/a.tar.gz"}, "must be an https URL"),
        ]
        for overrides, expected in cases:
            with self.subTest(expected=expected):
                result = run_render(self.formula, self.readme, **overrides)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(expected, result.stderr)
                self.assertFalse(self.formula.exists())

        readme_without_priora = self.root / "no-priora.md"
        readme_without_priora.write_text("# Tap\n", encoding="utf-8")
        result = run_render(self.formula, readme_without_priora)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("expected exactly one priora table row", result.stderr)
        self.assertEqual(readme_without_priora.read_text(encoding="utf-8"), "# Tap\n")

    def test_repository_formula_script_is_compilable(self) -> None:
        result = subprocess.run(
            [sys.executable, "-m", "py_compile", str(SCRIPT)],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertTrue((REPO_ROOT / "scripts" / "render-tap-formula.py").is_file())


if __name__ == "__main__":
    unittest.main()
