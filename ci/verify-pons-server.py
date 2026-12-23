#!/usr/bin/env python3
"""End-to-end check for the runnable pons core: a real HTTP server.

Starts the example, sends two requests with explicit Accept-Language headers,
checks the multilingual responses, and waits for the server to exit after
serving its two requests.
"""
import subprocess
import sys
import time
import urllib.request
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
LOC = REPO_ROOT / "impl" / "target" / "release" / "loc.exe"
if not LOC.exists():
    LOC = REPO_ROOT / "impl" / "target" / "release" / "loc"
SERVER = REPO_ROOT / "packages" / "pons" / "examples" / "server" / "main.lo"
PORT = 8099


def fetch(path: str, language: str) -> str:
    request = urllib.request.Request(
        f"http://127.0.0.1:{PORT}{path}",
        headers={"Accept-Language": language},
    )
    with urllib.request.urlopen(request, timeout=10) as response:
        return response.read().decode("utf-8")


def main() -> int:
    if not LOC.exists():
        print(f"warning: {LOC} missing; skipping pons server check")
        return 0
    process = subprocess.Popen(
        [str(LOC), "run", str(SERVER)],
        cwd=REPO_ROOT,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    try:
        # The server prints without flushing to a pipe, so poll the port
        # instead of stdout. A plain connect is not enough (the server would
        # block reading), so give the compiler time to finish.
        time.sleep(6)
        english = fetch("/", "en-US")
        romanian = fetch("/despre", "ro-RO")
        errors = []
        if "Hello, world!" not in english:
            errors.append(f"expected the English home page, got {english!r}")
        if "Despre pons" not in romanian:
            errors.append(f"expected the Romanian about page, got {romanian!r}")
        code = process.wait(timeout=20)
        if code != 0:
            errors.append(f"server exited with {code}")
        if errors:
            print("FAIL: pons server")
            for error in errors:
                print(f"  {error}")
            return 1
        print("OK: pons server answered / (en) and /despre (ro) over TCP")
        return 0
    finally:
        if process.poll() is None:
            process.kill()


if __name__ == "__main__":
    sys.exit(main())
