#!/usr/bin/env bash
# Patches 4027 and 2121 (the Linux folder on older distributions): the program linked the SDL functions newer than
# SDL 2.0.10 directly, so with Ubuntu 20.04's libSDL2 (2.0.10), Debian 11's (2.0.14) or Ubuntu 22.04's (2.0.20) it
# stopped at start with "symbol lookup error". cellPad and the Vulkan window now look them up at run time. On the
# patched tree (tools/ps3recomp-patched.sh first; no GPU): cellPad.c compiled alone must not need any of them, and
# the backend (which needs Vulkan's headers to compile) may call SDL_GetTicks64 only in its Windows branch.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
KZ_ROOT="$ROOT"; . "$ROOT/tools/env.sh"
P="$PS3RECOMP_DIR"
[[ -f "$P/libs/input/cellPad.c" ]] || { echo "FAIL: no patched tree at $P; run tools/ps3recomp-patched.sh" >&2; exit 1; }
command -v sdl2-config >/dev/null || { echo "FAIL: sdl2-config not found (install SDL2's development files)" >&2; exit 1; }
command -v nm >/dev/null || { echo "FAIL: nm not found (binutils)" >&2; exit 1; }
out=$(mktemp -d); trap 'rm -rf "$out"' EXIT
NEW='SDL_GameControllerGetType|SDL_GameControllerSetPlayerIndex|SDL_JoystickSetVirtualAxis|SDL_JoystickSetVirtualButton'
NEW+='|SDL_JoystickDetachVirtual|SDL_GameControllerHasLED|SDL_GameControllerSetLED|SDL_GetTicks64'
NEW+='|SDL_GameControllerHasRumble|SDL_JoystickAttachVirtualEx'
# shellcheck disable=SC2046  # sdl2-config prints several words on purpose
"${CC:-cc}" -std=gnu17 -O1 -w -c -DPS3RECOMP_PAD_USE_SDL2 -I "$P/include" -I "$P/libs/input" $(sdl2-config --cflags) \
  "$P/libs/input/cellPad.c" -o "$out/cellPad.o"
nm -u "$out/cellPad.o" > "$out/undef"
grep -q 'SDL_GameControllerRumble$' "$out/undef" || { echo "FAIL: cellPad.o has no SDL import at all; wrong file?" >&2; exit 1; }
if bad=$(grep -E "($NEW)\$" "$out/undef"); then
  echo "FAIL: cellPad.o links SDL functions newer than 2.0.10:" >&2; echo "$bad" >&2; exit 1
fi
python3 - "$P/libs/video/rsx_vulkan_backend.c" "$NEW" <<'PY'
import re, sys
be, new = open(sys.argv[1], encoding='utf-8').read(), sys.argv[2]
m = re.search(r'static uint64_t vk_ticks_ms\(void\)\n\{\n#ifdef _WIN32\n    return SDL_GetTicks64\(\);\n#else\n(.*?)\n#endif\n\}\n', be, re.S)
fails = []
if not m: fails.append('vk_ticks_ms with a Windows-only direct call not found')
else:
    if 'dlsym(self, "SDL_GetTicks64")' not in m.group(1) or 'SDL_GetTicks()' not in m.group(1):
        fails.append('vk_ticks_ms does not look SDL_GetTicks64 up with SDL_GetTicks as the fallback')
    be = be.replace(m.group(0), '')
calls = [c for c in re.findall(r'\b(%s)\s*\(' % new, be)]
if calls: fails.append('the backend calls %s directly' % ', '.join(sorted(set(calls))))
for f in fails: print('FAIL:', f)
sys.exit(1 if fails else 0)
PY
echo "test_sdl_old_lib: ok"
