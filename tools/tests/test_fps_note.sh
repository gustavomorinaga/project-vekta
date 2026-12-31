#!/usr/bin/env bash
# Builds and runs test_fps_note.c against port/kz1hd/fps_note.h, and checks that the PC page's script (pcoptions.cpp)
# writes the note on the row of the frame-rate limit, whatever its number.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
out=$(mktemp -d); trap 'rm -rf "$out"' EXIT
"${CC:-cc}" -std=gnu17 -O1 -UNDEBUG -Wall -Werror -I "$ROOT/port/kz1hd" "$ROOT/tools/tests/test_fps_note.c" -o "$out/t"
timeout 60 "$out/t"
src="$ROOT/port/kz1hd/pcoptions.cpp"
row=$(sed -n "s/.*KZPCR(\([0-9]*\), .*'PC settings\.FrameRate|.*/\1/p" "$src")
[[ "$row" =~ ^[0-9]+$ ]] || { echo "FAIL: no row for PC settings.FrameRate in pcoptions.cpp" >&2; exit 1; }
grep -qF "if KZPCW[$row] then KZPCW[$row]:SetText(t) end" "$src" ||
  { echo "FAIL: KZPCDEP does not write the note on row $row, the frame-rate limit's" >&2; exit 1; }
echo "the note goes on row $row, the frame-rate limit's"
