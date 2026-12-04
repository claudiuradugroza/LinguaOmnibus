#!/usr/bin/env python3
"""
Validate UTF-8 encoding in all .lo and keywords.json files.

Ensures all language pack files and example files are valid UTF-8,
which is required for correct multi-language support.
"""
import json
import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent

def check_file(path: Path) -> list:
    """Check if a file is valid UTF-8. Returns list of error messages."""
    errors = []
    try:
        with open(path, "r", encoding="utf-8") as f:
            f.read()
    except UnicodeDecodeError as e:
        errors.append(f"{path}: UTF-8 decode error: {e}")
    return errors

def main():
    errors = []
    checked = 0

    # Check all .lo files
    for f in REPO_ROOT.rglob("*.lo"):
        errs = check_file(f)
        if errs:
            errors.extend(errs)
        checked += 1

    # Check all keywords.json files
    for f in REPO_ROOT.rglob("keywords.json"):
        errs = check_file(f)
        if errs:
            errors.extend(errs)
        checked += 1

    if errors:
        print(f"FAIL: {len(errors)} UTF-8 encoding error(s) found:")
        for e in errors:
            print(f"  {e}")
        return 1

    print(f"OK: All {checked} files are valid UTF-8")
    return 0

if __name__ == "__main__":
    sys.exit(main())
