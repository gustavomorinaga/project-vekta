#!/usr/bin/env bash
# Patch 2108: the pipelines.bin saver rewrote about 8 MB every ~17 s when every build was a hit in the driver's
# cache. On the patched tree (tools/ps3recomp-patched.sh first; no GPU): test_vk_pcache_saved.c
# (rsx_vk_pcache_saved.h), and the backend records the file read at start, skips an unchanged blob and records only
# a write that reached the disk, still outside patch 2107's lock.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
KZ_ROOT="$ROOT"; . "$ROOT/tools/env.sh"
P="$PS3RECOMP_DIR"
[[ -f "$P/libs/video/rsx_vk_pcache_saved.h" ]] || { echo "FAIL: no rsx_vk_pcache_saved.h in $P; run tools/ps3recomp-patched.sh" >&2; exit 1; }
out=$(mktemp -d); trap 'rm -rf "$out"' EXIT
"${CC:-cc}" -std=c99 -O1 -UNDEBUG -Wall -Werror -I "$P/libs/video" "$ROOT/tools/tests/test_vk_pcache_saved.c" -o "$out/t"
timeout 60 "$out/t"
python3 - "$P/libs/video/rsx_vulkan_backend.c" <<'PY'
import re, sys
be = open(sys.argv[1], encoding='utf-8').read()
fails = []
m = re.search(r'static void vk_pipeline_cache_save\(void\)\n\{(.*?)\n\}\n', be, re.S)
if not m: fails.append('vk_pipeline_cache_save not found')
else:
    body = m.group(1)
    same, write = body.find('rsx_vk_pcache_same(&s_vk_pcache_saved'), body.find('vk_cache_write(')
    if same < 0: fails.append('the saver does not compare the blob with the file')
    elif same > write: fails.append('the file is written before the comparison')
    if same >= 0 and same < body.find('rsx_vk_pcache_read_end('): fails.append('the blob is hashed under the lock')
    if not re.search(r'if \(vk_cache_write\([^;]*\)\) rsx_vk_pcache_saved_set\(&s_vk_pcache_saved', body):
        fails.append('the saver records a write that may have failed')
m = re.search(r'static VkPipelineCache vk_pipeline_cache\(void\)\n\{(.*?)\n\}\n', be, re.S)
if not m or 'rsx_vk_pcache_saved_set(&s_vk_pcache_saved, size, rsx_vk_pcache_hash(data, size))' not in m.group(1):
    fails.append('the file read at start is not recorded')
if not re.search(r'static int vk_cache_write\(', be): fails.append('vk_cache_write does not say whether it wrote')
for f in fails: print('FAIL:', f)
print('test_vk_pcache_saved (backend):', 'FAIL' if fails else 'ok')
sys.exit(1 if fails else 0)
PY
