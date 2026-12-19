#!/usr/bin/env bash
# Builds and runs test_visible_set.cpp against port/kz1hd/native_ppu/visible_set.cpp, with a ppu_recomp.h of its own
# (the generated one needs a lift): the context's registers and guest memory only. Runs it twice: native (default)
# and KZ_VISIBLE_SET_NATIVE=0.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
out=$(mktemp -d); trap 'rm -rf "$out"' EXIT
cat > "$out/ppu_recomp.h" <<'H'
#pragma once
#include <stdint.h>
#include <string.h>
#define PPU_THREAD_LOCAL thread_local
typedef struct ppu_context { uint64_t gpr[32]; double fpr[32]; uint64_t lr; uint64_t thread_id; } ppu_context;
extern uint8_t* vm_base;
static inline uint32_t vm_read32(uint64_t a) { uint32_t v; memcpy(&v, vm_base + (uint32_t)a, 4); return __builtin_bswap32(v); }
static inline uint16_t vm_read16(uint64_t a) { uint16_t v; memcpy(&v, vm_base + (uint32_t)a, 2); return __builtin_bswap16(v); }
static inline uint8_t vm_read8(uint64_t a) { return vm_base[(uint32_t)a]; }
static inline void vm_write8(uint64_t a, uint8_t v) { vm_base[(uint32_t)a] = v; }
static inline void vm_write16(uint64_t a, uint16_t v) { v = __builtin_bswap16(v); memcpy(vm_base + (uint32_t)a, &v, 2); }
static inline void vm_write32(uint64_t a, uint32_t v) { v = __builtin_bswap32(v); memcpy(vm_base + (uint32_t)a, &v, 4); }
static inline void vm_write64(uint64_t a, uint64_t v) { v = __builtin_bswap64(v); memcpy(vm_base + (uint32_t)a, &v, 8); }
void func_000633B8(ppu_context* ctx);
void func_004751FC_lifted(ppu_context* ctx);
H
"${CXX:-c++}" -std=c++17 -O1 -UNDEBUG -Wall -Werror -I "$out" -I "$ROOT/port/kz1hd/native_ppu" \
    "$ROOT/tools/tests/test_visible_set.cpp" -o "$out/t"
# exit 124: a probe loop that never ended (a rehash left the set without a free slot)
timeout 60 "$out/t" || { echo "FAIL test_visible_set: exit $?"; exit 1; }
KZ_VISIBLE_SET_NATIVE=0 timeout 60 "$out/t" off || { echo "FAIL test_visible_set off: exit $?"; exit 1; }
