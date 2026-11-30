#!/usr/bin/env bash
# Conformance gate (CONV-040)
# Runs the conformance test suite and verifies all "pass" prefixes.

set -euo pipefail

echo "=== Lingua Omnibus Conformance Gate ==="

REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
LOC="$REPO_ROOT/impl/loc/target/release/loc"

if [ ! -x "$LOC" ]; then
    echo "Building loc..."
    (cd "$REPO_ROOT/impl/loc" && cargo build --release)
fi

FAIL=0
for f in $(find "$REPO_ROOT/tests/conformance" -name '*.lo' | sort); do
    if ! "$LOC" check "$f" >/dev/null 2>&1; then
        echo "FAIL: $f"
        FAIL=1
    fi
done

# Negative tests: must fail
for f in $(find "$REPO_ROOT/tests/negative" -name '*.lo' 2>/dev/null | sort); do
    if "$LOC" check "$f" >/dev/null 2>&1; then
        echo "UNEXPECTED PASS: $f"
        FAIL=1
    fi
done

if [ "$FAIL" -ne 0 ]; then
    echo "=== Conformance gate FAILED ==="
    exit 1
fi

echo "=== Conformance gate complete ==="