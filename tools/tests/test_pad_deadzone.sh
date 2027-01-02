#!/usr/bin/env bash
# Builds and runs test_pad_deadzone.c against the patched tree's libs/input/pad_deadzone.h
# (tools/ps3recomp-patched.sh first).
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
KZ_ROOT="$ROOT"; . "$ROOT/tools/env.sh"
P="$PS3RECOMP_DIR/libs/input"
[[ -f "$P/pad_deadzone.h" ]] || { echo "FAIL: no $P/pad_deadzone.h; run tools/ps3recomp-patched.sh" >&2; exit 1; }
out=$(mktemp -d); trap 'rm -rf "$out"' EXIT
"${CC:-cc}" -std=gnu17 -O1 -UNDEBUG -Wall -Werror -I "$P" "$ROOT/tools/tests/test_pad_deadzone.c" -o "$out/t" -lm
timeout 60 "$out/t"
