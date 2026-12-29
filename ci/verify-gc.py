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

IO_CASE = """#lingua: EN
extern function lo_gc_collect() returns Unit
extern function lo_gc_len() returns int64

function churn() returns Unit:
    var s = concat("garbage-", "text")
    return ()

function main() returns Unit with [FILESYSTEM]:
    var text = read_file("{path}")
    var i = 0
    while i < 400:
        churn()
        i = i + 1
    lo_gc_collect()
    print(text)
    print(lo_gc_len())
    return ()
"""

BOX_CASE = """#lingua: EN
extern function lo_gc_collect() returns Unit
extern function lo_gc_len() returns int64

function churn() returns Unit:
    var s = concat("garbage-", "text")
    return ()

function pick() returns option<string>:
    var box: option<string> = Some(concat("keep-", "box"))
    var i = 0
    while i < 400:
        churn()
        i = i + 1
    lo_gc_collect()
    var text: string = box?
    print(text)
    print(lo_gc_len())
    return Some(text)

function main() returns Unit:
    var got: option<string> = pick()
    return ()
"""

ARRAY_CASE = """#lingua: EN
extern function lo_gc_collect() returns Unit
extern function lo_gc_len() returns int64

function churn() returns Unit:
    var s = concat("garbage-", "text")
    return ()

function main() returns Unit:
    var words: [string] = [concat("keep-", "a"), concat("keep-", "b")]
    var first: string = words[0]
    var i = 0
    while i < 400:
        churn()
        i = i + 1
    lo_gc_collect()
    print(first)
    print(words[1])
    print(lo_gc_len())
    return ()
"""

LOOP_CASE = """#lingua: EN
extern function lo_gc_collect() returns Unit
extern function lo_gc_len() returns int64
extern function lo_gc_root_slots() returns int64

function main() returns Unit:
    var live = concat("keep-", "loop")
    var i = 0
    while i < 2000:
        var s = concat("loop-", "garbage")
        i = i + 1
    print(live)
    lo_gc_collect()
    print(lo_gc_len())
    print(lo_gc_root_slots())
    return ()
"""

STW_CASE = """#lingua: EN
extern function lo_gc_collect() returns Unit
extern function lo_gc_collections() returns int64
extern function lo_gc_timeouts() returns int64
extern function lo_gc_threads() returns int64
extern function sleep_ms(ms: int32) returns Unit

function worker(n: int32) returns Unit:
    var i = 0
    while i < n:
        sleep_ms(1)
        i = i + 1
    return ()

function main() returns Unit:
    var h1 = spawn(|| { worker(500) })
    var h2 = spawn(|| { worker(500) })
    var live = concat("keep-", "me")
    sleep_ms(10)
    print(lo_gc_threads())
    lo_gc_collect()
    print(live)
    print(lo_gc_collections())
    print(lo_gc_timeouts())
    h1.join()
    h2.join()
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


def check_io() -> list:
    with tempfile.TemporaryDirectory(prefix="lo-gc-io-") as tmp:
        data = Path(tmp) / "input.txt"
        data.write_text("hello from io\n", encoding="utf-8")
        source = IO_CASE.replace("{path}", data.as_posix())
        with tempfile.TemporaryDirectory(prefix="lo-gc-") as tmp2:
            path = Path(tmp2) / "io.lo"
            path.write_text(source, encoding="utf-8")
            result = subprocess.run(
                [str(LOC), "run", str(path)],
                cwd=REPO_ROOT,
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
            )
    if result.returncode != 0:
        return [f"io: loc run failed ({result.returncode}): {result.stderr.strip()}"]
    lines = [line for line in result.stdout.splitlines() if line.strip()]
    if not lines or lines[0] != "hello from io":
        return [f"io: unexpected output {lines}"]
    try:
        heap = int(lines[1])
    except (IndexError, ValueError):
        return [f"io: missing heap length in {lines}"]
    # Exactly the live string: proves read_file's buffer went through the GC.
    if heap != 1:
        return [f"io: expected 1 tracked object after collection, got {heap}"]
    return []


def run_source(source: str, name: str):
    with tempfile.TemporaryDirectory(prefix="lo-gc-") as tmp:
        path = Path(tmp) / f"{name}.lo"
        path.write_text(source, encoding="utf-8")
        return subprocess.run(
            [str(LOC), "run", str(path)],
            cwd=REPO_ROOT,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
        )


def check_loop() -> list:
    result = run_source(LOOP_CASE, "loop")
    if result.returncode != 0:
        return [f"loop: loc run failed ({result.returncode}): {result.stderr.strip()}"]
    lines = [line for line in result.stdout.splitlines() if line.strip()]
    if len(lines) < 3 or lines[0] != "keep-loop":
        return [f"loop: unexpected output {lines}"]
    try:
        heap, roots = int(lines[1]), int(lines[2])
    except ValueError:
        return [f"loop: unexpected output {lines}"]
    errors = []
    if heap > 5:
        errors.append(f"loop: {heap} objects tracked after collection")
    if roots > 50:
        errors.append(f"loop: {roots} root slots registered (loop declarations leak roots)")
    return errors


def check_stw() -> list:
    with tempfile.TemporaryDirectory(prefix="lo-gc-") as tmp:
        path = Path(tmp) / "stw.lo"
        path.write_text(STW_CASE, encoding="utf-8")
        result = subprocess.run(
            [str(LOC), "run", str(path)],
            cwd=REPO_ROOT,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
        )
    if result.returncode != 0:
        return [f"stw: loc run failed ({result.returncode}): {result.stderr.strip()}"]
    lines = [line for line in result.stdout.splitlines() if line.strip()]
    if len(lines) < 4:
        return [f"stw: unexpected output {lines}"]
    try:
        threads, collections, timeouts = int(lines[0]), int(lines[2]), int(lines[3])
    except ValueError:
        return [f"stw: unexpected output {lines}"]
    errors = []
    if threads < 1:
        errors.append(f"stw: no running thread at collection time ({threads})")
    if lines[1] != "keep-me":
        errors.append(f"stw: live value lost: {lines[1]!r}")
    if collections < 1:
        errors.append("stw: no collection completed")
    if timeouts != 0:
        errors.append(f"stw: {timeouts} collection(s) timed out")
    return errors


def main() -> int:
    if not LOC.exists():
        print(f"warning: {LOC} missing; skipping GC checks")
        return 0
    errors = []
    errors += run_case("gc_string", STRING_CASE, ["keep-me"], 5)
    errors += run_case("gc_struct", STRUCT_CASE, ["keep-a", "keep-b"], 5)
    # Option boxes and array elements are rooted through their descriptors.
    errors += run_case("gc_box", BOX_CASE, ["keep-box"], 5)
    errors += run_case("gc_array", ARRAY_CASE, ["keep-a", "keep-b"], 5)
    # The LLVM backend has the same GC runtime and root instrumentation
    # (struct field stores are a separate LLVM gap, so use two plain roots).
    errors += run_case("gc_string_llvm", STRING_CASE, ["keep-me"], 5, backend="llvm")
    errors += run_case("gc_multi_llvm", MULTI_CASE, ["keep-a", "keep-b"], 5, backend="llvm")
    # Concurrent allocations must not corrupt the shared heap.
    for i in range(5):
        errors += run_case(f"gc_threads_{i}", THREAD_CASE, ["keep-me"], 8)
    # Collection while spawned threads run parks them at safepoints.
    for _ in range(3):
        errors += check_stw()
    # Re-registering a loop-local slot must not grow the root stack.
    errors += check_loop()
    # Short-lived I/O buffers are GC-managed and rooted by their slot.
    errors += check_io()
    if errors:
        print("FAIL: GC root registration")
        for error in errors:
            print(f"  {error}")
        return 1
    print("OK: live values survive collection and the heap stays bounded")
    return 0


if __name__ == "__main__":
    sys.exit(main())
