#!/usr/bin/env python3
"""Verify `loc build --target` for every implemented target."""
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
LOC = REPO_ROOT / "impl" / "target" / "release" / "loc.exe"
if not LOC.exists():
    LOC = REPO_ROOT / "impl" / "target" / "release" / "loc"
HELLO = REPO_ROOT / "examples" / "hello-world" / "hello-en.lo"

CASES = {
    "arm64": "s",
    "riscv64": "s",
    "powerpc64": "s",
    "wasm32": "wasm",
    "qasm3": "qasm",
    "x86_64": "bin",
}


def main() -> int:
    if not LOC.exists():
        print(f"warning: {LOC} missing; skipping target check")
        return 0
    errors = []
    with tempfile.TemporaryDirectory(prefix="lo-targets-") as tmp:
        directory = Path(tmp)
        shutil.copy(HELLO, directory / "hello.lo")
        targets = subprocess.run(
            [str(LOC), "targets"], cwd=REPO_ROOT, capture_output=True, text=True
        )
        for target in CASES:
            if target not in targets.stdout:
                errors.append(f"`loc targets` does not list {target}")
        for target, extension in CASES.items():
            result = subprocess.run(
                [str(LOC), "build", str(directory / "hello.lo"), "--target", target],
                cwd=REPO_ROOT,
                capture_output=True,
                text=True,
                timeout=300,
            )
            artifact = directory / f"hello.{extension}"
            if result.returncode != 0:
                errors.append(f"{target}: build failed: {result.stderr.strip()}")
            elif not artifact.exists() or artifact.stat().st_size == 0:
                errors.append(f"{target}: no artifact at {artifact.name}")
        qasm = (directory / "hello.qasm").read_text(encoding="utf-8")
        if "OPENQASM 3.0" not in qasm:
            errors.append("qasm3: missing OPENQASM 3.0 header")
        wasm = (directory / "hello.wasm").read_bytes()
        if not wasm.startswith(b"\0asm"):
            errors.append("wasm32: not a wasm binary")
        rejected = subprocess.run(
            [str(LOC), "build", str(directory / "hello.lo"), "--target", "photonic"],
            cwd=REPO_ROOT,
            capture_output=True,
            text=True,
        )
        if rejected.returncode == 0:
            errors.append("photonic: unsupported target was accepted")
    if errors:
        print("FAIL: targets")
        for error in errors:
            print(f"  {error}")
        return 1
    print("OK: every implemented target emits its artifact; research targets are rejected")
    return 0


if __name__ == "__main__":
    sys.exit(main())
