#!/usr/bin/env bash
# Builds and runs test_menu_front.c against port/kz1hd/menu_front.h, and checks that pcoptions.cpp counts every
# blocking native the header lists and asks what is in front before it looks for a list.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
src="$ROOT/port/kz1hd/pcoptions.cpp"
out=$(mktemp -d); trap 'rm -rf "$out"' EXIT
"${CC:-cc}" -std=gnu17 -O1 -UNDEBUG -Wall -Werror -I "$ROOT/port/kz1hd" "$ROOT/tools/tests/test_menu_front.c" -o "$out/t"
timeout 60 "$out/t"

natives=$(sed -nE 's/^ \*   (Invisible|End)?DialogBox[A-Za-z]* +func_([0-9A-F]{8}).*/\2/p' "$ROOT/port/kz1hd/menu_front.h")
[ "$(wc -w <<<"$natives")" = 5 ] || { echo "FAIL: menu_front.h should list 5 blocking natives, found: $natives" >&2; exit 1; }
for f in $natives; do
    grep -qF "ppu_register_function(KZ_GA(0x$f), blocking<func_$f>);" "$src" \
        || { echo "FAIL: pcoptions.cpp does not count func_$f" >&2; exit 1; }
done
body=$(sed -n '/^static void menu_mouse(void)/,/^}/p' "$src")
front=$(grep -n 'if (front != MENU_FRONT_MENU)' <<<"$body" | cut -d: -f1)
box=$(grep -n 'menu_box_drivable(' <<<"$body" | cut -d: -f1)
[ -n "$front" ] && [ -n "$box" ] && [ "$front" -lt "$box" ] \
    || { echo "FAIL: menu_mouse must ask what is in front before it picks a list" >&2; exit 1; }
echo "ok   the blocking natives are counted, and asked about first"
