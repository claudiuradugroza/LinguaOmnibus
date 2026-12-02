#!/usr/bin/env bash
# Validate keyword collisions in Lingua Omnibus language packs.
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$REPO_ROOT"

if command -v python3 >/dev/null 2>&1; then
    python3 ci/keyword_collision_check.py
elif command -v python >/dev/null 2>&1; then
    python ci/keyword_collision_check.py
else
    echo "python not found" >&2
    exit 1
fi
