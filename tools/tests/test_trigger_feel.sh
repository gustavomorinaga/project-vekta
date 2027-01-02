#!/usr/bin/env bash
# Builds and runs test_trigger_feel.c against port/kz1hd/trigger_feel.h, as C and as C++ (pcoptions.cpp includes it),
# with the patched tree's pad_triggers.h (tools/ps3recomp-patched.sh first).
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
KZ_ROOT="$ROOT"; . "$ROOT/tools/env.sh"
P="$PS3RECOMP_DIR"
[[ -f "$P/libs/input/pad_triggers.h" ]] || { echo "FAIL: no pad_triggers.h in $P; run tools/ps3recomp-patched.sh" >&2; exit 1; }
out=$(mktemp -d); trap 'rm -rf "$out"' EXIT
"${CC:-cc}" -std=c99 -O1 -UNDEBUG -Wall -Wextra -Werror -I "$ROOT/port/kz1hd" -I "$P/libs/input" \
  "$ROOT/tools/tests/test_trigger_feel.c" -o "$out/t"
timeout 60 "$out/t"
echo '#include "trigger_feel.h"' > "$out/inc.cpp"
"${CXX:-c++}" -std=c++20 -Wall -Wextra -Werror -fsyntax-only -I "$ROOT/port/kz1hd" -I "$P/libs/input" "$out/inc.cpp"
