#!/usr/bin/env bash
# Patch 2120 (#240): vk_window_create turns SDL's text input off once the window exists, and SDL_StopTextInput does
# that on the SDL2 found (test_text_input_off.c, dummy video driver). Needs the patched tree
# (tools/ps3recomp-patched.sh) and SDL2's development files.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
KZ_ROOT="$ROOT"; . "$ROOT/tools/env.sh"
B="$PS3RECOMP_DIR/libs/video/rsx_vulkan_backend.c"
[[ -f "$B" ]] || { echo "FAIL: no $B; run tools/ps3recomp-patched.sh" >&2; exit 1; }
# the call sits in vk_window_create, after the window was created and checked, before the surface extensions
body=$(awk '/^static void vk_window_create\(/{f=1} f{print} f&&/^}/{exit}' "$B")
[[ -n "$body" ]] || { echo "FAIL: vk_window_create not found in $B" >&2; exit 1; }
order=$(grep -n -o 'SDL_CreateWindow(\|SDL_StopTextInput()\|SDL_Vulkan_GetInstanceExtensions' <<<"$body" |
        cut -d: -f2 | uniq | tr '\n' ' ')
[[ "$order" == "SDL_CreateWindow( SDL_StopTextInput() SDL_Vulkan_GetInstanceExtensions " ]] ||
  { echo "FAIL: vk_window_create does not call SDL_StopTextInput() after SDL_CreateWindow (order: $order)" >&2; exit 1; }
pkg-config --exists sdl2 || { echo "FAIL: no SDL2 development files (pkg-config sdl2)" >&2; exit 1; }
out=$(mktemp -d); trap 'rm -rf "$out"' EXIT
# shellcheck disable=SC2046
"${CC:-cc}" -std=gnu17 -O1 -UNDEBUG -Wall -Werror $(pkg-config --cflags sdl2) "$ROOT/tools/tests/test_text_input_off.c" \
  -o "$out/t" $(pkg-config --libs sdl2)
SDL_VIDEODRIVER=dummy timeout 60 "$out/t"
echo "vk_window_create: SDL_StopTextInput() after the window is created"
