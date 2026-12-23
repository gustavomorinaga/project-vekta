#!/usr/bin/env bash
# Patch 2123: builds and runs test_vk_fse.c against the patched tree (tools/ps3recomp-patched.sh first), then checks
# that the Vulkan backend uses it: the hint is in the swapchain's chain before vkCreateSwapchainKHR, a present or an
# acquire that fails for want of the exclusive mode makes the swapchain again, the port never asks for that mode, and
# the device made again without Reflex keeps the extension.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
KZ_ROOT="$ROOT"; . "$ROOT/tools/env.sh"
P="$PS3RECOMP_DIR"
[[ -f "$P/libs/video/rsx_vk_fse.h" ]] || { echo "FAIL: no rsx_vk_fse.h in $P; run tools/ps3recomp-patched.sh" >&2; exit 1; }
out=$(mktemp -d); trap 'rm -rf "$out"' EXIT
"${CC:-cc}" -std=gnu17 -O1 -UNDEBUG -Wall -Werror -I "$P/libs/video" "$ROOT/tools/tests/test_vk_fse.c" -o "$out/t"
timeout 60 "$out/t"
awk '
  /^static int vk_create_swapchain\(void\)/ { in_f = 1 }
  in_f && /vk_fse_choose\(\);/ { chosen = 1 }
  in_f && chosen && /sci\.pNext = &s_fse\.info;/ { chained = 1 }
  in_f && /pvkCreateSwapchainKHR\(/ { made = 1; ok = chained }
  in_f && /^}/ { in_f = 0 }
  /vk_fse_lost\(r\)\) *\{? *vk_swapchain_lost\(\);/ { again++ }
  /vkAcquireFullScreenExclusiveModeEXT/ { asks = 1 }
  /enabledExtensionCount = s_vk\.windowed \? 1u/ { bare = 1 }
  END {
    if (!made || !ok) { print "FAIL: vk_create_swapchain does not chain the hint before vkCreateSwapchainKHR"; exit 1 }
    if (again != 2) { print "FAIL: a lost exclusive mode must remake the swapchain after an acquire and after a present"; exit 1 }
    if (asks) { print "FAIL: the port must never ask for the exclusive mode"; exit 1 }
    if (bare) { print "FAIL: a device list with the swapchain extension alone drops VK_EXT_full_screen_exclusive"; exit 1 }
  }' "$P/libs/video/rsx_vulkan_backend.c"
