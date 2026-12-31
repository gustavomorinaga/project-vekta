#!/usr/bin/env bash
# Patch 4027: the program linked SDL functions newer than 2.0.10 directly, so with Ubuntu 22.04's libSDL2 (2.0.20) it
# stopped at start with "symbol lookup error: undefined symbol: SDL_JoystickAttachVirtualEx". cellPad looks them up at
# run time. On the patched tree (tools/ps3recomp-patched.sh first; no GPU): cellPad.c compiled alone needs none of
# them. The Vulkan window's SDL_GetTicks64 (2.0.18) is still linked directly, and Ubuntu 22.04 has it.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
KZ_ROOT="$ROOT"; . "$ROOT/tools/env.sh"
P="$PS3RECOMP_DIR"
[[ -f "$P/libs/input/cellPad.c" ]] || { echo "FAIL: no patched tree at $P; run tools/ps3recomp-patched.sh" >&2; exit 1; }
command -v sdl2-config >/dev/null || { echo "FAIL: sdl2-config not found (install SDL2's development files)" >&2; exit 1; }
command -v nm >/dev/null || { echo "FAIL: nm not found (binutils)" >&2; exit 1; }
out=$(mktemp -d); trap 'rm -rf "$out"' EXIT
NEW='SDL_GameControllerGetType|SDL_GameControllerSetPlayerIndex|SDL_JoystickSetVirtualAxis|SDL_JoystickSetVirtualButton'
NEW+='|SDL_JoystickDetachVirtual|SDL_GameControllerHasLED|SDL_GameControllerSetLED'
NEW+='|SDL_GameControllerHasRumble|SDL_JoystickAttachVirtualEx'
# shellcheck disable=SC2046  # sdl2-config prints several words on purpose
"${CC:-cc}" -std=gnu17 -O1 -w -c -DPS3RECOMP_PAD_USE_SDL2 -I "$P/include" -I "$P/libs/input" $(sdl2-config --cflags) \
  "$P/libs/input/cellPad.c" -o "$out/cellPad.o"
nm -u "$out/cellPad.o" > "$out/undef"
grep -q 'SDL_GameControllerRumble$' "$out/undef" || { echo "FAIL: cellPad.o has no SDL import at all; wrong file?" >&2; exit 1; }
if bad=$(grep -E "($NEW)\$" "$out/undef"); then
  echo "FAIL: cellPad.o links SDL functions newer than 2.0.10:" >&2; echo "$bad" >&2; exit 1
fi
echo "test_sdl_old_lib: ok"
