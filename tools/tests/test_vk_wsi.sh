#!/usr/bin/env bash
# Patch 2106 (#209, Steam Deck): the swapchain read the surface's formats into a fixed array of 64 and took
# VK_INCOMPLETE for a failure, so the window was dropped; dropping it from the frame loop's thread destroyed the
# window and stopped SDL's video under the window's own thread (2090), which then jumped to address 0. On the
# patched tree (tools/ps3recomp-patched.sh first; no GPU): test_vk_wsi.c (rsx_vk_wsi.h), and the backend uses it.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
KZ_ROOT="$ROOT"; . "$ROOT/tools/env.sh"
P="$PS3RECOMP_DIR"
[[ -f "$P/libs/video/rsx_vk_wsi.h" ]] || { echo "FAIL: no rsx_vk_wsi.h in $P; run tools/ps3recomp-patched.sh" >&2; exit 1; }
out=$(mktemp -d); trap 'rm -rf "$out"' EXIT
"${CC:-cc}" -std=gnu17 -O1 -UNDEBUG -Wall -Werror -I "$P/libs/video" "$ROOT/tools/tests/test_vk_wsi.c" -o "$out/t"
timeout 60 "$out/t"
python3 - "$P/libs/video/rsx_vulkan_backend.c" <<'PY'
import re, sys
be = open(sys.argv[1], encoding='utf-8').read()
fails = []
m = re.search(r'static int vk_create_swapchain\(void\)\n\{(.*?)\n\}\n', be, re.S)
if not m: fails.append('vk_create_swapchain not found')
else:
    body = m.group(1)
    if 'rsx_vk_enum_all(vk_get_surface_formats' not in body: fails.append('the swapchain does not read the whole format list')
    if 'VkSurfaceFormatKHR fmts[' in body or 'nf > 64' in body: fails.append('the swapchain still caps the format list')
    if 'free(fmts);' not in body: fails.append('the format list is not freed')
m = re.search(r'static void vk_window_drop\(const char\* why\)\n\{(.*?)\n\}\n', be, re.S)
if not m or 'if (s_vk.window && !vk_window_drop_handoff())' not in m.group(1):
    fails.append('vk_window_drop closes the window from any thread')
m = re.search(r'static int vk_window_thread\(void\* arg\)\n\{(.*?)\n\}\n', be, re.S)
if not m: fails.append('vk_window_thread not found')
else:
    body = m.group(1)
    if 's_win.tid = SDL_ThreadID();' not in body: fails.append('the window thread does not record its id')
    if not re.search(r'while \(s_vk\.windowed && !__atomic_load_n\(&s_win\.drop', body):
        fails.append('the window thread does not stop when asked to drop')
    tail = body[body.find('if (__atomic_load_n(&s_win.drop'):] if 'if (__atomic_load_n(&s_win.drop' in body else ''
    if not ('SDL_DestroyWindow(s_vk.window)' in tail and 'SDL_QuitSubSystem(SDL_INIT_VIDEO)' in tail and 'SDL_SemPost(s_win.gone)' in tail):
        fails.append('the window thread does not close the window and say so')
m = re.search(r'static int vk_window_drop_handoff\(void\)\n\{(.*?)\n\}\n', be, re.S)
if not m or 'rsx_vk_drop_hands_off(s_win.on, SDL_ThreadID() == s_win.tid)' not in m.group(1) or 'SDL_SemWaitTimeout(s_win.gone' not in m.group(1):
    fails.append('vk_window_drop_handoff does not hand off and wait')
for f in fails: print('FAIL:', f)
print('test_vk_wsi (backend):', 'FAIL' if fails else 'ok')
sys.exit(1 if fails else 0)
PY
