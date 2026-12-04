#!/usr/bin/env python3
"""
Verify LIR parity across language packs.

Runs `loc emit-lir` on each .lo file and checks that the LIR output is
identical across all language variants of the same program, after
normalizing string literal *contents*.

String literals are data, not syntax: a French or Arabic hello-world may
print different text while still compiling to the same program structure.
Everything else in the LIR (functions, control flow, registers, calls)
must match byte-for-byte.

This validates SPEC-02 GRAM-001: same AST shape produces identical LIR.
"""
import hashlib
import re
import subprocess
import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
LOC = REPO_ROOT / "impl" / "target" / "release" / "loc.exe"
if not LOC.exists():
    LOC = REPO_ROOT / "impl" / "target" / "release" / "loc"

# Matches `const.str "..."`, including escaped quotes and backslashes.
STRING_LITERAL = re.compile(rb'const\.str "(?:\\.|[^"\\])*"')


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def normalize_lir(data: bytes) -> bytes:
    """Replace string literal contents with a stable placeholder."""
    return STRING_LITERAL.sub(b'const.str "<str>"', data)


def emit_lir(file_path: Path) -> bytes:
    result = subprocess.run(
        [str(LOC), "emit-lir", str(file_path)],
        capture_output=True,
        check=True,
    )
    return result.stdout


def main() -> int:
    examples_dir = REPO_ROOT / "examples"
    if not examples_dir.exists():
        print("No examples directory found, skipping")
        return 0

    # Group files by stem, dropping the trailing language suffix.
    groups = {}
    for f in examples_dir.rglob("*.lo"):
        stem = f.stem
        base = stem.rsplit("-", 1)[0] if "-" in stem else stem
        groups.setdefault(base, []).append(f)

    errors = 0
    compared = 0
    for base, files in sorted(groups.items()):
        if len(files) < 2:
            continue
        compared += 1

        hashes = {}
        for f in sorted(files):
            lir = normalize_lir(emit_lir(f))
            h = sha256(lir)
            hashes[str(f)] = h
            print(f"  {f.relative_to(REPO_ROOT)}: {h}")

        unique = set(hashes.values())
        if len(unique) != 1:
            print(f"  FAIL: {base} has {len(unique)} different LIR hashes:")
            for f, h in hashes.items():
                print(f"    {f}: {h}")
            errors += 1
        else:
            print(f"  OK: {base} - all {len(files)} variants produce identical LIR")

    if errors:
        print(f"\nFAIL: {errors} example group(s) have non-identical LIR")
        return 1
    print(f"\nOK: All {compared} multi-language example groups have identical LIR")
    return 0


if __name__ == "__main__":
    sys.exit(main())
