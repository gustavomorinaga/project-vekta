#!/usr/bin/env bash
# Builds and runs test_skin_sync.c against port/kz1hd/native/skin_sync.h.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
out=$(mktemp -d); trap 'rm -rf "$out"' EXIT
"${CC:-cc}" -std=gnu17 -O1 -UNDEBUG -Wall -Werror -pthread -I "$ROOT/port/kz1hd/native" "$ROOT/tools/tests/test_skin_sync.c" -o "$out/t"
timeout 60 "$out/t"
