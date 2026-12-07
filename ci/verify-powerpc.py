#!/usr/bin/env python3
"""
Verify PowerPC64 backend emission (scalar core).

No PowerPC toolchain / QEMU is wired in this environment; checks are
**emission-level**: generated assembly for `hello`, `fibonacci`, `while`,
`variables`, `functions`, `if-else`, `macro`, `match`, `spawn`, `quantum`
(skipped/unsupported checks) has correct PowerPC64 structure. NOT a runnable
binary claim. See impl/backends/src/powerpc.rs honest scope.
"""
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent

def exe(name: str) -> Path:
    p = REPO_ROOT / "impl" / "target" / "release" / f"{name}.exe"
    if p.exists():
        return p
    p = REPO_ROOT / "impl" / "target" / "release" / name
    if p.exists():
        return p
    p = REPO_ROOT / "impl" / "loc" / "target" / "release" / name
    return p

LOC = exe("loc")
BACKENDS = exe("backends")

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

def emit_lir(source_path: Path, workdir: Path) -> Path:
    local = workdir / source_path.name
    shutil.copy2(source_path, local)
    lir_path = workdir / (source_path.stem + ".lir")
    p = subprocess.run([str(LOC), "emit-lir", str(local)], capture_output=True, timeout=60, cwd=REPO_ROOT)
    if p.returncode != 0:
        raise RuntimeError(p.stderr.decode("utf-8","replace") or p.stdout.decode("utf-8","replace"))
    lir_path.write_bytes(p.stdout)
    return lir_path

def ppc64(lir_path: Path):
    p = subprocess.run([str(BACKENDS), "powerpc64", str(lir_path)], capture_output=True, timeout=60, cwd=REPO_ROOT)
    return p.returncode, p.stdout.decode("utf-8","replace"), p.stderr.decode("utf-8","replace")

def run_example(rel: str, name: str):
    workroot = Path(tempfile.mkdtemp(prefix="loc-ppc-test-"))
    try:
        src = REPO_ROOT / rel
        lir = emit_lir(src, workroot)
        rc, out, err = ppc64(lir)
        expect(rc == 0, f"{name} emission", err)
        return out
    except Exception as e:
        expect(False, f"{name} emission", str(e))
        return ""

def main() -> int:
    # hello
    asm = run_example("examples/hello-world/hello-en.lo", "hello-world")
    expect(".machine ppc64" in asm, ".machine ppc64")
    expect(".globl main" in asm, ".globl main")
    expect("main:" in asm, "main symbol")
    expect("mflr 0" in asm, "mflr saves LR")
    expect("stdu 1, -2048(1)" in asm, "stdu frame alloc")
    expect("std 0, 2064(1)" in asm, "LR store slot")
    expect("ld 1, 0(1)" in asm, "frame restore")
    expect("mtlr 0" in asm, "LR restore")
    expect("blr" in asm, "return")
    expect("bl printf" in asm, "printf call")
    expect(".Lfmt_str" in asm, "string fmt")
    expect('.asciz "Hello, world!"' in asm, "string data")
    expect(".Lfmt_int" in asm, "int fmt emitted")

    # fibonacci
    asm = run_example("examples/fibonacci/fibonacci-en.lo", "fibonacci")
    expect("lo_fib:" in asm, "fib symbol")
    expect("std 3, 32(1)" in asm or "std 3," in asm, "param stored to stack")
    expect("bl lo_fib" in asm, "recursive calls")
    expect(asm.count("bl lo_fib") >= 2, "two recursive calls", asm[:200])
    expect("cmpd 0, 3, 4" in asm, "signed compare")
    expect("ble" in asm, "conditional branch")
    expect("add 3, 3, 4" in asm, "add")
    expect("subf" in asm, "sub")
    expect("ld 3" in asm and "std 3" in asm, "ld/std stack")
    expect("b lo_fib__L" in asm, "labels + branches")

    # while
    asm = run_example("examples/while-loop/while-en.lo", "while-loop")
    expect("L1" in asm or "__L1" in asm, "loop label")
    expect("b main__L1" in asm, "back-branch", asm[:400])
    expect("cmpd" in asm, "loop cond compare")

    # functions
    asm = run_example("examples/functions/functions-en.lo", "functions")
    expect("lo_add:" in asm, "add fn symbol")
    expect("ld 3" in asm and "ld 4" in asm, "two params loaded")
    expect("bl lo_add" in asm, "call")

    # if-else
    asm = run_example("examples/if-else/if-else-en.lo", "if-else")
    expect("cmp" in asm, "if cond compare")
    expect("bne" in asm or "beq" in asm or "bgt" in asm or "bge" in asm or "blt" in asm or "ble" in asm, "cond branch")

    # scalar-only: int + string print dispatch already covered above; floats
    # are explicitly rejected in this scalar subset (see honesty notes).

    # unsupported arrays rejected
    workroot = Path(tempfile.mkdtemp(prefix="loc-ppc-rej-"))
    try:
        src = REPO_ROOT / "examples" / "arrays" / "arrays-en.lo"
        lir = emit_lir(src, workroot)
        rc, out, err = ppc64(lir)
        expect(rc != 0 and ("array" in (err + out).lower() or "unsupported" in (err + out).lower()), "arrays rejected", err + out)
    finally:
        shutil.rmtree(workroot, ignore_errors=True)

    # unsupported float rejected
    workroot = Path(tempfile.mkdtemp(prefix="loc-ppc-frej-"))
    try:
        src = REPO_ROOT / "examples" / "variables" / "variables-en.lo"
        lir = emit_lir(src, workroot)
        rc, out, err = ppc64(lir)
        expect(rc != 0, "float rejected", err + out)
    finally:
        shutil.rmtree(workroot, ignore_errors=True)

    print(f"\n{checks} checks, {errors} failure(s)")
    return 1 if errors else 0

if __name__ == "__main__":
    sys.exit(main())
