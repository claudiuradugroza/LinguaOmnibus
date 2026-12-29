#!/usr/bin/env python3
"""Verify pons cookie-backed sessions and header serialization (C backend)."""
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

DRIVER = r"""#lingua: EN
import request
import response
import session

function main() returns Unit:
    var raw = "GET / HTTP/1.1\r\nCookie: pons.lang=ro; theme=dark\r\n\r\n"
    var req = request.parse_request(raw)
    var lang = session.session_get(req, "lang")
    print(lang)
    var res = response.html("hi")
    res = session.session_set(res, "user", "vemeth")
    var http = response.to_http(res)
    if contains(http, "Set-Cookie: pons.user=vemeth") then:
        print("cookie ok")
    if contains(http, "Content-Length: 2") then:
        print("length ok")
    return ()
"""

EXPECTED = ["ro", "cookie ok", "length ok"]


def main() -> int:
    if not LOC.exists():
        print(f"warning: {LOC} missing; skipping pons session check")
        return 0
    with tempfile.TemporaryDirectory(prefix="lo-pons-session-") as tmp:
        directory = Path(tmp)
        for name in ("request.lo", "response.lo", "session.lo"):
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
    print("OK: pons sessions read and write cookies through real headers")
    return 0


if __name__ == "__main__":
    sys.exit(main())
