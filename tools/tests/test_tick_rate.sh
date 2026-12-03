#!/usr/bin/env bash
# Builds and runs test_tick_rate.c against port/kz1hd/tick_rate.h, as the US and as the EU edition.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
out=$(mktemp -d); trap 'rm -rf "$out"' EXIT
# once per edition: the five factor sites go through KZ_GA (edition.h)
for eu in 0 1; do
  "${CC:-cc}" -std=c99 -O1 -UNDEBUG -Wall -Werror -DKZ_EDITION_EU=$eu -I "$ROOT/port/kz1hd" "$ROOT/tools/tests/test_tick_rate.c" -o "$out/t$eu"
  timeout 120 "$out/t$eu"
done
