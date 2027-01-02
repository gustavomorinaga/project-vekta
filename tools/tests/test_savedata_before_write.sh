#!/usr/bin/env bash
# Patch 3055: cellSaveData_set_before_write. Builds the patched tree's cellSaveData.c with test_savedata_before_write.c
# (stubs and made-up game callbacks) and checks when the hook runs; then the same saves with no hook and with one that
# does nothing must give the same results, the same library output and the same files. Needs tools/ps3recomp-patched.sh
# first; no game data, no GPU, no network.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
KZ_ROOT="$ROOT"; . "$ROOT/tools/env.sh"
P="$PS3RECOMP_DIR"
grep -q cellSaveData_set_before_write "$P/libs/system/cellSaveData.c" 2>/dev/null ||
    { echo "FAIL: no cellSaveData_set_before_write in $P; run tools/ps3recomp-patched.sh" >&2; exit 1; }
out=$(mktemp -d); trap 'rm -rf "$out"' EXIT
"${CC:-cc}" -std=gnu11 -O1 -w -I "$P/include" -I "$P/libs/system" -I "$P/runtime" -c "$P/libs/system/cellSaveData.c" \
    -o "$out/sd.o"
"${CC:-cc}" -std=gnu17 -O1 -UNDEBUG -Wall -Werror -c "$ROOT/tools/tests/test_savedata_before_write.c" -o "$out/t.o"
"${CC:-cc}" "$out/t.o" "$out/sd.o" -o "$out/t"
timeout 60 "$out/t" "$out/check" check > "$out/check.txt" || { cat "$out/check.txt"; exit 1; }
tail -1 "$out/check.txt"
for m in none empty; do
  mkdir "$out/$m"
  (cd "$out/$m" && timeout 60 "$out/t" gamedata "$m" > out.txt)
done
diff -r "$out/none" "$out/empty" || { echo "FAIL: a hook that does nothing changes what a save does" >&2; exit 1; }
[[ -s "$out/none/gamedata/dev_hdd0/home/00000001/savedata/GAME/PROFILE.SAV" ]] || { echo "FAIL: nothing saved" >&2; exit 1; }
