#!/usr/bin/env python3
"""
Validate encoding across sources and public docs.

Every .lo file, language-pack keywords.json, and public Markdown/HTML
document must:

- decode as strict UTF-8;
- start without a byte-order mark (the lexer rejects a leading BOM);
- contain no common mojibake signatures (UTF-8 text decoded as cp1252).

The mojibake list is intentionally limited to sequences that do not occur in
normal English, Romanian, French, Arabic, or Chinese prose.
"""
import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
EXCLUDED_DIRS = {".git", "target", "node_modules"}
PATTERNS = ("*.lo", "keywords.json", "*.md", "*.html")

# UTF-8 bytes decoded as cp1252/latin-1. Each pair is a known bad sequence,
# not a blanket match on a single accented letter.
MOJIBAKE_PAIRS = (
    "\u00c3\u00a9", "\u00c3\u00a8", "\u00c3\u00aa", "\u00c3\u00ab",
    "\u00c3\u00a0", "\u00c3\u00a2", "\u00c3\u00a4", "\u00c3\u00a7",
    "\u00c3\u00ae", "\u00c3\u00af", "\u00c3\u00b4", "\u00c3\u00b9",
    "\u00c3\u00bb", "\u00c3\u00bc", "\u00c3\u00bd", "\u00c3\u0178",
    "\u00c2\u00a0", "\u00c2\u00a9", "\u00c2\u00ae", "\u00c2\u00b0",
    "\u00c2\u00b7", "\u00c2\u00bd",
    "\u00e2\u20ac\u2122", "\u00e2\u20ac\u0153", "\u00e2\u20ac\u009d",
    "\u00e2\u20ac\u201c", "\u00e2\u20ac\u201d", "\u00e2\u20ac\u00a6",
    "\u00e2\u20ac\u00a2", "\u00e2\u20ac\u00a0",
    "\u00c5\u00a1", "\u00c5\u00a3", "\u00c5\u00a5", "\u00c5\u00a7",
    "\u00c5\u00a9", "\u00c5\u00aa", "\u00c5\u00ae", "\u00c5\u00b0",
    "\u00c5\u00b1", "\u00c5\u00b2", "\u00c5\u00b3", "\u00c5\u00b4",
    "\u00c5\u00b5", "\u00c5\u00b6", "\u00c5\u00b7", "\u00c5\u00b8",
    "\u00c5\u00b9", "\u00c5\u00ba", "\u00c5\u00bb", "\u00c5\u00bc",
    "\u00c5\u00bd", "\u00c5\u00be", "\u00c5\u00bf",
    "\u00c4\u0192", "\u00c4\u2026", "\u00c4\u2020", "\u00c4\u2021",
    "\u00c4\u02c6", "\u00c4\u2030", "\u00c4\u0160", "\u00c4\u2039",
    "\u00c4\u0152", "\u00c4\u017d", "\u00c4\u2018", "\u00c4\u2019",
    "\u00c4\u201c", "\u00c4\u201d", "\u00c4\u2022", "\u00c4\u2013",
    "\u00c4\u2014", "\u00c4\u02dc", "\u00c4\u2122", "\u00c4\u0161",
    "\u00c4\u203a", "\u00c4\u0153", "\u00c4\u017e", "\u00c4\u0178",
    "\u00c8\u2122", "\u00c8\u203a", "\u00c8\u02dc", "\u00c8\u0153",
    "\u00c8\u017d", "\u00c8\u2018", "\u00c8\u2019", "\u00c8\u201c",
    "\u00c8\u201d", "\u00c8\u2022", "\u00c8\u2013", "\u00c8\u2014",
    "\u00ef\u00bb\u00bf", "\ufffd",
)


def iter_files():
    """Yield each checked file once, skipping build and VCS directories."""
    seen = set()
    for pattern in PATTERNS:
        for path in REPO_ROOT.rglob(pattern):
            if any(part in EXCLUDED_DIRS for part in path.parts):
                continue
            key = path.resolve()
            if key in seen:
                continue
            seen.add(key)
            yield path


def check_file(path: Path) -> list:
    """Return encoding errors for one file."""
    errors = []
    data = path.read_bytes()
    if data.startswith(b"\xef\xbb\xbf"):
        errors.append(f"{path}: starts with a UTF-8 BOM (save without BOM)")

    try:
        text = data.decode("utf-8")
    except UnicodeDecodeError as e:
        errors.append(f"{path}: UTF-8 decode error: {e}")
        return errors

    for lineno, line in enumerate(text.splitlines(), 1):
        for pair in MOJIBAKE_PAIRS:
            if pair in line:
                errors.append(
                    f"{path}:{lineno}: mojibake signature {ascii(pair)} in "
                    f"{ascii(line[:100])}"
                )
                break

    return errors


def main():
    errors = []
    checked = 0

    for path in sorted(iter_files()):
        errors.extend(check_file(path))
        checked += 1

    if errors:
        print(f"FAIL: {len(errors)} encoding error(s) in {checked} files:")
        for error in errors:
            print(f"  {error}")
        return 1

    print(f"OK: All {checked} files are valid UTF-8 without BOM or mojibake")
    return 0


if __name__ == "__main__":
    sys.exit(main())
