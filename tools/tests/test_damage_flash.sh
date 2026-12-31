#!/usr/bin/env bash
# Builds and runs test_damage_flash.c against port/kz1hd/damage_flash.h, for both editions.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
out=$(mktemp -d); trap 'rm -rf "$out"' EXIT
for eu in 0 1; do
    "${CC:-cc}" -std=c99 -O1 -UNDEBUG -Wall -Werror -DKZ_EDITION_EU=$eu -I "$ROOT/port/kz1hd" "$ROOT/tools/tests/test_damage_flash.c" -o "$out/t"
    timeout 60 "$out/t"
done
