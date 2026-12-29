#!/usr/bin/env bash
# Builds and runs test_sprint_toggle.c against port/kz1hd/sprint_toggle.h.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
out=$(mktemp -d); trap 'rm -rf "$out"' EXIT
"${CC:-cc}" -std=c11 -O1 -UNDEBUG -Wall -Werror -I "$ROOT/port/kz1hd" "$ROOT/tools/tests/test_sprint_toggle.c" -o "$out/t"
timeout 60 "$out/t"
