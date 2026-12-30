#!/usr/bin/env bash
# Builds and runs test_save_damaged.c against port/kz1hd/save_damaged.h on a made-up save folder, and checks that
# stubs.cpp puts the answer to the game's save dialogs (0x2BBEC) through it, with the count of files read set back.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
out=$(mktemp -d); trap 'rm -rf "$out"' EXIT
mkdir -p "$out/root/SAVE"
printf damaged > "$out/root/SAVE/PROFILE.SAV"; printf sfo > "$out/root/SAVE/PARAM.SFO"
"${CC:-cc}" -std=gnu17 -O1 -UNDEBUG -Wall -Werror -I "$ROOT/port/kz1hd" "$ROOT/tools/tests/test_save_damaged.c" -o "$out/t"
timeout 60 "$out/t" "$out/root"
grep -q 'ppu_register_function(KZ_GA(0x0002BBEC), save_dialog_answer);' "$ROOT/port/kz1hd/stubs.cpp" ||
    { echo "FAIL: stubs.cpp does not register save_dialog_answer"; exit 1; }
grep -q 'vm_write32(job + 0x20, 0);' "$ROOT/port/kz1hd/stubs.cpp" ||
    { echo "FAIL: a retry would not read the file again"; exit 1; }
