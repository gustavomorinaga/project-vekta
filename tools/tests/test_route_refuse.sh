#!/usr/bin/env bash
# Builds port/kz1hd/route.cpp with test_route_refuse.cpp (a stub ppu_recomp.h, the guest memory and the game's
# functions stubbed) and checks the exit on a refused route.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
out=$(mktemp -d); trap 'rm -rf "$out"' EXIT
mkdir "$out/inc"
cat > "$out/inc/ppu_recomp.h" <<'H'
#pragma once
#include <stdint.h>
struct ppu_context { uint64_t gpr[32]; };
uint8_t vm_read8(uint32_t ea);
uint32_t vm_read32(uint32_t ea);
void vm_write8(uint32_t ea, uint8_t v);
void vm_write32(uint32_t ea, uint32_t v);
extern "C" void func_003D48F0(ppu_context* ctx);
extern "C" void func_001A5380(ppu_context* ctx);
H
"${CXX:-c++}" -std=gnu++17 -O1 -UNDEBUG -Wall -Werror -I "$out/inc" -I "$ROOT/port/kz1hd" -include "$out/inc/ppu_recomp.h" \
  "$ROOT/port/kz1hd/route.cpp" "$ROOT/tools/tests/test_route_refuse.cpp" -o "$out/t"
timeout 60 "$out/t" "$out/r.route"
