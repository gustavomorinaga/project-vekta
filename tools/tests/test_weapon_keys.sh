#!/usr/bin/env bash
# Builds and runs test_weapon_keys.cpp against port/kz1hd/weapon_keys.h.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
out=$(mktemp -d); trap 'rm -rf "$out"' EXIT
"${CXX:-c++}" -std=c++17 -O1 -UNDEBUG -Wall -Werror -I "$ROOT/port/kz1hd" "$ROOT/tools/tests/test_weapon_keys.cpp" -o "$out/t"
timeout 60 "$out/t"
