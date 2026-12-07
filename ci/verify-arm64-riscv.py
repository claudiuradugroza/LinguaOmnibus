#!/usr/bin/env python3
"""
Verify ARM64 + RISC-V scalar emission.

No QEMU / cross-linker is wired. Checks are **emission-level**: generated
assembly has correct scalar structure, printf, recursion, loops, branches,
string constants, back-branches, printf formats, honest rejection, and
`clang -target ... -c` **syntax checks** where the requested target is
available. NOT a runnable binary or machine-output claim.

Targets:
  arm64   (+ alias aarch64)  AArch64 AAPCS64 scalar subset
  riscv64                    RV64 LP64 scalar subset

Rejected: arrays, aggregates, floats (`const.float`, FP types), quantum,
unsupported LIR. Unsupported features must not silently miscompile.
"""
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent


def exe(name: str) -> Path:
    for base in (REPO_ROOT / "impl" / "target" / "release", REPO_ROOT / "impl" / "loc" / "target" / "release"):
        for suffix in (".exe", ""):
            p = base / f"{name}{suffix}"
            if p.exists():
                return p
    return REPO_ROOT / "impl" / "target" / "release" / name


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
        print(f"  FAIL: {name} {str(detail)[:500]}")


def find_clang() -> str | None:
    if os.environ.get("CLANG"):
        p = Path(os.environ["CLANG"])
        if p.exists():
            return str(p)
        found = shutil.which(os.environ["CLANG"])
        if found:
            return found
    found = shutil.which("clang")
    if found:
        return found
    for p in (
        Path(r"C:\Program Files\LLVM\bin\clang.exe"),
        Path(r"C:\Program Files (x86_64)\LLVM\bin\clang.exe"),
        Path("/usr/bin/clang"),
        Path("/usr/local/bin/clang"),
        Path("/opt/homebrew/bin/clang"),
    ):
        if p.exists():
            return str(p)
    return None


CLANG = find_clang()


def clang_target_available(clang: str, target: str) -> bool:
    try:
        p = subprocess.run([clang, "-print-targets"], capture_output=True, timeout=30, check=False)
        text = (p.stdout + p.stderr).decode("utf-8", "replace")
    except Exception:
        return False
    needles = ["aarch64", "arm64"] if target == "arm64" else ["riscv64"]
    lower = text.lower()
    return any(n in lower for n in needles)


def emit_lir(source_path: Path, workdir: Path) -> Path:
    local = workdir / source_path.name
    shutil.copy2(source_path, local)
    lir_path = workdir / (source_path.stem + ".lir")
    p = subprocess.run([str(LOC), "emit-lir", str(local)], capture_output=True, timeout=60, cwd=REPO_ROOT)
    if p.returncode != 0:
        raise RuntimeError(p.stderr.decode("utf-8", "replace") or p.stdout.decode("utf-8", "replace"))
    data = p.stdout
    # LIR consumed by backends must be BOM-free UTF-8.
    expect(not data.startswith(b"\xef\xbb\xbf"), f"{source_path.stem} BOM-free LIR")
    text = data.decode("utf-8")
    lir_path.write_text(text, encoding="utf-8", newline="\n")
    return lir_path


def run_backend(target: str, lir_path: Path):
    p = subprocess.run([str(BACKENDS), target, str(lir_path)], capture_output=True, timeout=60, cwd=REPO_ROOT)
    return p.returncode, p.stdout.decode("utf-8", "replace"), p.stderr.decode("utf-8", "replace")


def run_example(target: str, rel: str, name: str, workdir: Path) -> str:
    try:
        src = REPO_ROOT / rel
        workdir.mkdir(parents=True, exist_ok=True)
        lir = emit_lir(src, workdir)
        rc, out, err = run_backend(target, lir)
        expect(rc == 0, f"{target} {name} emission", err or out)
        return out if rc == 0 else ""
    except Exception as e:
        expect(False, f"{target} {name} emission", str(e))
        return ""


def check_arm64(workdir: Path):
    print("== ARM64 (AArch64 AAPCS64) ==")
    target = "arm64"

    hello = run_example(target, "examples/hello-world/hello-en.lo", "hello-world", workdir / "arm-hello")
    (workdir / "arm-hello").mkdir(parents=True, exist_ok=True)
    expect(".section .text" in hello, "arm64 .section .text")
    expect(".globl main" in hello, "arm64 .globl main")
    expect("main:" in hello, "arm64 main symbol")
    expect("sub sp, sp, #2048" in hello, "arm64 frame alloc")
    expect("add sp, sp, #2048" in hello, "arm64 frame restore")
    expect("str x30, [sp, #0]" in hello, "arm64 LR save")
    expect("ldr x30, [sp, #0]" in hello, "arm64 LR restore")
    expect("bl printf" in hello, "arm64 printf call")
    expect(".Lfmt_str" in hello, "arm64 string fmt")
    expect(".Lfmt_int" in hello, "arm64 int fmt")
    expect("%s" in hello, "arm64 %s")
    expect("%ld" in hello, "arm64 %ld")
    expect(".Lstr_0" in hello, "arm64 string label")
    expect('.asciz "Hello, world!"' in hello, "arm64 string data")
    expect("adr x0, .Lfmt_str" in hello, "arm64 string print dispatch")
    expect(".Lfmt_int" in hello, "arm64 int fmt")
    clang_check(hello, target, "hello-world", workdir)

    fib = run_example(target, "examples/fibonacci/fibonacci-en.lo", "fibonacci", workdir / "arm-fib")
    (workdir / "arm-fib").mkdir(parents=True, exist_ok=True)
    expect("lo_fib:" in fib, "arm64 fib symbol")
    expect("bl lo_fib" in fib, "arm64 recursive calls")
    expect(fib.count("bl lo_fib") >= 2, "arm64 two recursive calls", fib[:400])
    expect("cmp x9, x10" in fib, "arm64 cmp")
    expect("cset" in fib, "arm64 cset cond")
    expect("cset x11, le" in fib, "arm64 le cond")
    expect("add x11, x9, x10" in fib, "arm64 add")
    expect("sub x11, x9, x10" in fib, "arm64 sub")
    expect("b.eq" in fib, "arm64 cond branch")
    expect("ldr" in fib and "str" in fib, "arm64 ldr/str stack")
    clang_check(fib, target, "fibonacci", workdir)

    while_asm = run_example(target, "examples/while-loop/while-en.lo", "while-loop", workdir / "arm-while")
    (workdir / "arm-while").mkdir(parents=True, exist_ok=True)
    expect("main__L1:" in while_asm, "arm64 loop label")
    expect("b main__L1" in while_asm, "arm64 back-branch", while_asm[:500])
    expect("cmp" in while_asm, "arm64 loop cond compare")
    clang_check(while_asm, target, "while-loop", workdir)

    fns = run_example(target, "examples/functions/functions-en.lo", "functions", workdir / "arm-functions")
    (workdir / "arm-functions").mkdir(parents=True, exist_ok=True)
    expect("lo_add:" in fns, "arm64 add fn symbol")
    expect("ldr x9" in fns and "ldr x10" in fns, "arm64 params loaded")
    expect("bl lo_add" in fns, "arm64 call")
    clang_check(fns, target, "functions", workdir)

    if_else = run_example(target, "examples/if-else/if-else-en.lo", "if-else", workdir / "arm-if-else")
    (workdir / "arm-if-else").mkdir(parents=True, exist_ok=True)
    expect("cmp" in if_else, "arm64 if cond compare")
    expect("b.eq" in if_else, "arm64 if cond branch")
    clang_check(if_else, target, "if-else", workdir)

    # alias
    lir_dir = workdir / "arm-alias"
    lir_dir.mkdir(parents=True, exist_ok=True)
    lir = emit_lir(REPO_ROOT / "examples/hello-world/hello-en.lo", lir_dir)
    p = subprocess.run([str(BACKENDS), "aarch64", str(lir)], capture_output=True, timeout=60, cwd=REPO_ROOT)
    expect(p.returncode == 0 and b"main:" in p.stdout, "aarch64 alias", p.stderr.decode("utf-8", "replace"))


def check_riscv64(workdir: Path):
    print("== RISC-V 64 (RV64 LP64) ==")
    target = "riscv64"

    hello = run_example(target, "examples/hello-world/hello-en.lo", "hello-world", workdir / "rv-hello")
    (workdir / "rv-hello").mkdir(parents=True, exist_ok=True)
    expect(".section .text" in hello, "riscv64 .section .text")
    expect(".globl main" in hello, "riscv64 .globl main")
    expect("main:" in hello, "riscv64 main symbol")
    expect("addi sp, sp, -2048" in hello, "riscv64 frame alloc")
    expect("addi sp, sp, 2047" in hello, "riscv64 frame restore high part")
    expect("addi sp, sp, 1" in hello, "riscv64 frame restore low part")
    expect("sd ra, 2040(sp)" in hello, "riscv64 RA save")
    expect("ld ra, 2040(sp)" in hello, "riscv64 RA restore")
    expect("call printf" in hello, "riscv64 printf call")
    expect(".Lfmt_str" in hello, "riscv64 string fmt")
    expect(".Lfmt_int" in hello, "riscv64 int fmt")
    expect("%s" in hello, "riscv64 %s")
    expect("%ld" in hello, "riscv64 %ld")
    expect(".Lstr_0" in hello, "riscv64 string label")
    expect('.asciz "Hello, world!"' in hello, "riscv64 string data")
    expect("la a0, .Lfmt_str" in hello, "riscv64 string print dispatch")
    clang_check(hello, target, "hello-world", workdir)

    fib = run_example(target, "examples/fibonacci/fibonacci-en.lo", "fibonacci", workdir / "rv-fib")
    (workdir / "rv-fib").mkdir(parents=True, exist_ok=True)
    expect("lo_fib:" in fib, "riscv64 fib symbol")
    expect("call lo_fib" in fib, "riscv64 recursive calls")
    expect(fib.count("call lo_fib") >= 2, "riscv64 two recursive calls", fib[:400])
    expect("slt" in fib, "riscv64 slt cond materialization")
    expect("xori t2, t2, 1" in fib, "riscv64 inverted cond")
    expect("add t2, t0, t1" in fib, "riscv64 add")
    expect("sub t2, t0, t1" in fib, "riscv64 sub")
    expect("beqz" in fib, "riscv64 cond branch")
    expect("ld" in fib and "sd" in fib, "riscv64 ld/sd stack")
    clang_check(fib, target, "fibonacci", workdir)

    while_asm = run_example(target, "examples/while-loop/while-en.lo", "while-loop", workdir / "rv-while")
    (workdir / "rv-while").mkdir(parents=True, exist_ok=True)
    expect("main__L1:" in while_asm, "riscv64 loop label")
    expect("j main__L1" in while_asm, "riscv64 back-branch", while_asm[:500])
    expect("slt" in while_asm, "riscv64 loop cond compare")
    clang_check(while_asm, target, "while-loop", workdir)

    fns = run_example(target, "examples/functions/functions-en.lo", "functions", workdir / "rv-functions")
    (workdir / "rv-functions").mkdir(parents=True, exist_ok=True)
    expect("lo_add:" in fns, "riscv64 add fn symbol")
    expect("ld" in fns and "sd" in fns, "riscv64 params saved + loaded")
    expect("call lo_add" in fns, "riscv64 call")
    clang_check(fns, target, "functions", workdir)

    if_else = run_example(target, "examples/if-else/if-else-en.lo", "if-else", workdir / "rv-if-else")
    (workdir / "rv-if-else").mkdir(parents=True, exist_ok=True)
    expect("slt" in if_else, "riscv64 if cond compare")
    expect("beqz" in if_else, "riscv64 if cond branch")
    clang_check(if_else, target, "if-else", workdir)


def clang_check(asm: str, target: str, name: str, workdir: Path):
    if not asm:
        expect(False, f"{target} clang -c {name}", "no assembly emitted")
        return
    if not CLANG:
        expect(True, f"{target} clang -c {name} (SKIPPED: clang not found)")
        return
    if not clang_target_available(CLANG, target):
        expect(True, f"{target} clang -c {name} (SKIPPED: target not registered in clang)")
        return

    suffix = ".aarch64.s" if target == "arm64" else ".riscv64.s"
    safe = name.replace("-", "_")
    safe_target = target.replace("-", "_")
    src_dir = workdir / "clang"
    src_dir.mkdir(parents=True, exist_ok=True)
    src = src_dir / f"{safe_target}_{safe}{suffix}"
    out = src.with_suffix(".o")
    data = asm.encode("utf-8")
    expect(not data.startswith(b"\xef\xbb\xbf"), f"{target} clang -c {name} BOM-free")
    src.write_bytes(data)

    if target == "arm64":
        args = ["-target", "aarch64-unknown-linux-gnu", "-c", str(src), "-o", str(out)]
    else:
        args = [
            "-target",
            "riscv64-unknown-linux-gnu",
            "-march=rv64imac",
            "-mabi=lp64",
            "-c",
            str(src),
            "-o",
            str(out),
        ]
    p = subprocess.run([CLANG] + args, capture_output=True, timeout=60, check=False)
    expect(p.returncode == 0, f"{target} clang -c {name}", p.stderr.decode("utf-8", "replace"))


def reject(target: str, lir_text: str, name: str, needle: str | None, workdir: Path):
    lir_path = workdir / (name + ".lir")
    lir_path.write_text(lir_text, encoding="utf-8", newline="\n")
    rc, out, err = run_backend(target, lir_path)
    combined = (err + out).lower()
    ok = rc != 0
    if needle:
        ok = ok and needle.lower() in combined
    expect(ok, f"{target} {name} rejected", err + out)


def check_rejections(workdir: Path):
    array_lir = r"""lir 1.2.0
module main {
  fn main : () -> unit
  entry:
    %a = alloca [i32; 4]
    ret unit
  }
}
"""
    float_lir = r"""lir 1.2.0
module main {
  fn main : () -> unit
  entry:
    %f = const.float 3.14
    ret unit
  }
}
"""
    quantum_lir = r"""lir 1.2.0
module main {
  fn main : () -> unit
  entry:
    %q = quantum.alloc
    ret unit
  }
}
"""
    for target in ("arm64", "riscv64"):
        reject(target, array_lir, "arrays_reject", "array", workdir)
        reject(target, float_lir, "float_reject", "const.float", workdir)
        reject(target, quantum_lir, "quantum_reject", "quantum", workdir)


def main() -> int:
    if not LOC.exists():
        print(f"FAIL: loc binary not found at {LOC}; build impl/loc first")
        return 1
    if not BACKENDS.exists():
        print(f"FAIL: backends binary not found at {BACKENDS}; build impl/backends first")
        return 1

    with tempfile.TemporaryDirectory(prefix="loc-arm64-riscv-") as td:
        root = Path(td)
        for sub in ("arm-hello", "arm-fib", "arm-while", "arm-functions", "arm-if-else", "arm-alias",
                    "rv-hello", "rv-fib", "rv-while", "rv-functions", "rv-if-else", "clang"):
            (root / sub).mkdir(parents=True, exist_ok=True)
        check_arm64(root)
        check_riscv64(root)
        check_rejections(root)

    print(f"\n{checks} checks, {errors} failure(s)")
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
