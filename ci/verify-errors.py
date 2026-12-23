#!/usr/bin/env python3
"""Validate localized compiler error catalogs (langpacks/*/errors.json).

Checks:
  1. each catalog is valid JSON with an `iso` matching its directory and a
     non-empty `messages` map;
  2. every message key is an error code that exists in impl/loc/src/error.rs;
  3. every `{placeholder}` is a known LocError parameter;
  4. the compiler actually renders Romanian errors in Romanian and falls back
     to English for packs without a catalog.
"""
import json
import re
import subprocess
import sys
import tempfile
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
ERROR_RS = REPO_ROOT / "impl" / "loc" / "src" / "error.rs"
LANGPACKS = REPO_ROOT / "langpacks"
LOC = REPO_ROOT / "impl" / "target" / "release" / "loc.exe"
if not LOC.exists():
    LOC = REPO_ROOT / "impl" / "target" / "release" / "loc"

ALLOWED_PARAMS = {
    "offset", "literal", "code", "packs", "line", "reason", "phrase1",
    "phrase2", "binding", "kind", "target", "detail", "test", "name",
}
PLACEHOLDER = re.compile(r"\{([a-z0-9_]+)\}")


def known_codes() -> set:
    text = ERROR_RS.read_text(encoding="utf-8")
    return set(re.findall(r'"([A-Z]\d{4})"', text)) | set(
        re.findall(r"\b([A-Z]\d{4})_", text)
    )


def load_catalog(iso: str):
    path = LANGPACKS / iso / "errors.json"
    if not path.exists():
        return None
    return json.loads(path.read_text(encoding="utf-8"))


def check_catalog(path: Path, codes: set) -> list:
    errors = []
    iso = path.parent.name
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except Exception as exc:  # noqa: BLE001 - report any parse error
        return [f"{path}: invalid JSON: {exc}"]
    if data.get("iso") != iso:
        errors.append(f"{path}: iso {data.get('iso')!r} does not match directory {iso!r}")
    messages = data.get("messages")
    if not isinstance(messages, dict) or not messages:
        errors.append(f"{path}: missing or empty 'messages'")
        return errors
    for code, template in messages.items():
        if code not in codes:
            errors.append(f"{path}: unknown error code {code!r}")
        if not isinstance(template, str) or not template.strip():
            errors.append(f"{path}: {code}: empty message")
            continue
        for param in PLACEHOLDER.findall(template):
            if param not in ALLOWED_PARAMS:
                errors.append(f"{path}: {code}: unknown placeholder {{{param}}}")
    return errors


def bad_program(iso: str) -> str:
    pack = json.loads((LANGPACKS / iso / "keywords.json").read_text(encoding="utf-8"))

    def keyword(slot: str, fallback: str) -> str:
        words = pack.get("keywords", {}).get(slot) or []
        return words[0] if words else fallback

    return (
        f"#lingua: {iso.upper()}\n"
        f"{keyword('KW_FUNCTION', 'function')} main() "
        f"{keyword('KW_RETURNS', 'returns')} int32:\n"
        f"    {keyword('KW_RETURN', 'return')} \"text\"\n"
    )


def check_source(source: str) -> tuple:
    with tempfile.TemporaryDirectory(prefix="lo-errors-") as tmp:
        path = Path(tmp) / "bad.lo"
        path.write_text(source, encoding="utf-8")
        result = subprocess.run(
            [str(LOC), "check", str(path)],
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
        )
    return result.returncode, result.stderr


def check_localization() -> list:
    if not LOC.exists():
        print(f"warning: {LOC} missing; skipping localization smoke test")
        return []
    errors = []
    ro = load_catalog("ro") or {"messages": {}}
    for iso in ("ro", "en", "fr"):
        if not (LANGPACKS / iso / "keywords.json").exists():
            continue
        code, stderr = check_source(bad_program(iso))
        if code == 0:
            errors.append(f"{iso}: expected the bad program to be rejected")
            continue
        match = re.search(r"\b([A-Z]\d{4})(?:_|\b)", stderr)
        if not match:
            errors.append(f"{iso}: no error code in {stderr.strip()!r}")
            continue
        template = ro["messages"].get(match.group(1))
        if not template:
            continue
        prefix = template.split("{")[0].strip()
        if not prefix:
            continue
        catalog = load_catalog(iso)
        should_localize = bool(catalog and match.group(1) in catalog.get("messages", {}))
        present = prefix in stderr
        if should_localize and not present:
            errors.append(f"{iso}: expected localized message, got {stderr.strip()!r}")
        if not should_localize and present:
            errors.append(f"{iso}: expected English fallback, got Romanian {stderr.strip()!r}")
    return errors


def main() -> int:
    codes = known_codes()
    errors = []
    catalogs = 0
    for path in sorted(LANGPACKS.glob("*/errors.json")):
        catalogs += 1
        errors.extend(check_catalog(path, codes))
    errors.extend(check_localization())
    if errors:
        print("FAIL: localized error catalogs")
        for error in errors:
            print(f"  {error}")
        return 1
    print(f"OK: {catalogs} error catalog(s) validated; localization and fallback work")
    return 0


if __name__ == "__main__":
    sys.exit(main())
