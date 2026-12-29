#!/usr/bin/env python3
"""Verify pons request parsing and response serialization (C backend)."""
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

function main() returns Unit:
    var raw = "GET /despre?lang=ro&x=1 HTTP/1.1\r\nHost: localhost\r\nAccept-Language: ro-RO\r\n\r\n"
    var req = request.parse_request(raw)
    print(req.method)
    print(req.path)
    var q = req.query
    print(q.get("lang"))
    var h = req.headers
    print(h.get("accept-language"))
    var res = response.html("<h1>Salut</h1>")
    var http = response.to_http(res)
    if contains(http, "HTTP/1.1 200 OK") then:
        print("status ok")
    if contains(http, "Content-Length: 14") then:
        print("length ok")
    if contains(http, "<h1>Salut</h1>") then:
        print("body ok")
    var name_req = request.parse_request("POST /submit HTTP/1.1\r\nContent-Type: application/x-www-form-urlencoded\r\n\r\nname=Ana&age=30")
    print(request.form_value(name_req, "name"))
    var age_req = request.parse_request("POST /submit HTTP/1.1\r\nContent-Type: application/x-www-form-urlencoded\r\n\r\nname=Ana&age=30")
    print(request.form_value(age_req, "age"))
    return ()
"""

EXPECTED = ["GET", "/despre", "ro", "ro-RO", "status ok", "length ok", "body ok", "Ana", "30"]


def main() -> int:
    if not LOC.exists():
        print(f"warning: {LOC} missing; skipping pons HTTP check")
        return 0
    with tempfile.TemporaryDirectory(prefix="lo-pons-http-") as tmp:
        directory = Path(tmp)
        for name in ("request.lo", "response.lo"):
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
    print("OK: pons parses requests and serializes responses")
    return 0


if __name__ == "__main__":
    sys.exit(main())
