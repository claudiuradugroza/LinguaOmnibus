#!/usr/bin/env python3
"""Verify the WASM backend (SPEC-07, BACK-007).

Emits LIR from example sources, builds wasm32 modules with
impl/target/release/wasm.exe (no external assembler), and - when node is
available - validates each module with WebAssembly.validate and runs it
under WASI, comparing stdout with the expected output.

Also checks BACK-006: LIR the backend cannot honour (array indexing) must be
rejected with a non-zero exit code, never silently accepted.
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
WASM = REPO_ROOT / "impl" / "target" / "release" / "wasm.exe"
if not WASM.exists():
    WASM = REPO_ROOT / "impl" / "target" / "release" / "wasm"
HARNESS = REPO_ROOT / "ci" / "run_wasm.cjs"

# (example group, file, expected stdout)
RUN_CASES = [
    ("hello-world", "hello-en.lo", "Hello, world!"),
    ("fibonacci", "fibonacci-en.lo", "55"),
    ("fibonacci", "fibonacci-ro.lo", "55"),
    ("fibonacci", "fibonacci-ja.lo", "55"),
    ("fibonacci", "fibonacci-de.lo", "55"),
    ("fibonacci", "fibonacci-es.lo", "55"),
    ("fibonacci", "fibonacci-ru.lo", "55"),
    ("while-loop", "while-en.lo", "55"),
    ("functions", "functions-en.lo", "8"),
    ("if-else", "if-else-en.lo", "B"),
    ("match", "match-en.lo", "two"),
    ("option-result", "option-try-en.lo", "7"),
    ("option-result", "result-try-en.lo", "5"),
    ("arrays", "arrays-en.lo", "1"),
    ("strings", "strings-utf8-en.lo", "5\n6"),
]

# Files the backend must REJECT (BACK-006): they use unsupported calls.
REJECT_CASES = [
    ("raport-exemplu", "raport.lo"),
]


def run(cmd, **kwargs):
    return subprocess.run(cmd, capture_output=True, text=True, **kwargs)


def main() -> int:
    if not LOC.exists() or not WASM.exists():
        print("loc or wasm binary missing; build them first:")
        print("  cargo build --release --manifest-path impl/loc/Cargo.toml")
        print("  cargo build --release --manifest-path impl/wasm/Cargo.toml")
        return 1
    node = shutil.which("node")
    errors = 0
    checked = 0
    with tempfile.TemporaryDirectory(prefix="loc-wasm-check-") as td:
        td = Path(td)
        for group, name, expected in RUN_CASES:
            src = REPO_ROOT / "examples" / group / name
            lir = td / (name + ".lir")
            out = td / (name + ".wasm")
            with lir.open("wb") as fh:
                r = subprocess.run([str(LOC), "emit-lir", str(src)], stdout=fh)
            if r.returncode != 0:
                print(f"  FAIL: {name} - emit-lir failed")
                errors += 1
                continue
            r = run([str(WASM), str(lir), "--output", str(out)])
            if r.returncode != 0 or not out.exists():
                print(f"  FAIL: {name} - wasm build failed: {(r.stderr or r.stdout).strip()}")
                errors += 1
                continue
            if not node:
                print(f"  OK: {name} - wasm module built (node missing; not run)")
                checked += 1
                continue
            validate = run(
                [node, "-e",
                 "const b=require('fs').readFileSync(process.argv[1]);"
                 "process.exit(WebAssembly.validate(b)?0:1)", str(out)])
            if validate.returncode != 0:
                print(f"  FAIL: {name} - WebAssembly.validate rejected the module")
                errors += 1
                continue
            r = run([node, "--no-warnings", str(HARNESS), str(out)])
            got = r.stdout.strip()
            if r.returncode != 0 or got != expected:
                print(f"  FAIL: {name} - expected {expected!r}, got {got!r} (exit {r.returncode})")
                errors += 1
                continue
            checked += 1
            print(f"  OK: {name} - valid wasm32 module, output {got!r}")

        for group, name in REJECT_CASES:
            src = REPO_ROOT / "examples" / group / name
            lir = td / (name + ".lir")
            out = td / (name + ".wasm")
            with lir.open("wb") as fh:
                subprocess.run([str(LOC), "emit-lir", str(src)], stdout=fh)
            r = run([str(WASM), str(lir), "--output", str(out)])
            if r.returncode == 0:
                print(f"  FAIL: {name} - unsupported LIR was silently accepted")
                errors += 1
            else:
                checked += 1
                print(f"  OK: {name} - unsupported LIR rejected")

    if errors:
        print(f"\nFAIL: {errors} WASM check(s) failed")
        return 1
    print(f"\nOK: {checked} WASM check(s) passed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
