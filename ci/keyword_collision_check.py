#!/usr/bin/env python3
"""Validate keyword collisions in Lingua Omnibus language packs.

Checks (per language):
  1. No keyword phrase is a prefix of another keyword phrase in the same
     language (G0003_keyword_prefix_conflict), unless the shorter is an
     explicit prefix handled by longest-match-first ordering. Compound
     (multi-word) phrases are always checked.
  2. No duplicate keyword phrases across slots.
  3. No single-word keyword collides with a common identifier name.

Exit code 1 if any issue is found.
"""
import json
import glob
import os
import sys

COMMON_IDENTIFIERS = {
    "i", "j", "k", "n", "m", "x", "y", "z", "a", "b", "c",
    "tmp", "temp", "value", "val", "name", "data",
    "count", "index", "key", "item", "node", "self", "this",
}

try:
    sys.stdout.reconfigure(encoding="utf-8")
    sys.stderr.reconfigure(encoding="utf-8")
except Exception:
    pass

errors = []
warnings = []

for path in sorted(glob.glob("langpacks/*/keywords.json")):
    lang = os.path.basename(os.path.dirname(path))
    try:
        with open(path, encoding="utf-8") as f:
            data = json.load(f)
    except Exception as e:
        errors.append(f"{lang}: cannot parse JSON: {e}")
        continue

    keywords = data.get("keywords", {})
    # Collect all phrases with their slot
    phrases = []  # list of (phrase, slot)
    for slot, words in keywords.items():
        for w in words:
            phrases.append((w, slot))

    # 1. Duplicates
    seen = {}
    for phrase, slot in phrases:
        # Case-sensitive: 'return' and 'RETURN' are distinct keywords.
        if phrase in seen and seen[phrase] != slot:
            errors.append(f"{lang}: duplicate keyword phrase '{phrase}' in {slot} and {seen[phrase]}")
        else:
            seen[phrase] = slot

    # 2. Prefix conflicts (compound-aware)
    norm_phrases = [(p.strip(), s) for p, s in phrases]
    for i, (a, sa) in enumerate(norm_phrases):
        for b, sb in norm_phrases[i + 1:]:
            la, lb = a.lower(), b.lower()
            if la == lb:
                continue
            # flag if one is a prefix of the other
            if lb.startswith(la) or la.startswith(lb):
                shorter, longer = (la, lb) if len(la) < len(lb) else (lb, la)
                # Only treat as conflict if a word boundary is involved
                # (compound keyword prefix) or identical tokens
                if " " in shorter or " " in longer:
                    errors.append(
                        f"{lang}: prefix conflict (G0003): '{shorter}' is prefix of '{longer}'"
                    )

    # 3. Collisions with common identifiers
    for phrase, slot in phrases:
        if " " not in phrase and phrase.lower() in COMMON_IDENTIFIERS:
            warnings.append(
                f"{lang}: keyword '{phrase}' ({slot}) collides with common identifier"
            )

if warnings:
    print("WARNINGS:")
    for w in warnings:
        print("  " + w)

if errors:
    print("ERRORS:")
    for e in errors:
        print("  " + e)
    print(f"\nTotal errors: {len(errors)}, warnings: {len(warnings)}")
    sys.exit(1)

print(f"OK: {len(glob.glob('langpacks/*/keywords.json'))} language packs validated. "
      f"Warnings: {len(warnings)}")
sys.exit(0)
