#!/bin/sh
# Builds the Windows exe (work/build-win/KZ1HD.exe) on Linux, against the same lift as the Linux build
# (tools/lift.sh), with the pinned toolchain of tools/release/toolchain.json: llvm-mingw (clang, lld, libc++),
# SDL2, zlib, glslang, the Vulkan headers and FFmpeg's LGPL build. tools/release/fetch_toolchain.py downloads and
# checks them (work/toolchain-cache), tools/release/build_win_deps.py builds zlib and glslang with that compiler
# and stages everything in work/win-deps; both do nothing when that is already done. The exe links its C++ runtime
# statically; SDL2.dll and FFmpeg's DLLs are copied beside it (vulkan-1.dll comes with the GPU driver).
#
# The pinned route is `tools/kzbuild.py build --win` (the same code as the Windows-hosted build).
#
# KZ_WIN_TOOLCHAIN=system keeps the earlier route: the system clang and lld with the distribution's mingw-w64
# sysroot and its SDL2, zlib and glslang packages (Arch: mingw-w64-gcc mingw-w64-sdl2 mingw-w64-zlib
# mingw-w64-glslang), the host's Vulkan and FFmpeg headers, and the player's own FFmpeg DLLs.
#
# KZ_DLSS_SDK=<NVIDIA DLSS SDK> (default unset: no DLSS), on both routes: the exe has DLSS and nvngx_dlss.dll goes
# beside it (docs/dev/upscalers.md). FSR 3.1 is built from third_party/fidelityfx-fsr3 on both.
set -e
KZ_ROOT=$(cd "$(dirname "$(readlink -f "$0")")/.." && pwd)
. "$KZ_ROOT/tools/env.sh"
HERE="$KZ_ROOT/port/kz1hd"; W="$KZ_WORK"; R="$PS3RECOMP_DIR"
B=${KZ_BUILD:-$KZ_WORK/build-win}
[ -f "$W/lift/gen/ppu_recomp.h" ] || { echo "no lift in $W/lift: run tools/lift.sh first" >&2; exit 1; }
LIFT="-DPS3RECOMP_DIR=$R -DRECOMP_DIR=$W/lift/gen -DSPU_DIR=$W/lift/spu"

if [ "${KZ_WIN_TOOLCHAIN:-pinned}" = system ]; then
    H=$W/win-headers
    mkdir -p "$H"
    [ -d "$H/vulkan" ] || cp -r /usr/include/vulkan /usr/include/vk_video "$H/"
    [ -d "$H/libavcodec" ] || cp -r /usr/include/libavcodec /usr/include/libavformat /usr/include/libavutil \
                                    /usr/include/libswscale /usr/include/libswresample "$H/"
    # shellcheck disable=SC2086  # LIFT is a list of -D options
    cmake -G Ninja -S "$HERE" -B "$B" -DCMAKE_TOOLCHAIN_FILE="$KZ_ROOT/port/cmake/clang-mingw.cmake" \
        -DCMAKE_BUILD_TYPE=Release $LIFT -DPS3RECOMP_RSX_VULKAN=ON -DPS3RECOMP_VULKAN_INCLUDE_DIR="$H" \
        -DKZ_FFMPEG_INCLUDE_DIR="$H" -DPS3RECOMP_DLSS_SDK="${KZ_DLSS_SDK:-}" > /dev/null
    # KZ_JOBS, else kzbuild.jobs(): firstrun.py's cap, not Ninja's default of every thread (#209)
    ninja -C "$B" -j "${KZ_JOBS:-$(cd "$KZ_ROOT/tools" && python3 -c 'import kzbuild; print(kzbuild.jobs({}))')}"
    M=/usr/x86_64-w64-mingw32/bin
    for d in libgcc_s_seh-1.dll libstdc++-6.dll libwinpthread-1.dll libssp-0.dll SDL2.dll zlib1.dll glslang.dll \
             libglslang-default-resource-limits.dll; do
        cp -u "$M/$d" "$B/"
    done
    if [ -n "${KZ_DLSS_SDK:-}" ]; then cp -u "$KZ_DLSS_SDK/lib/Windows_x86_64/rel/nvngx_dlss.dll" "$B/"
    else rm -f "$B/nvngx_dlss.dll"; fi
    ls "$B"/avcodec-*.dll > /dev/null 2>&1 || echo "note: no FFmpeg DLLs in $B (the movies are skipped)"
    echo "built: $B/KZ1HD.exe"
    exit 0
fi

exec python3 "$KZ_ROOT/tools/kzbuild.py" build --win "$@"
