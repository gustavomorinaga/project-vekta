#!/usr/bin/env bash
# Builds and runs test_subtitle_size.cpp against port/kz1hd/native_ppu/subtitle_size.h and subtitle_size.cpp, with a
# ppu_recomp.h of its own (a small guest memory; the lifted bodies are recorders), for both editions. Then checks that
# the greyed-out rows of the PC page (pcoptions.cpp, kDepRow) are still the rows of their settings.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
out=$(mktemp -d); trap 'rm -rf "$out"' EXIT
cat > "$out/ppu_recomp.h" <<'EOF'
#pragma once
#include <stdint.h>
#include <string.h>
#define PPU_THREAD_LOCAL
struct ppu_context { uint64_t gpr[32]; double fpr[32]; uint64_t lr; };
extern uint8_t g_mem[0x10000];
static inline uint32_t vm_read32(uint32_t a) { uint32_t v; memcpy(&v, g_mem + a, 4); return __builtin_bswap32(v); }
static inline void vm_write32(uint32_t a, uint32_t v) { v = __builtin_bswap32(v); memcpy(g_mem + a, &v, 4); }
static inline void vm_write64(uint32_t a, uint64_t v) { vm_write32(a, (uint32_t)(v >> 32)); vm_write32(a + 4, (uint32_t)v); }
void func_00107154(ppu_context* ctx);
void func_0023A828(ppu_context* ctx);
void func_00106F6C(ppu_context* ctx);
void func_00107154_lifted(ppu_context* ctx);
void func_0023A828_lifted(ppu_context* ctx);
void func_00106F6C_lifted(ppu_context* ctx);
void func_002632A0(ppu_context* ctx);
EOF
for eu in 0 1; do
    "${CXX:-c++}" -std=c++17 -O1 -UNDEBUG -Wall -Werror -DKZ_EDITION_EU=$eu -I "$out" -I "$ROOT/port/kz1hd/native_ppu" \
        "$ROOT/tools/tests/test_subtitle_size.cpp" "$ROOT/port/kz1hd/native_ppu/subtitle_size.cpp" -o "$out/t"
    timeout 60 "$out/t"
done
python3 - "$ROOT/port/kz1hd/pcoptions.cpp" <<'EOF'
import re
import sys
src = open(sys.argv[1], encoding="utf-8").read()
rows = {name: int(n) for n, name in re.findall(r"KZPCR\((\d+), .*?'PC settings\.(\w+)", src)}
want = [rows[k] for k in ("Resolution", "Aspect", "HUDPosition", "Sharpness", "AntiAliasing", "Reflex", "TrophySound")]
have = [int(n) for n in re.search(r"kDepRow\[PC_DEP_COUNT\] = \{([^}]*)\}", src).group(1).split(",")]
if have != want or sorted(rows.values()) != list(range(len(rows))):
    sys.exit(f"FAIL: kDepRow is {have}, the settings' rows are {want}; all rows: {sorted(rows.values())}")
print(f"PC page: {len(rows)} rows, the greyed-out ones at {have}")
EOF
