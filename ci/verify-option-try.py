#!/usr/bin/env python3
"""Verify runnable ? propagation (TYPE-035) on the C backend.

Option/Result have a runtime representation in the C backend (0 = None,
otherwise a boxed {tag, payload}), so `?` returns early on None/Err and
extracts the payload on the happy path. LLVM/x86_64/WASM still reject the
`try` instruction explicitly (BACK-006).

Each case runs an example and compares stdout exactly.
"""
import subprocess
import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
LOC = REPO_ROOT / "impl" / "target" / "release" / "loc.exe"
if not LOC.exists():
    LOC = REPO_ROOT / "impl" / "target" / "release" / "loc"

# (example file, expected stdout) - the value after `?` on the failure path
# (999) must never be printed.
CASES = [
    ("examples/option-result/option-try-en.lo", "7"),
    ("examples/option-result/result-try-en.lo", "5"),
]


def main() -> int:
    if not LOC.exists():
        print("loc binary missing; build it first")
        return 1
    errors = 0
    for rel, expected in CASES:
        path = REPO_ROOT / rel
        run = subprocess.run(
            [str(LOC), "run", str(path)], capture_output=True, text=True, timeout=120
        )
        got = run.stdout.strip()
        if run.returncode != 0 or got != expected:
            print(f"  FAIL: {rel} - expected {expected!r}, got {got!r} (exit {run.returncode})")
            if run.stderr.strip():
                print(f"    stderr: {run.stderr.strip()[:300]}")
            errors += 1
        else:
            print(f"  OK: {rel} - ? propagation output {got!r}")
    if errors:
        print(f"\nFAIL: {errors} ? propagation test(s) failed")
        return 1
    print(f"\nOK: {len(CASES)} ? propagation test(s) passed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
