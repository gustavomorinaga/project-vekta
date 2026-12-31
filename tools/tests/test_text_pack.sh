#!/usr/bin/env bash
# Builds and runs test_text_pack.cpp against port/kz1hd/text_pack.h, with the address sanitizer: the files are the
# player's (no game data).
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
out=$(mktemp -d); trap 'rm -rf "$out"' EXIT
"${CXX:-c++}" -std=c++17 -O1 -g -fsanitize=address,undefined -fno-sanitize-recover=all -UNDEBUG -Wall -Werror \
    -I "$ROOT/port/kz1hd" "$ROOT/tools/tests/test_text_pack.cpp" -o "$out/t"
timeout 60 "$out/t"
