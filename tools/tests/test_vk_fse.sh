#!/usr/bin/env bash
# Patch 2123: builds and runs test_vk_fse.c against the patched tree (tools/ps3recomp-patched.sh first), then checks
# that the Vulkan backend uses it: the refusal is in the swapchain's chain before vkCreateSwapchainKHR, and the device
# list keeps the extension when it is made again without Reflex.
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
  in_f && /VK_FULL_SCREEN_EXCLUSIVE_DISALLOWED_EXT/ { said = 1 }
  in_f && said && /if \(refuse\) sci\.pNext = &fse;/ { chained = 1 }
  in_f && /pvkCreateSwapchainKHR\(/ { made = 1; ok = chained }
  in_f && /^}/ { in_f = 0 }
  /enabledExtensionCount = s_vk\.windowed \? 1u/ { bare = 1 }
  END {
    if (!made || !ok) { print "FAIL: vk_create_swapchain does not chain the refusal before vkCreateSwapchainKHR"; exit 1 }
    if (bare) { print "FAIL: a device list with the swapchain extension alone drops VK_EXT_full_screen_exclusive"; exit 1 }
  }' "$P/libs/video/rsx_vulkan_backend.c"
