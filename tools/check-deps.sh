#!/usr/bin/env bash
# Checks that the tools and libraries docs/BUILDING.md lists are there, before a lift or a build fails half-way.
# Prints one line per item and exits 1 when something required is missing. Reads nothing of the game.
#   tools/check-deps.sh [--win] [--dev] [--json]
#     --win   also checks the Windows cross build (tools/build-win.sh)
#     --dev   also lists the optional debugging and measuring tools (docs/dev/tooling.md)
#     --json  one JSON document on stdout instead of the table: {"schema_version": 1, "report": "check-deps", "ok": ...,
#             "items": [{"status": "ok"|"MISSING"|"optional", "name": ..., "hint": ...}]}; the exit code is the same
set -uo pipefail
KZ_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
. "$KZ_ROOT/tools/env.sh"
WIN=0; DEV=0; JSON=0
for a in "$@"; do
  case "$a" in
    --win) WIN=1 ;; --dev) DEV=1 ;; --json) JSON=1 ;;
    *) echo "usage: tools/check-deps.sh [--win] [--dev] [--json]" >&2; exit 2 ;;
  esac
done
missing=0
items=()
jstr() { local s=${1//\\/\\\\}; s=${s//\"/\\\"}; printf '"%s"' "$s"; }
row() {
  if (( JSON )); then items+=("{\"status\": $(jstr "$1"), \"name\": $(jstr "$2"), \"hint\": $(jstr "$3")}")
  else printf '%-9s %-34s %s\n' "$1" "$2" "$3"; fi
}
need() {   # need <name> <hint> <test...>: required
  local name=$1 hint=$2; shift 2
  if "$@" >/dev/null 2>&1; then row ok "$name" ""; else row MISSING "$name" "$hint"; missing=1; fi
}
want() {   # want <name> <hint> <test...>: optional
  local name=$1 hint=$2; shift 2
  if "$@" >/dev/null 2>&1; then row ok "$name" ""; else row optional "$name" "$hint"; fi
}
pc() { pkg-config --exists "$1"; }
# glslang's CMake package (glslang-dev, glslang-devel): without it CMake leaves glslang_DIR-NOTFOUND, the guest
# programs are a stub and every frame comes out black (2026-12-09); glslangValidator alone does not show that
glslang_dev() {
  local d
  for d in /usr/lib/cmake /usr/lib64/cmake /usr/lib/*-linux-gnu/cmake /usr/local/lib/cmake /usr/share/cmake; do
    [[ -f "$d/glslang/glslang-config.cmake" || -f "$d/glslang/glslangConfig.cmake" ]] && return 0
  done
  return 1
}
py_ok() { "$1" -c 'import sys; sys.exit(sys.version_info < (3, 10))'; }

need "clang, clang++"                "clang (Arch: clang)"                    command -v clang clang++
need "lld"                           "lld (Arch: lld)"                        command -v ld.lld
need "Python 3.10+"                  "python3 (Arch: python)"                 py_ok python3
need "venv (work/venv)"              "python3 -m venv work/venv (BUILDING.md, step 2)"  test -x "$KZ_WORK/venv/bin/python"
need "CMake"                         "work/venv/bin/pip install cmake"        command -v cmake
need "Ninja"                         "work/venv/bin/pip install ninja"        command -v ninja
need "pkg-config"                    "pkgconf (Arch: pkgconf)"                command -v pkg-config
need "SDL2"                          "sdl2-compat or SDL2 development files"  pc sdl2
need "zlib"                          "zlib development files"                 pc zlib
need "Vulkan headers"                "vulkan-headers"                         test -f /usr/include/vulkan/vulkan.h
need "Vulkan loader"                 "vulkan-icd-loader"                      pc vulkan
need "glslang"                       "glslang (glslangValidator)"             command -v glslangValidator
need "glslang development files"     "glslang-dev (Debian, Ubuntu), glslang-devel (Fedora), glslang (Arch)"  glslang_dev
want "FFmpeg (movies)"               "ffmpeg; without it the movies are skipped"  pc libavcodec
want "llvm-profdata (tools/pgo.sh)"  "llvm"                                   command -v llvm-profdata
want "bwrap (tools/sandbox.sh)"      "bubblewrap"                             command -v bwrap
if (( WIN )); then
  # The pinned toolchain and libraries come from tools/release/toolchain.json (fetched on the first build);
  # KZ_WIN_TOOLCHAIN=system uses the distribution's mingw-w64 packages instead.
  if [[ "${KZ_WIN_TOOLCHAIN:-pinned}" == system ]]; then
    need "MinGW-w64 sysroot"         "mingw-w64-gcc"                          test -d /usr/x86_64-w64-mingw32/include
    need "SDL2 for MinGW"            "mingw-w64-sdl2 (AUR)"                   test -f /usr/x86_64-w64-mingw32/lib/pkgconfig/sdl2.pc
    need "zlib for MinGW"            "mingw-w64-zlib (AUR)"                   test -f /usr/x86_64-w64-mingw32/lib/pkgconfig/zlib.pc
  else
    want "pinned Windows toolchain"  "fetched by tools/build-win.sh on its first run (network)" \
      test -d "${KZ_WORK:-work}/toolchain-cache/llvm-mingw-linux/bin"
  fi
  want "Wine (tools/wine-test.sh)"   "wine; or --proton with a Proton folder" command -v "${KZ_WINE:-wine}"
fi
if (( DEV )); then
  # what docs/dev/measuring.md, testing.md and the debugging notes use; none is needed to build or play
  want "perf (profiling)"             "perf (Arch: perf); kernel.perf_event_paranoid <= 1 for user profiles" command -v perf
  want "gdb"                          "gdb"                                    command -v gdb
  want "lldb"                         "lldb"                                   command -v lldb
  want "eu-stack (thread stacks)"     "elfutils"                               command -v eu-stack
  want "renderdoccmd (KZ_RENDERDOC)"  "renderdoc"                              command -v renderdoccmd
  want "tracy-capture (KZ_TRACY_DIR)" "tracy, the same version as the checkout built in" command -v tracy-capture
  want "Vulkan validation layer"      "vulkan-validation-layers"               test -f /usr/share/vulkan/explicit_layer.d/VkLayer_khronos_validation.json
  want "nvidia-smi (soak VRAM)"       "the NVIDIA driver's utilities; other GPUs: no VRAM column" command -v nvidia-smi
fi
if (( JSON )); then
  ok=true; (( missing )) && ok=false
  printf '{"schema_version": 1, "report": "check-deps", "ok": %s, "items": [' "$ok"
  sep=""; for i in "${items[@]}"; do printf '%s\n  %s' "$sep" "$i"; sep=","; done
  printf '\n]}\n'
  exit "$missing"
fi
(( missing )) && echo "check-deps: something required is missing (docs/BUILDING.md, step 2)" || echo "check-deps: ok"
exit "$missing"
