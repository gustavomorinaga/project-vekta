#!/usr/bin/env bash
# Builds and runs test_letters.cpp (port/kz1hd/letters.h and letter_glyphs.h) with the address sanitizer. No game data;
# KZ_EBOOT=<the US edition's decrypted EBOOT.elf> also tries the game's own fonts.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
STB="$ROOT/third_party/ps3recomp/libs/font"
[ -f "$STB/stb_truetype.h" ] || { echo "SKIP: no third_party/ps3recomp"; exit 0; }
out=$(mktemp -d); trap 'rm -rf "$out"' EXIT
printf '#define STB_TRUETYPE_IMPLEMENTATION\n#include "stb_truetype.h"\n' > "$out/stb.c"
"${CC:-cc}" -O2 -w -I "$STB" -c "$out/stb.c" -o "$out/stb.o"
"${CXX:-c++}" -std=c++17 -O1 -g -fsanitize=address,undefined -fno-sanitize-recover=all -UNDEBUG -Wall -Wextra -Werror \
    -I "$ROOT/port/kz1hd" -isystem "$STB" "$ROOT/tools/tests/test_letters.cpp" "$out/stb.o" -lm -o "$out/t"
timeout 60 "$out/t" "$ROOT/port/kz1hd/assets" ${KZ_EBOOT:+"$KZ_EBOOT"}
# the translators' tool and the table's check know the same letters
"$out/t" list > "$out/list"
python3 - "$ROOT" "$out/list" <<'PY'
import sys
sys.path.insert(0, sys.argv[1] + '/tools')
import letters
port = {chr(int(x, 16)) for x in open(sys.argv[2])}
assert port == letters.table(), sorted(port ^ letters.table())
print('letters.py: the same', len(port))
PY
