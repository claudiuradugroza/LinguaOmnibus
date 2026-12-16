#!/usr/bin/env python3
"""
P1: Cross-language AST parity demonstration.
Runs `loc dump-ast --canonical` on the same program written in different
languages, normalizes identifiers (function/param/variable names -> symbol_N),
and compares SHA-256 hashes. If hashes match, the AST structure is identical
regardless of source language.
"""
import hashlib
import json
import re
import subprocess
import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent.parent
LOC = REPO_ROOT / "impl" / "target" / "release" / "loc.exe"

def dump_ast_canonical(path: Path) -> str:
    """Run `loc dump-ast --canonical` and return raw JSON string."""
    result = subprocess.run(
        [str(LOC), "dump-ast", "--canonical", str(path)],
        capture_output=True,
        timeout=30,
    )
    if result.returncode != 0:
        raise RuntimeError(f"loc dump-ast failed for {path}: {result.stderr.decode('utf-8', 'replace')}")
    return result.stdout.decode("utf-8")

def canonicalize_names(json_text: str) -> str:
    """
    Replace all identifier names and string literals with canonical tokens
    so that translated programs produce identical JSON.
    Handles: function names, param names, variable names, ident names,
    and string literal values.
    """
    sym_counter = [0]
    str_counter = [0]
    sym_map = {}
    str_map = {}

    def canon(name: str) -> str:
        if name not in sym_map:
            sym_counter[0] += 1
            sym_map[name] = f"symbol_{sym_counter[0]}"
        return sym_map[name]

    def canon_str(s: str) -> str:
        str_counter[0] += 1
        return f"STR_{str_counter[0]}"

    # Replace all "name":"<value>" occurrences in JSON (identifiers)
    def repl_ident(m):
        return f'"name":"{canon(m.group(1))}"'

    # Replace all "lit_kind":"string","value":"<text>" occurrences (string literals)
    def repl_str(m):
        return f'"value":"{canon_str(m.group(1))}"'

    text = re.sub(r'"name":"([^"]*)"', repl_ident, json_text)
    text = re.sub(r'"lit_kind":"string","value":"([^"]*)"', repl_str, text)
    # Canonicalize lingua_meta.pack value
    text = re.sub(r'"pack":"([^"]*)"', r'"pack":"symbol_lang"', text)
    return text

def main():
    files = [
        Path("tests/parity/hello-en.lo"),
        Path("tests/parity/hello-ro.lo"),
        Path("tests/parity/hello-fr.lo"),
        Path("tests/parity/hello-de.lo"),
        Path("tests/parity/hello-ja.lo"),
        Path("tests/parity/hello-es.lo"),
        Path("tests/parity/hello-ru.lo"),
    ]

    hashes = {}
    for f in files:
        full = REPO_ROOT / f
        rel = f
        raw = dump_ast_canonical(full)
        canon = canonicalize_names(raw)
        h = hashlib.sha256(canon.encode("utf-8")).hexdigest()
        hashes[str(rel)] = h
        print(f"{rel}: {h}")

    # Check all equal
    values = list(hashes.values())
    if all(h == values[0] for h in values):
        print("\nOK: All language variants produce identical canonical AST!")
        return 0
    else:
        print("\nFAIL: AST hashes differ between languages!")
        return 1

if __name__ == "__main__":
    sys.exit(main())
