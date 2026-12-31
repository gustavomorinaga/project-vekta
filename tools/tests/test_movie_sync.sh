#!/usr/bin/env bash
# Builds and runs test_movie_sync.c against port/kz1hd/movie_sync.h.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
out=$(mktemp -d); trap 'rm -rf "$out"' EXIT
"${CC:-cc}" -std=c99 -O1 -UNDEBUG -Wall -Werror -I "$ROOT/port/kz1hd" "$ROOT/tools/tests/test_movie_sync.c" -o "$out/t"
timeout 60 "$out/t"
