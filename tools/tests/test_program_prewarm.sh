#!/usr/bin/env bash
# Patch 2127: every program is translated to SPIR-V when the game loads it, on a low-priority thread, so its first
# draw no longer waits for the translation (level 11's first frame took 335 ms after an update had made the kept
# SPIR-V unreadable, 2026-12-31). On the patched tree (tools/ps3recomp-patched.sh first; no GPU, no glslang):
#   test_program_prewarm.c      the engine side: the text made ahead is the draw's own, to the byte (vertex and
#                               fragment); an alpha-tested draw misses and still draws; newest first and bounded;
#                               nothing starts while a draw makes its pipeline; a shutdown and an exit() with a
#                               translation running; PS3RECOMP_VK_PREWARM=0; the log line's counts
#   test_program_prewarm_spv.c  the Vulkan backend's side, its own functions cut out of rsx_vulkan_backend.c, with a
#                               stand-in translator: a draw and the worker on the same program leave one whole file;
#                               a full disk; a folder that cannot be written; the caches off
# and the patch leaves rsx_shader_spirv.cpp and .h alone: an edit there changes the translator's id, which makes
# every player's kept SPIR-V unreadable, the hitch this patch is about.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
KZ_ROOT="$ROOT"; . "$ROOT/tools/env.sh"
P="$PS3RECOMP_DIR"; V="$P/libs/video"; T="$ROOT/tools/tests"
[[ -f "$V/rsx_prewarm.h" ]] || { echo "FAIL: no rsx_prewarm.h in $P; run tools/ps3recomp-patched.sh" >&2; exit 1; }
out=$(mktemp -d); trap 'chmod -R u+w "$out"; rm -rf "$out"' EXIT
fail() { echo "FAIL: $*" >&2; exit 1; }

if grep -l '^+++ b/libs/video/rsx_shader_spirv\.' "$ROOT"/port/patches/2127-*.patch; then
  fail "patch 2127 edits the translator: its id changes and every kept SPIR-V file is lost"
fi

cc=("${CC:-cc}" -std=gnu17 -O1 -UNDEBUG -pthread -I "$P/include" -I "$V" -I "$V/tests")
"${cc[@]}" "$T/test_program_prewarm.c" "$V"/{rsx_draw_engine,rsx_dispatch,rsx_vertex_compact,rsx_texture_layout}.c \
    "$V"/{rsx_vp_decompiler,rsx_fp_decompiler}.c "$P/runtime/ps3_trace.c" "$P/runtime/memory/vm_wtrack.c" -o "$out/t"
timeout 60 "$out/t" 2>"$out/log" || { cat "$out/log" >&2; exit 1; }
want='\[rsx prewarm\] 2 programs translated before their first draw in .* s, 0 already kept, 0 failed, 0 dropped; first draws since the last line: 3, found ready: 2'
grep -q "$want" "$out/log" || { grep prewarm "$out/log" >&2; fail "no [rsx prewarm] line with the batch's counts"; }
timeout 60 "$out/t" off 2>/dev/null
timeout 5 "$out/t" exit >/dev/null 2>&1 || fail "exit() with a translation running: status $?"

python3 - "$V/rsx_vulkan_backend.c" "$out/backend_cut.h" <<'PY'
import re, sys
be = open(sys.argv[1], encoding='utf-8').read()
parts = []
for sig in ('static const char* vk_cache_dir(void)', 'static int vk_cache_write(', 'static u64 vk_spv_path(',
            'static u32 vk_spv_read(', 'static int vk_eng_program_translate(', 'static int vk_eng_translate('):
    m = re.search(re.escape(sig) + r'[^;{]*\{.*?\n\}\n', be, re.S)
    if not m: sys.exit('FAIL: ' + sig + ' not found in rsx_vulkan_backend.c')
    parts.append((m.start(), m.group(0)))
m = re.search(r'static _Thread_local const char\* s_vk_cache_tmp = [^;]*;\n', be)
if not m: sys.exit('FAIL: the prewarm thread has no temporary name of its own (s_vk_cache_tmp)')
parts.append((m.start(), m.group(0)))
if '.program_translate    = vk_eng_program_translate' not in be: sys.exit('FAIL: the engine is not given vk_eng_program_translate')
m = re.search(r'static int vk_eng_init\(void\* user[^;{]*\{(.*?)\n\}\n', be, re.S)
if not m or 'vk_spv_path("",' not in m.group(1): sys.exit('FAIL: vk_eng_init does not set vk_spv_path up before the prewarm thread')
open(sys.argv[2], 'w', encoding='utf-8').write('\n'.join(p for _, p in sorted(parts)))
PY
"${cc[@]}" -Wall -Werror -I "$out" "$T/test_program_prewarm_spv.c" -o "$out/s"
mkdir "$out/c"
timeout 60 "$out/s" "$out/c" 2>"$out/log" || { cat "$out/log" >&2; exit 1; }
timeout 60 "$out/s" 0 2>/dev/null || fail "with PS3RECOMP_VK_CACHE=0"
echo "test_program_prewarm: ok"
