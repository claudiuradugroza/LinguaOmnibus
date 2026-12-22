#!/usr/bin/env python3
"""Verify GC root registration in the C backend.

Runs programs that keep values alive across many allocations and an explicit
collection. Without root registration the live string would be swept and the
program would print garbage or crash; with it, the live values survive and the
heap length stays small.
"""
import subprocess
import sys
import tempfile
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
LOC = REPO_ROOT / "impl" / "target" / "release" / "loc.exe"
if not LOC.exists():
    LOC = REPO_ROOT / "impl" / "target" / "release" / "loc"

STRING_CASE = """#lingua: EN
extern function lo_gc_collect() returns Unit
extern function lo_gc_len() returns int64

function churn() returns Unit:
    var s = concat("garbage-", "text")
    return ()

function main() returns Unit:
    var live = concat("keep-", "me")
    var i = 0
    while i < 800:
        churn()
        i = i + 1
    lo_gc_collect()
    print(live)
    print(lo_gc_len())
    return ()
"""

STRUCT_CASE = """#lingua: EN
extern function lo_gc_collect() returns Unit
extern function lo_gc_len() returns int64

struct Pair:
    a: string
    b: string

function churn() returns Unit:
    var s = concat("garbage-", "text")
    return ()

function main() returns Unit:
    var p = Pair { a: concat("keep-", "a"), b: concat("keep-", "b") }
    var i = 0
    while i < 800:
        churn()
        i = i + 1
    lo_gc_collect()
    print(p.a)
    print(p.b)
    print(lo_gc_len())
    return ()
"""

MULTI_CASE = """#lingua: EN
extern function lo_gc_collect() returns Unit
extern function lo_gc_len() returns int64

function churn() returns Unit:
    var s = concat("garbage-", "text")
    return ()

function main() returns Unit:
    var a = concat("keep-", "a")
    var b = concat("keep-", "b")
    var i = 0
    while i < 800:
        churn()
        i = i + 1
    lo_gc_collect()
    print(a)
    print(b)
    print(lo_gc_len())
    return ()
"""

THREAD_CASE = """#lingua: EN
extern function lo_gc_collect() returns Unit
extern function lo_gc_len() returns int64

function worker(n: int32) returns Unit:
    var i = 0
    while i < n:
        var s = concat("worker-", "garbage")
        i = i + 1
    return ()

function main() returns Unit:
    var h1 = spawn(|| { worker(400) })
    var h2 = spawn(|| { worker(400) })
    var h3 = spawn(|| { worker(400) })
    h1.join()
    h2.join()
    h3.join()
    var live = concat("keep-", "me")
    lo_gc_collect()
    print(live)
    print(lo_gc_len())
    return ()
"""


def run_case(name: str, source: str, expected: list, max_heap: int, backend: str = "c") -> list:
    with tempfile.TemporaryDirectory(prefix="lo-gc-") as tmp:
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
        return [f"{name}: loc run failed ({result.returncode}): {result.stderr.strip()}"]
    lines = [line for line in result.stdout.splitlines() if line.strip()]
    errors = []
    if lines[: len(expected)] != expected:
        errors.append(f"{name}: expected {expected}, got {lines}")
    try:
        heap = int(lines[len(expected)])
    except (IndexError, ValueError):
        errors.append(f"{name}: missing heap length in {lines}")
        return errors
    if heap > max_heap:
        errors.append(f"{name}: {heap} objects still tracked after collection (max {max_heap})")
    return errors


def main() -> int:
    if not LOC.exists():
        print(f"warning: {LOC} missing; skipping GC checks")
        return 0
    errors = []
    errors += run_case("gc_string", STRING_CASE, ["keep-me"], 5)
    errors += run_case("gc_struct", STRUCT_CASE, ["keep-a", "keep-b"], 5)
    # The LLVM backend has the same GC runtime and root instrumentation
    # (struct field stores are a separate LLVM gap, so use two plain roots).
    errors += run_case("gc_string_llvm", STRING_CASE, ["keep-me"], 5, backend="llvm")
    errors += run_case("gc_multi_llvm", MULTI_CASE, ["keep-a", "keep-b"], 5, backend="llvm")
    # Concurrent allocations must not corrupt the shared heap.
    for i in range(5):
        errors += run_case(f"gc_threads_{i}", THREAD_CASE, ["keep-me"], 8)
    if errors:
        print("FAIL: GC root registration")
        for error in errors:
            print(f"  {error}")
        return 1
    print("OK: live values survive collection and the heap stays bounded")
    return 0


if __name__ == "__main__":
    sys.exit(main())
