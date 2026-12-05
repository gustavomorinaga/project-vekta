#!/usr/bin/env bash
# Patch 2107 (#208, Intel on Windows): the pipelines.bin saver read the pipeline cache (vkGetPipelineCacheData)
# while the frame loop or the MLAA thread built pipelines into it, and Intel's driver crashed there. On the patched
# tree (tools/ps3recomp-patched.sh first; no GPU): test_vk_pcache_lock.c (rsx_vk_pcache_lock.h), and every build
# into the cache and the saver's read go through the lock.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
KZ_ROOT="$ROOT"; . "$ROOT/tools/env.sh"
P="$PS3RECOMP_DIR"
[[ -f "$P/libs/video/rsx_vk_pcache_lock.h" ]] || { echo "FAIL: no rsx_vk_pcache_lock.h in $P; run tools/ps3recomp-patched.sh" >&2; exit 1; }
out=$(mktemp -d); trap 'rm -rf "$out"' EXIT
"${CC:-cc}" -std=gnu17 -O1 -UNDEBUG -Wall -Werror -pthread -I "$P/libs/video" "$ROOT/tools/tests/test_vk_pcache_lock.c" -o "$out/t"
timeout 60 "$out/t"
python3 - "$P/libs/video/rsx_vulkan_backend.c" <<'PY'
import re, sys
be = open(sys.argv[1], encoding='utf-8').read()
fails = []
# Every pipeline build that names the cache sits between build_begin and build_end.
lines = be.split('\n')
for i, l in enumerate(lines):
    if re.search(r'pvkCreate(Graphics|Compute)Pipelines\(s_vk\.device, (?!VK_NULL_HANDLE)', l):
        if 'rsx_vk_pcache_build_begin(&s_vk_pcache_lock)' not in lines[i - 1] or 'rsx_vk_pcache_build_end(&s_vk_pcache_lock)' not in lines[i + 1]:
            fails.append(f'line {i + 1}: a pipeline is built into the cache outside the lock: {l.strip()}')
m = re.search(r'static void vk_pipeline_cache_save\(void\)\n\{(.*?)\n\}\n', be, re.S)
if not m: fails.append('vk_pipeline_cache_save not found')
else:
    body = m.group(1)
    if 'rsx_vk_pcache_save_begin(&s_vk_pcache_lock, &s_vk_pcache_dirty)' not in body:
        fails.append('the saver reads the cache without the lock')
    if body.count('rsx_vk_pcache_read_end(&s_vk_pcache_lock)') != 2: fails.append('the saver does not release the lock on every path')
    if body.find('vk_cache_write(') < body.find('rsx_vk_pcache_read_end('): fails.append('the file is written under the lock')
if be.count('pvkGetPipelineCacheData(') != 2: fails.append('vkGetPipelineCacheData is called outside the saver')
for f in fails: print('FAIL:', f)
print('test_vk_pcache_lock (backend):', 'FAIL' if fails else 'ok')
sys.exit(1 if fails else 0)
PY
