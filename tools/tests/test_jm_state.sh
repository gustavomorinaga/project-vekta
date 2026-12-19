#!/usr/bin/env bash
# Builds and runs test_jm_state.c against port/kz1hd/native/jm_state.h (the hang report's jm_post line, #246).
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
out=$(mktemp -d); trap 'rm -rf "$out"' EXIT
"${CC:-cc}" -std=gnu17 -O1 -UNDEBUG -Wall -Werror -I "$ROOT/port/kz1hd/native" "$ROOT/tools/tests/test_jm_state.c" -o "$out/t"
timeout 60 "$out/t"
