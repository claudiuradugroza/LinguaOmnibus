#!/usr/bin/env python3
"""Verify escaping closures that own their captures.

The closure environment is a heap record with the code pointer in word 0 and
the captures after it. The value is the environment pointer with the low bit
set. Run on the backends that implement the environment instructions (C and
x86_64); LLVM rejects them explicitly.
"""
import subprocess
import sys
import tempfile
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
LOC = REPO_ROOT / "impl" / "target" / "release" / "loc.exe"
if not LOC.exists():
    LOC = REPO_ROOT / "impl" / "target" / "release" / "loc"
SOURCE = REPO_ROOT / "tests" / "conformance" / "eff" / "035" / "escaping_closure.lo"
EXPECTED = ["15", "17", "8"]


def run(backend: str) -> list:
    args = [str(LOC), "run"]
    if backend != "c":
        args += ["--backend", backend]
    args.append(str(SOURCE))
    result = subprocess.run(
        args,
        cwd=REPO_ROOT,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
    )
    if result.returncode != 0:
        return [f"{backend}: loc run failed ({result.returncode}): {result.stderr.strip()}"]
    lines = [line for line in result.stdout.splitlines() if line.strip()]
    if lines != EXPECTED:
        return [f"{backend}: expected {EXPECTED}, got {lines}"]
    return []


def main() -> int:
    if not LOC.exists():
        print(f"warning: {LOC} missing; skipping closure checks")
        return 0
    errors = []
    for backend in ("c", "llvm", "x86_64"):
        errors += run(backend)
    if errors:
        print("FAIL: escaping closures")
        for error in errors:
            print(f"  {error}")
        return 1
    print("OK: escaping closures keep their owned captures")
    return 0


if __name__ == "__main__":
    sys.exit(main())
