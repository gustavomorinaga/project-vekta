#!/usr/bin/env bash
# Patch 2126: the backend reads the refresh rate of the window's monitor on the window's thread only, and gives 0
# without a window. The two functions are taken out of the patched tree and run on the SDL2 found with its dummy video
# driver, whose rate is 60. Needs the patched tree (tools/ps3recomp-patched.sh) and SDL2's development files.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
KZ_ROOT="$ROOT"; . "$ROOT/tools/env.sh"
B="$PS3RECOMP_DIR/libs/video/rsx_vulkan_backend.c"
[[ -f "$B" ]] || { echo "FAIL: no $B; run tools/ps3recomp-patched.sh" >&2; exit 1; }
# the functions that call $1, by name
callers() { awk -v c="$1" '/^[a-z].*\)$/{fn=$0; sub(/\(.*/,"",fn); sub(/.*[ *]/,"",fn)} /^ .*;/&&index($0,c"("){print fn}' "$B" | sort | tr '\n' ' '; }
want() { [[ "$(callers "$1")" == "$2 " ]] || { echo "FAIL: $1 is called from: $(callers "$1")(expected: $2)" >&2; exit 1; }; }
want SDL_GetCurrentDisplayMode vk_display_hz_update
want vk_display_hz_update vk_apply_display
want vk_apply_display "rsx_vulkan_backend_pump_messages vk_window_thread"
pkg-config --exists sdl2 || { echo "FAIL: no SDL2 development files (pkg-config sdl2)" >&2; exit 1; }
out=$(mktemp -d); trap 'rm -rf "$out"' EXIT
{
  printf '#include <SDL.h>\n#include <stdint.h>\n#include <stdio.h>\nstatic struct { SDL_Window* window; } s_vk;\n'
  awk '/^static int s_disp_hz;/{f=1} f{print} /^int rsx_vulkan_display_hz\(void\)/{exit}' "$B"
  cat <<'C'
int main(void)
{
    if (SDL_InitSubSystem(SDL_INIT_VIDEO)) { fprintf(stderr, "FAIL: SDL video: %s\n", SDL_GetError()); return 1; }
    vk_display_hz_update();
    const int none = rsx_vulkan_display_hz();
    s_vk.window = SDL_CreateWindow("t", 0, 0, 320, 180, SDL_WINDOW_HIDDEN);
    vk_display_hz_update();
    const int early = rsx_vulkan_display_hz();   /* the next read is a second later */
    SDL_Delay(1050);
    vk_display_hz_update();
    const int hz = rsx_vulkan_display_hz();
    SDL_Quit();
    printf("display rate: %d without a window, %d within the second, then %d\n", none, early, hz);
    return !(none == 0 && early == 0 && hz == 60);
}
C
} > "$out/t.c"
# shellcheck disable=SC2046
"${CC:-cc}" -std=gnu17 -O1 -Wall -Werror $(pkg-config --cflags sdl2) "$out/t.c" -o "$out/t" $(pkg-config --libs sdl2)
SDL_VIDEODRIVER=dummy timeout 60 "$out/t"
