#!/usr/bin/env python3
"""Verify import resolution and module merging."""
import subprocess
import sys
import tempfile
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
LOC = REPO_ROOT / "impl" / "target" / "release" / "loc.exe"
if not LOC.exists():
    LOC = REPO_ROOT / "impl" / "target" / "release" / "loc"

GREETING = """#lingua: EN
pub function hello() returns Unit:
    print("hello from module")
    return ()
"""

MAIN = """#lingua: EN
import greeting
function main() returns Unit:
    hello()
    return ()
"""


def main() -> int:
    if not LOC.exists():
        print(f"warning: {LOC} missing; skipping module check")
        return 0
    with tempfile.TemporaryDirectory(prefix="lo-modules-") as tmp:
        directory = Path(tmp)
        (directory / "greeting.lo").write_text(GREETING, encoding="utf-8")
        (directory / "main.lo").write_text(MAIN, encoding="utf-8")
        result = subprocess.run(
            [str(LOC), "run", str(directory / "main.lo")],
            cwd=REPO_ROOT,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
        )
    if result.returncode != 0:
        print(f"FAIL: loc run failed: {result.stderr.strip()}")
        return 1
    if result.stdout.strip() != "hello from module":
        print(f"FAIL: unexpected output {result.stdout!r}")
        return 1
    print("OK: imports are resolved and merged")
    return 0


if __name__ == "__main__":
    sys.exit(main())
