#!/usr/bin/env bash
# Builds and runs test_tick_fine.c against port/kz1hd's pc_rates.h, tick_rate.h and native_ppu/frame_wait.h.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
out=$(mktemp -d); trap 'rm -rf "$out"' EXIT
"${CC:-cc}" -std=gnu17 -O1 -UNDEBUG -Wall -Werror -I "$ROOT/port/kz1hd" -I "$ROOT/port/kz1hd/native_ppu" "$ROOT/tools/tests/test_tick_fine.c" -o "$out/t" -lm
timeout 60 "$out/t"
