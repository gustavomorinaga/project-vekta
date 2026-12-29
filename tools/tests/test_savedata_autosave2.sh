#!/usr/bin/env bash
# Patch 3042: cellSaveDataAutoSave2 must not map the directory name twice (issue #219: European edition on Windows,
# saves written to savedata/ with an empty name and never loaded). Builds the patched tree's cellSaveData.c with
# test_savedata_autosave2.c (stubs, the guest space mapped below 4 GiB). Needs tools/ps3recomp-patched.sh first; no
# game data, no GPU, no network.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
KZ_ROOT="$ROOT"; . "$ROOT/tools/env.sh"
P="$PS3RECOMP_DIR"
[[ -f "$P/libs/system/cellSaveData.c" ]] || { echo "FAIL: no cellSaveData.c in $P; run tools/ps3recomp-patched.sh" >&2; exit 1; }
out=$(mktemp -d); trap 'rm -rf "$out"' EXIT
"${CC:-cc}" -std=gnu11 -O1 -w -I "$P/include" -I "$P/libs/system" -I "$P/runtime" -c "$P/libs/system/cellSaveData.c" \
    -o "$out/sd.o"
"${CC:-cc}" -std=gnu11 -O1 -UNDEBUG -Wall -Werror -c "$ROOT/tools/tests/test_savedata_autosave2.c" -o "$out/t.o"
"${CC:-cc}" "$out/t.o" "$out/sd.o" -o "$out/t"
TMPDIR="$out" timeout 60 "$out/t"
