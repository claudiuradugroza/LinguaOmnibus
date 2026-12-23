#!/usr/bin/env python3
"""Verify the string-keyed Map runtime (C backend)."""
import subprocess
import sys
import tempfile
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
LOC = REPO_ROOT / "impl" / "target" / "release" / "loc.exe"
if not LOC.exists():
    LOC = REPO_ROOT / "impl" / "target" / "release" / "loc"

SOURCE = """#lingua: EN
function main() returns Unit:
    var m = Map::new()
    m.insert("a", "hello")
    m.insert("b", "world")
    print(m.get("a"))
    print(m.len())
    if m.contains("b") then:
        print("has b")
    m.insert("a", "updated")
    print(m.get("a"))
    print(m.remove("a"))
    print(m.contains("a"))
    return ()
"""
EXPECTED = ["hello", "2", "has b", "updated", "1", "0"]


def main() -> int:
    if not LOC.exists():
        print(f"warning: {LOC} missing; skipping map check")
        return 0
    with tempfile.TemporaryDirectory(prefix="lo-map-") as tmp:
        path = Path(tmp) / "map.lo"
        path.write_text(SOURCE, encoding="utf-8")
        result = subprocess.run(
            [str(LOC), "run", str(path)],
            cwd=REPO_ROOT,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
        )
    if result.returncode != 0:
        print(f"FAIL: loc run failed: {result.stderr.strip()}")
        return 1
    lines = [line for line in result.stdout.splitlines() if line.strip()]
    if lines != EXPECTED:
        print(f"FAIL: expected {EXPECTED}, got {lines}")
        return 1
    print("OK: Map insert/get/contains/len/remove work")
    return 0


if __name__ == "__main__":
    sys.exit(main())
