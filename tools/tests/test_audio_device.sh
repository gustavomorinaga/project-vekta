#!/usr/bin/env bash
# Builds and runs test_audio_device.c against the patched tree (tools/ps3recomp-patched.sh first). Needs SDL2's headers,
# not its library: the test has its own SDL audio calls.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
KZ_ROOT="$ROOT"; . "$ROOT/tools/env.sh"
P="$PS3RECOMP_DIR"
[[ -f "$P/libs/audio/cellAudio.c" ]] || { echo "FAIL: no patched tree at $P; run tools/ps3recomp-patched.sh" >&2; exit 1; }
command -v sdl2-config >/dev/null || { echo "FAIL: sdl2-config not found (install SDL2's development files)" >&2; exit 1; }
out=$(mktemp -d); trap 'rm -rf "$out"' EXIT
# shellcheck disable=SC2046  # sdl2-config prints several words on purpose
"${CC:-cc}" -std=gnu17 -O1 -UNDEBUG -w -I "$P/include" -I "$P/libs/audio" $(sdl2-config --cflags) \
  "$ROOT/tools/tests/test_audio_device.c" -pthread -lm -o "$out/t"
timeout 90 "$out/t"
