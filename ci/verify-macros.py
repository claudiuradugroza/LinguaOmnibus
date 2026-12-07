#!/usr/bin/env python3
"""
Verify spec-0.1 macros: `macro name(params): block`, `name!(args)`.

Expression + statement-block bodies; nested macros; shadowing; arity;
unknown macro; recursion; evaluation shape. Runs on C + LLVM (+x86_64)
backends. NOT hygienic. See impl/loc/src/macros.rs.
"""
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
LOC = REPO_ROOT / "impl" / "target" / "release" / "loc.exe"
if not LOC.exists():
    LOC = REPO_ROOT / "impl" / "target" / "release" / "loc"

errors = 0
checks = 0

def expect(condition, name, detail=""):
    global errors, checks
    checks += 1
    if condition:
        print(f"  OK: {name}")
    else:
        errors += 1
        print(f"  FAIL: {name} {str(detail)[:300]}")

def build_run(source_text: str, backend="c", name="test_macro.lo"):
    workroot = Path(tempfile.mkdtemp(prefix="loc-macro-test-"))
    try:
        src = workroot / name
        src.write_bytes(source_text.encode("utf-8"))
        build = subprocess.run(
            [str(LOC), "build", str(src), "--backend", backend],
            capture_output=True,
            timeout=120,
        )
        if build.returncode != 0:
            raise RuntimeError((build.stderr or build.stdout).decode("utf-8", "replace").strip())
        binary = src.with_suffix(".bin")
        if not binary.exists():
            raise RuntimeError("no binary produced")
        run = subprocess.run([str(binary)], capture_output=True, timeout=10)
        return run.returncode, run.stdout.decode("utf-8", "replace").replace("\r\n", "\n").strip()
    finally:
        shutil.rmtree(workroot, ignore_errors=True)

def check_source(source_text: str, name="test_macro.lo"):
    workroot = Path(tempfile.mkdtemp(prefix="loc-macro-check-"))
    try:
        src = workroot / name
        src.write_bytes(source_text.encode("utf-8"))
        p = subprocess.run([str(LOC), "check", str(src)], capture_output=True, timeout=60, cwd=REPO_ROOT)
        return p.returncode, (p.stdout + p.stderr).decode("utf-8", "replace")
    finally:
        shutil.rmtree(workroot, ignore_errors=True)

EXAMPLE = """#lingua: EN
macro square(x):
    x * x

macro inc(x):
    x + 1

macro twice(x):
    inc!(x) + inc!(x)

macro print_twice(msg):
    print(msg)
    print(msg)

macro id(x):
    x

function main() returns Unit:
    var a = square!(3)
    var b = square!(3 + 1)
    var c = inc!(5)
    var d = twice!(3)
    var e = id!(42)
    print(a)
    print(b)
    print(c)
    print(d)
    print(e)
    print(square!(4))
    print_twice!("hello")
    return Unit
"""

EXPECTED = "\n".join(["9", "16", "6", "8", "42", "16", "hello", "hello"])

def main() -> int:
    for backend in ("c", "llvm", "x86_64"):
        try:
            rc, out = build_run(EXAMPLE, backend=backend)
            expect(rc == 0 and out == EXPECTED, f"macros on {backend}", out)
        except Exception as e:
            expect(False, f"macros on {backend}", str(e))

    rc, out, _err = (0, "", "")
    rc, out = check_source("""#lingua: EN
macro one(x):
    x

function main() returns Unit:
    one!()
    return Unit
""")
    expect(rc != 0 and "expects 1" in out, "arity rejected", out)

    rc, out = check_source("""#lingua: EN
function main() returns Unit:
    print(nope!(1))
    return Unit
""")
    expect(rc != 0 and "unknown macro" in out, "unknown macro rejected", out)

    rc, out = check_source("""#lingua: EN
macro rec(x):
    rec!(x)

function main() returns Unit:
    rec!(1)
    return Unit
""")
    expect(rc != 0 and "recursion" in out.lower(), "recursion rejected", out)

    rc, out = check_source("""#lingua: EN
macro print_twice(msg):
    print(msg)
    print(msg)

function main() returns Unit:
    var msg = "outer"
    print_twice!("x")
    print(msg)
    return Unit
""")
    expect(rc == 0, "non-hygienic accepted", out)

    print(f"\n{checks} checks, {errors} failure(s)")
    return 1 if errors else 0

if __name__ == "__main__":
    sys.exit(main())
