#!/usr/bin/env bash
# Builds and runs test_debug_switches.c against port/kz1hd/debug_switches.h, then checks that stubs.cpp turns
# KZ_DEBUG_MENU, cheats.cpp KZ_UNLOCK_LEVELS on (and pcoptions.cpp PAD_MOUSE_POS) with kz_switch_on (the trophy block's rule), never with a bare getenv.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
out=$(mktemp -d); trap 'rm -rf "$out"' EXIT
"${CC:-cc}" -std=c99 -O1 -UNDEBUG -Wall -Werror -I "$ROOT/port/kz1hd" "$ROOT/tools/tests/test_debug_switches.c" -o "$out/t"
timeout 60 "$out/t"
for f in "KZ_DEBUG_MENU stubs.cpp" "KZ_UNLOCK_LEVELS cheats.cpp"; do
    n=${f% *}; src="$ROOT/port/kz1hd/${f#* }"
    grep -q "kz_switch_on(getenv(\"$n\"))" "$src" || { echo "FAIL: ${f#* } does not read $n with kz_switch_on" >&2; exit 1; }
    if grep -E "if \(getenv\(\"$n\"\)\)" "$src" >/dev/null; then echo "FAIL: ${f#* } reads $n with a bare getenv" >&2; exit 1; fi
done
grep -q 'kz_switch_on(getenv("PAD_MOUSE_POS"))' "$ROOT/port/kz1hd/pcoptions.cpp" || { echo "FAIL: pcoptions.cpp reads PAD_MOUSE_POS with a bare getenv" >&2; exit 1; }
grep -q 'kz_blocking_switch(' "$ROOT/port/kz1hd/trophies.cpp" || { echo "FAIL: trophies.cpp does not use kz_blocking_switch" >&2; exit 1; }
echo "test_debug_switches: stubs.cpp and trophies.cpp share the rule"
