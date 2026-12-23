#!/usr/bin/env python3
"""Verify the pons ORM-lite over LinguaDB (C backend)."""
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
LOC = REPO_ROOT / "impl" / "target" / "release" / "loc.exe"
if not LOC.exists():
    LOC = REPO_ROOT / "impl" / "target" / "release" / "loc"
SRC = REPO_ROOT / "packages" / "pons" / "src"

DRIVER = """#lingua: EN
import db

function main() returns Unit with [DATABASE]:
    var created = db.orm_create("visitors")
    var record = Map::new()
    record.insert("name", "Ana")
    record.insert("email", "ana@example.com")
    var saved = db.orm_insert("visitors", "1", record)
    var loaded = db.orm_find("visitors", "1")
    print(loaded.get("name"))
    print(loaded.get("email"))
    print(db.orm_exists("visitors", "1"))
    var updated = Map::new()
    updated.insert("name", "Ana Pop")
    db.orm_update("visitors", "1", updated)
    var reloaded = db.orm_find("visitors", "1")
    print(reloaded.get("name"))
    print(db.orm_remove("visitors", "1"))
    print(db.orm_exists("visitors", "1"))
    return ()
"""

EXPECTED = ["Ana", "ana@example.com", "1", "Ana Pop", "1", "0"]


def main() -> int:
    if not LOC.exists():
        print(f"warning: {LOC} missing; skipping pons ORM check")
        return 0
    with tempfile.TemporaryDirectory(prefix="lo-pons-orm-") as tmp:
        directory = Path(tmp)
        shutil.copy(SRC / "db.lo", directory / "db.lo")
        (directory / "main.lo").write_text(DRIVER, encoding="utf-8")
        result = subprocess.run(
            [str(LOC), "run", str(directory / "main.lo")],
            cwd=REPO_ROOT,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=120,
        )
    if result.returncode != 0:
        print(f"FAIL: loc run failed: {result.stderr.strip()}")
        return 1
    lines = [line for line in result.stdout.splitlines() if line.strip()]
    if lines != EXPECTED:
        print(f"FAIL: expected {EXPECTED}, got {lines}")
        return 1
    print("OK: pons ORM stores, loads, updates and removes records")
    return 0


if __name__ == "__main__":
    sys.exit(main())
