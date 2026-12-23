#!/usr/bin/env python3
"""Verify pons middleware composition (C backend)."""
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
import request
import response
import middleware

function index(req: Request) returns Response:
    return response.html("<h1>hi</h1>")

function main() returns Unit:
    var raw = "GET / HTTP/1.1\\r\\n\\r\\n"
    var req = request.parse_request(raw)
    var logged = middleware.with_logging(index)
    var decorated = middleware.with_header(logged, "X-Pons", "1")
    var res = decorated(req)
    print(res.body)
    var headers = res.headers
    print(headers.get("X-Pons"))
    return ()
"""

EXPECTED = ["[pons] request", "<h1>hi</h1>", "1"]


def main() -> int:
    if not LOC.exists():
        print(f"warning: {LOC} missing; skipping pons middleware check")
        return 0
    with tempfile.TemporaryDirectory(prefix="lo-pons-mw-") as tmp:
        directory = Path(tmp)
        for name in ("request.lo", "response.lo", "middleware.lo"):
            shutil.copy(SRC / name, directory / name)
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
    print("OK: pons middleware wraps handlers and composes")
    return 0


if __name__ == "__main__":
    sys.exit(main())
