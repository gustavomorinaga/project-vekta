#!/usr/bin/env bash
# Builds and runs test_fire_wait.cpp against port/kz1hd/native_ppu/fire_wait.cpp and fire_wait.h, with a ppu_recomp.h of
# its own (a small guest memory).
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
void func_002DF058(ppu_context* ctx);
void func_002DF058_lifted(ppu_context* ctx);
EOF
"${CXX:-c++}" -std=c++17 -O1 -UNDEBUG -Wall -Werror -I "$out" -I "$ROOT/port/kz1hd/native_ppu" \
    "$ROOT/tools/tests/test_fire_wait.cpp" "$ROOT/port/kz1hd/native_ppu/fire_wait.cpp" -o "$out/t"
timeout 60 "$out/t"
