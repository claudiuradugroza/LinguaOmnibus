#!/usr/bin/env python3
"""
Verify backend equivalence.

Compiles the same .lo file with the C backend and the LLVM backend, runs
both binaries, and verifies that they produce the same stdout and exit
code.

Validates BACK-001 through BACK-007 for the supported core subset: both
backends must produce the same behavior for the same source program.

Examples that are interactive or long-running (HTTP servers, FFI demos)
are skipped. So are examples whose features are not implemented by both
backends. `docs/proof.md` records these gaps explicitly.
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

BACKENDS = ["c", "llvm"]
# Examples whose features are implemented by both backends. Examples that
# use features outside this subset are reported as skipped instead of
# silently passing.
SUPPORTED_STEMS = {
    "hello",
    "if-else",
    "while",
    "functions",
    "fibonacci",
    "database",
    "enums",
    "structs",
    "visitor",
    "option",
    "variables",
    "arrays",
    "borrow",
    "closure",
    "match",
    "strings",
    "generics",
    "option-try",
    "result-try",
    "quantum",
    "bell",
}
RUN_TIMEOUT = 10  # seconds


def build_and_run(file_path: Path, backend: str, workdir: Path):
    """Build a copy of `file_path` and run it. Returns (exit code, stdout)."""
    local = workdir / file_path.name
    shutil.copy2(file_path, local)

    build = subprocess.run(
        [str(LOC), "build", str(local), "--backend", backend],
        capture_output=True,
        text=True,
        timeout=120,
    )
    if build.returncode != 0:
        detail = (build.stderr or build.stdout).strip()
        raise RuntimeError(f"{backend} build failed: {detail}")

    binary = local.with_suffix(".bin")
    if not binary.exists():
        raise RuntimeError(f"{backend} build produced no binary at {binary}")

    run = subprocess.run(
        [str(binary)],
        capture_output=True,
        timeout=RUN_TIMEOUT,
    )
    return run.returncode, run.stdout


def main() -> int:
    examples_dir = REPO_ROOT / "examples"
    if not examples_dir.exists():
        print("No examples directory found, skipping")
        return 0

    errors = 0
    tested = 0
    skipped = 0

    workroot = Path(tempfile.mkdtemp(prefix="loc-backend-check-"))
    try:
        for f in sorted(examples_dir.rglob("*.lo")):
            if f.stem.rsplit("-", 1)[0] not in SUPPORTED_STEMS:
                skipped += 1
                continue

            results = {}
            for backend in BACKENDS:
                workdir = workroot / f"{f.stem}-{backend}"
                workdir.mkdir(parents=True, exist_ok=True)
                try:
                    results[backend] = build_and_run(f, backend, workdir)
                except Exception as e:
                    print(f"  FAIL: {f.name} - {backend} backend failed: {e}")
                    errors += 1

            if len(results) != len(BACKENDS):
                continue

            if len(set(results.values())) != 1:
                print(f"  FAIL: {f.name} - backends produce different output")
                for backend, (code, out) in results.items():
                    preview = out[:60].decode("utf-8", "replace")
                    print(f"    {backend}: exit={code} stdout={preview!r}")
                errors += 1
            else:
                tested += 1
                print(f"  OK: {f.name} - both backends agree")
    finally:
        shutil.rmtree(workroot, ignore_errors=True)

    if errors:
        print(f"\nFAIL: {errors} backend equivalence test(s) failed")
        return 1
    print(
        f"\nOK: {tested} example(s) produce identical output across backends"
        f" ({skipped} skipped)"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
