#!/usr/bin/env python3
"""Verify spawn closures with multiple captures.

The closure environment is a single heap record passed as the thread
argument; the closure unpacks its captures from it.
"""
import subprocess
import sys
import tempfile
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
LOC = REPO_ROOT / "impl" / "target" / "release" / "loc.exe"
if not LOC.exists():
    LOC = REPO_ROOT / "impl" / "target" / "release" / "loc"

INT_CASE = """#lingua: EN
function main() returns Unit:
    var x = 20
    var y = 22
    var h = spawn(move || {
        print(x + y)
        return ()
    })
    h.join()
    return ()
"""

MIXED_CASE = """#lingua: EN
function main() returns Unit:
    var name = concat("Lingua", " Omnibus")
    var n = 3
    var h = spawn(move || {
        print(name)
        print(n)
        return ()
    })
    h.join()
    return ()
"""

CASES = [
    ("ints", INT_CASE, ["42"], ("c", "x86_64")),
    # `concat` is not implemented by the x86_64 backend.
    ("mixed", MIXED_CASE, ["Lingua Omnibus", "3"], ("c",)),
]


def run_case(backend: str, name: str, source: str, expected: list) -> list:
    with tempfile.TemporaryDirectory(prefix="lo-spawn-") as tmp:
        path = Path(tmp) / f"{name}.lo"
        path.write_text(source, encoding="utf-8")
        args = [str(LOC), "run"]
        if backend != "c":
            args += ["--backend", backend]
        args.append(str(path))
        result = subprocess.run(
            args,
            cwd=REPO_ROOT,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
        )
    if result.returncode != 0:
        return [
            f"{name}/{backend}: loc run failed ({result.returncode}): {result.stderr.strip()}"
        ]
    lines = [line for line in result.stdout.splitlines() if line.strip()]
    if lines != expected:
        return [f"{name}/{backend}: expected {expected}, got {lines}"]
    return []


def main() -> int:
    if not LOC.exists():
        print(f"warning: {LOC} missing; skipping spawn checks")
        return 0
    errors = []
    for name, source, expected, backends in CASES:
        for backend in backends:
            errors += run_case(backend, name, source, expected)
    if errors:
        print("FAIL: spawn capture environments")
        for error in errors:
            print(f"  {error}")
        return 1
    print("OK: spawn closures unpack multiple captures from one environment")
    return 0


if __name__ == "__main__":
    sys.exit(main())
