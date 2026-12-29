#!/usr/bin/env python3
"""Verify the pure pons core helpers: routing, language negotiation,
HTML escaping and validation (C backend)."""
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
import router
import html
import validate
import response
import i18n
import json

function main() returns Unit:
    print(match_path("/users/{id}", "/users/42"))
    print(match_path("/users/{id}", "/users"))
    print(match_path("/about", "/about"))
    print(match_path("/about", "/about/x"))
    print(resolve_lang("ro-RO,ro;q=0.9,en;q=0.8", "en"))
    print(resolve_lang("", "en"))
    print(resolve_lang("*", "fr"))
    print(escape("<a href=\"x\">&'"))
    print(is_valid_email("ana@example.com"))
    print(is_valid_email("ana.example.com"))
    print(is_valid_email("a@b"))
    print(is_valid_email("a@b.co"))
    var vars = Map::new()
    vars.insert("name", "Ana & <b>")
    print(render_template("<p>Hello {{name}}</p>{{missing}}", vars))
    var catalog = new_i18n("en")
    catalog = add_message(catalog, "hello", "Hello")
    print(translate(catalog, "hello"))
    var missing_catalog = new_i18n("en")
    print(translate(missing_catalog, "missing"))
    var loaded = new_i18n("en")
    loaded = load_messages(loaded, "{\"a\": \"A\", \"b\": \"B\"}")
    print(translate(loaded, "a"))
    return ()
"""

EXPECTED = [
    "1",
    "0",
    "1",
    "0",
    "ro",
    "en",
    "fr",
    "&lt;a href=&quot;x&quot;&gt;&amp;&#39;",
    "1",
    "0",
    "0",
    "1",
    "<p>Hello Ana &amp; &lt;b&gt;</p>{{missing}}",
    "Hello",
    "missing",
    "A",
]


def main() -> int:
    if not LOC.exists():
        print(f"warning: {LOC} missing; skipping pons core check")
        return 0
    with tempfile.TemporaryDirectory(prefix="lo-pons-core-") as tmp:
        directory = Path(tmp)
        for name in ("router.lo", "response.lo", "html.lo", "validate.lo", "i18n.lo", "json.lo"):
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
    print("OK: pons routing, language negotiation, escaping and validation")
    return 0


if __name__ == "__main__":
    sys.exit(main())
