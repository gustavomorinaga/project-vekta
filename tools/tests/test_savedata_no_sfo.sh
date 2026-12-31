#!/usr/bin/env bash
# Patch 3053: builds test_savedata_no_sfo.c with the patched tree's cellSaveData.c and runs it in a temporary folder.
# Needs tools/ps3recomp-patched.sh first; no game data, no GPU, no network.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
KZ_ROOT="$ROOT"; . "$ROOT/tools/env.sh"
P="$PS3RECOMP_DIR"
[[ -f "$P/libs/system/cellSaveData.c" ]] || { echo "FAIL: no cellSaveData.c in $P; run tools/ps3recomp-patched.sh" >&2; exit 1; }
out=$(mktemp -d); trap 'rm -rf "$out"' EXIT
mkdir "$out/root"
# only the folder functions run: what the rest of the file calls is left out of the link
"${CC:-cc}" -std=gnu11 -O1 -UNDEBUG -w -ffunction-sections -Wl,--gc-sections -I "$P/include" -I "$P/libs/system" \
    -I "$P/runtime" "$ROOT/tools/tests/test_savedata_no_sfo.c" -o "$out/t"
timeout 60 "$out/t" "$out/root"
