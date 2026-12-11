#!/usr/bin/env bash
# Runtime smoke test for OpenArc's engines (the Chrome engine, WebKit, Ladybird) after an update.
# Usage: script/smoke_test.sh <OpenArc.app> [options]; --help lists the checks.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PYTHON="${PYTHON:-python3}"
exec "$PYTHON" -I "$SCRIPT_DIR/smoke_test.py" "$@"
