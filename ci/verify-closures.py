#!/usr/bin/env python3
"""Verify escaping closures that own their captures.

The closure environment is a heap record with the code pointer in word 0 and
the captures after it. The value is the environment pointer with the low bit
set. Runs on C, LLVM and x86_64.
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

AGGREGATE_ESCAPE = """#lingua: EN
struct Holder:
    f: function<()> returns int32

function make() returns Holder:
    var x = 42
    var r = &x
    var c = move || {
        var y = r
        return 1
    }
    return Holder { f: c }

function main() returns Unit:
    var h = make()
    return ()
"""

INDIRECT_EFFECT = """#lingua: EN
function noisy() returns Unit with [IO]:
    print("noisy")
    return ()

function main() returns Unit:
    var f = noisy
    f()
    return ()
"""

LOGGER = """#lingua: EN
function with_logger(log: function<(string)> returns unit) returns unit:
    log("hello")
    return ()

function main() returns Unit:
    var prefix = "app"
    with_logger(|message: string| {
        print(prefix)
        print(message)
    })
    return ()
"""

STORED_CLOSURE = """#lingua: EN
struct Stored:
    f: function<(string)> returns unit

function store_it(log: function<(string)> returns unit) returns Stored:
    return Stored { f: log }

function main() returns Unit:
    var prefix = "app"
    var s = store_it(|message: string| {
        print(prefix)
        print(message)
    })
    return ()
"""


def run_temp(backend: str, name: str, source: str, expected: list) -> list:
    with tempfile.TemporaryDirectory(prefix="lo-closure-") as tmp:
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
        return [f"{name}/{backend}: loc run failed ({result.returncode}): {result.stderr.strip()}"]
    lines = [line for line in result.stdout.splitlines() if line.strip()]
    if lines != expected:
        return [f"{name}/{backend}: expected {expected}, got {lines}"]
    return []


def reject(name: str, source: str, expected: str) -> list:
    """The program must be rejected with an error containing `expected`."""
    with tempfile.TemporaryDirectory(prefix="lo-closure-") as tmp:
        path = Path(tmp) / f"{name}.lo"
        path.write_text(source, encoding="utf-8")
        result = subprocess.run(
            [str(LOC), "check", str(path)],
            cwd=REPO_ROOT,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
        )
    if result.returncode == 0:
        return [f"{name}: expected rejection ({expected})"]
    if expected not in result.stderr:
        return [f"{name}: expected {expected}, got {result.stderr.strip()}"]
    return []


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
        # A borrowing closure is allowed when the callee only calls it.
        errors += run_temp(backend, "logger", LOGGER, ["app", "hello"])
    errors += reject("aggregate_escape", AGGREGATE_ESCAPE, "T0204")
    errors += reject("stored_closure", STORED_CLOSURE, "M0206")
    errors += reject("indirect_effect", INDIRECT_EFFECT, "E0501")
    if errors:
        print("FAIL: escaping closures")
        for error in errors:
            print(f"  {error}")
        return 1
    print("OK: escaping closures keep their owned captures")
    return 0


if __name__ == "__main__":
    sys.exit(main())
