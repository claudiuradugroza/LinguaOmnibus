#!/usr/bin/env python3
"""End-to-end check for a real pons application over TCP."""
import subprocess
import sys
import time
import urllib.error
import urllib.request
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
LOC = REPO_ROOT / "impl" / "target" / "release" / "loc.exe"
if not LOC.exists():
    LOC = REPO_ROOT / "impl" / "target" / "release" / "loc"
APP = REPO_ROOT / "packages" / "pons" / "examples" / "app" / "main.lo"
PORT = 8098


def fetch(path: str, cookie: str = "") -> tuple:
    headers = {}
    if cookie:
        headers["Cookie"] = cookie
    request = urllib.request.Request(f"http://127.0.0.1:{PORT}{path}", headers=headers)
    with urllib.request.urlopen(request, timeout=10) as response:
        return response.read().decode("utf-8"), dict(response.headers)


def main() -> int:
    if not LOC.exists():
        print(f"warning: {LOC} missing; skipping pons app check")
        return 0
    process = subprocess.Popen(
        [str(LOC), "run", str(APP)],
        cwd=REPO_ROOT,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    try:
        time.sleep(6)
        english, english_headers = fetch("/")
        romanian, _ = fetch("/", cookie="pons.lang=ro")
        about, about_headers = fetch("/about")
        hello, _ = fetch("/hello/Ana")
        api, api_headers = fetch("/api")
        code = process.wait(timeout=30)
        errors = []
        if "Hello from pons" not in english:
            errors.append(f"expected the English home page, got {english!r}")
        if "Salut de la pons" not in romanian:
            errors.append(f"expected the Romanian home page, got {romanian!r}")
        if "About pons" not in about:
            errors.append(f"expected the about page, got {about!r}")
        if "Hello Ana" not in hello:
            errors.append(f"expected the path parameter to be routed, got {hello!r}")
        if "application/json" not in (api_headers.get("Content-Type") or ""):
            errors.append(f"expected a JSON content type, got {api_headers}")
        if english_headers.get("X-Pons") != "app":
            errors.append(f"missing X-Pons middleware header: {english_headers}")
        if "pons.seen=1" not in (english_headers.get("Set-Cookie") or ""):
            errors.append(f"missing session cookie: {english_headers}")
        if code != 0:
            errors.append(f"server exited with {code}")
        if errors:
            print("FAIL: pons app")
            for error in errors:
                print(f"  {error}")
            return 1
        print("OK: pons app routed, negotiated language, ran middleware and set a session cookie")
        return 0
    finally:
        if process.poll() is None:
            process.kill()


if __name__ == "__main__":
    sys.exit(main())
