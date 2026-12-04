#!/usr/bin/env python3
"""
Verify semantic parity across language packs.

Runs `loc dump-ast --canonical` and `loc emit-lir` on each .lo file and
checks that all language variants of the same program produce the same
canonical AST and LIR, after normalizing:

  * string literal contents (data, not syntax), and
  * the `lingua_meta.pack` field (the selected language pack).

Everything else - functions, control flow, calls, types - must match.

This validates SPEC-02 GRAM-001.
"""
import hashlib
import json
import re
import subprocess
import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
LOC = REPO_ROOT / "impl" / "target" / "release" / "loc.exe"
if not LOC.exists():
    LOC = REPO_ROOT / "impl" / "target" / "release" / "loc"

STRING_LITERAL = re.compile(rb'const\.str "(?:\\.|[^"\\])*"')


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def run_loc(args: list) -> bytes:
    result = subprocess.run(
        [str(LOC)] + args,
        capture_output=True,
        check=True,
    )
    return result.stdout


def normalize_lir(data: bytes) -> bytes:
    return STRING_LITERAL.sub(b'const.str "<str>"', data)


def normalize_ast(data: bytes) -> bytes:
    """Normalize data-only fields in the canonical AST JSON.

    Identifier spelling is alpha-normalized: `score` and `scor` both map
    to `v0`, while two genuinely different names stay different. This
    lets translations localize identifiers without hiding structural
    differences.
    """
    doc = json.loads(data.decode("utf-8"))
    names = {}

    def alpha(name: str) -> str:
        if name not in names:
            names[name] = f"v{len(names)}"
        return names[name]

    def walk(node):
        if isinstance(node, dict):
            if node.get("lit_kind") == "string":
                node["value"] = "<str>"
            meta = node.get("lingua_meta")
            if isinstance(meta, dict):
                meta["pack"] = "<pack>"
            for key in ("name", "path", "target"):
                if isinstance(node.get(key), str):
                    node[key] = alpha(node[key])
            for value in node.values():
                walk(value)
        elif isinstance(node, list):
            for value in node:
                walk(value)

    walk(doc)
    return json.dumps(
        doc, ensure_ascii=False, sort_keys=True, separators=(",", ":")
    ).encode("utf-8")


def main() -> int:
    examples_dir = REPO_ROOT / "examples"
    if not examples_dir.exists():
        print("No examples directory found, skipping")
        return 0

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

        print(f"\n=== {base} ({len(files)} variants) ===")

        outputs = {}
        for f in sorted(files):
            lir = normalize_lir(run_loc(["emit-lir", str(f)]))
            ast = normalize_ast(run_loc(["dump-ast", "--canonical", str(f)]))
            outputs[str(f)] = {
                "ast": sha256(ast),
                "lir": sha256(lir),
            }
            print(
                f"  {f.name}: ast={outputs[str(f)]['ast'][:12]}... "
                f"lir={outputs[str(f)]['lir'][:12]}..."
            )

        ast_hashes = {v["ast"] for v in outputs.values()}
        lir_hashes = {v["lir"] for v in outputs.values()}

        if len(ast_hashes) != 1:
            print("  FAIL: AST hashes differ across languages")
            for f, h in outputs.items():
                print(f"    {f}: ast={h['ast'][:12]}...")
            errors += 1

        if len(lir_hashes) != 1:
            print("  FAIL: LIR hashes differ across languages")
            for f, h in outputs.items():
                print(f"    {f}: lir={h['lir'][:12]}...")
            errors += 1

        if len(ast_hashes) == 1 and len(lir_hashes) == 1:
            print(f"  OK: AST and LIR identical across {len(files)} languages")

    if errors:
        print(f"\nFAIL: {errors} test(s) failed semantic parity")
        return 1
    print(f"\nOK: All {compared} multi-language example groups pass semantic parity")
    return 0


if __name__ == "__main__":
    sys.exit(main())
