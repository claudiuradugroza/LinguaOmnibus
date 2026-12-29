#!/usr/bin/env python3
"""Verify the pons JSON object parser on the C backend."""
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
LOC = REPO_ROOT / "impl" / "target" / "release" / "loc.exe"
if not LOC.exists():
    LOC = REPO_ROOT / "impl" / "target" / "release" / "loc"
JSON_MODULE = REPO_ROOT / "packages" / "pons" / "src" / "json.lo"

DRIVER = """#lingua: EN
import json

function main() returns Unit:
    var body = "{\\"name\\": \\"Lingua\\", \\"count\\": 42, \\"nested\\": {\\"x\\": 1}, \\"list\\": [1, 2]}"
    var parsed = json.parse_flat(body)
    print(parsed.get("name"))
    print(parsed.get("count"))
    print(parsed.get("nested"))
    print(parsed.get("list"))
    print(parsed.len())

    var locale = json.parse_flat("{\\"errors.email_invalid\\": \\"Please enter a valid email address.\\", \\"errors.age_range\\": \\"Age must be between 0 and 150.\\"}")
    print(locale.get("errors.email_invalid"))
    print(locale.len())
    return ()
"""

EXPECTED = [
    "Lingua",
    "42",
    '{"x": 1}',
    "[1, 2]",
    "4",
    "Please enter a valid email address.",
    "2",
]


def main() -> int:
    if not LOC.exists():
        print(f"warning: {LOC} missing; skipping pons JSON check")
        return 0
    with tempfile.TemporaryDirectory(prefix="lo-pons-json-") as tmp:
        directory = Path(tmp)
        shutil.copy(JSON_MODULE, directory / "json.lo")
        (directory / "main.lo").write_text(DRIVER, encoding="utf-8")
        result = subprocess.run(
            [str(LOC), "run", str(directory / "main.lo")],
            cwd=REPO_ROOT,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=120,
        )
    if result.returncode != 0:
        print(f"FAIL: loc run failed: {result.stderr.strip()}")
        return 1
    lines = [line for line in result.stdout.splitlines() if line.strip()]
    if lines != EXPECTED:
        print(f"FAIL: expected {EXPECTED}, got {lines}")
        return 1
    print("OK: pons JSON parser handles bodies and locale catalogs")
    return 0


if __name__ == "__main__":
    sys.exit(main())
