#!/usr/bin/env bash
# Builds and runs test_subtitle_pack.c against port/kz1hd/subtitle_pack.h, with the address sanitizer: the file is
# the player's, so no row may read or write outside it.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
out=$(mktemp -d); trap 'rm -rf "$out"' EXIT
"${CC:-cc}" -std=c99 -O1 -g -fsanitize=address,undefined -fno-sanitize-recover=all -UNDEBUG -Wall -Werror \
    -I "$ROOT/port/kz1hd" "$ROOT/tools/tests/test_subtitle_pack.c" -o "$out/t"
timeout 60 "$out/t"
