#!/usr/bin/env python3
"""Validate the pons locale catalogs: structure, key parity, placeholders."""
import json
import re
import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
LOCALES = REPO_ROOT / "packages" / "pons" / "locales"
PLACEHOLDER = re.compile(r"\{([a-z0-9_]+)\}")


def main() -> int:
    files = sorted(LOCALES.glob("*.json"))
    if not files:
        print(f"FAIL: no locale files in {LOCALES}")
        return 1
    catalogs = {}
    errors = []
    for path in files:
        try:
            data = json.loads(path.read_text(encoding="utf-8"))
        except Exception as error:  # noqa: BLE001 - report any parse error
            errors.append(f"{path.name}: invalid JSON: {error}")
            continue
        code = path.stem
        if data.get("lang") != code:
            errors.append(f"{path.name}: lang {data.get('lang')!r} does not match filename")
        messages = data.get("messages")
        if not isinstance(messages, dict) or not messages:
            errors.append(f"{path.name}: missing or empty 'messages'")
            continue
        for key, value in messages.items():
            if not isinstance(value, str) or not value.strip():
                errors.append(f"{path.name}: {key}: empty message")
        catalogs[code] = messages

    if catalogs:
        reference_code = "en" if "en" in catalogs else sorted(catalogs)[0]
        reference = set(catalogs[reference_code])
        for code, messages in sorted(catalogs.items()):
            missing = reference - set(messages)
            extra = set(messages) - reference
            if missing:
                errors.append(f"{code}: missing keys {sorted(missing)}")
            if extra:
                errors.append(f"{code}: extra keys {sorted(extra)}")
        for key in sorted(reference):
            placeholders = {
                code: set(PLACEHOLDER.findall(catalogs[code].get(key, "")))
                for code in catalogs
                if key in catalogs[code]
            }
            values = set(frozenset(v) for v in placeholders.values())
            if len(values) > 1:
                errors.append(f"{key}: placeholder mismatch {placeholders}")

    if errors:
        print("FAIL: pons locales")
        for error in errors:
            print(f"  {error}")
        return 1
    print(f"OK: {len(catalogs)} locale catalogs share {len(catalogs.get('en', {}))} messages")
    return 0


if __name__ == "__main__":
    sys.exit(main())
