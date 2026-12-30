#!/usr/bin/env bash
# Builds and runs test_pad_slow_search.c against the patched tree (tools/ps3recomp-patched.sh first), plain and with
# the thread sanitizer. Needs SDL2's headers and library (CI installs libsdl2-dev).
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
KZ_ROOT="$ROOT"; . "$ROOT/tools/env.sh"
P="$PS3RECOMP_DIR"
[[ -f "$P/libs/input/cellPad.c" ]] || { echo "FAIL: no patched tree at $P; run tools/ps3recomp-patched.sh" >&2; exit 1; }
command -v sdl2-config >/dev/null || { echo "FAIL: sdl2-config not found (install SDL2's development files)" >&2; exit 1; }
out=$(mktemp -d); trap 'rm -rf "$out"' EXIT
build() {   # NAME FLAG...
  local name=$1; shift
  # shellcheck disable=SC2046  # sdl2-config prints several words on purpose
  "${CC:-cc}" -std=gnu17 -O1 -g -UNDEBUG -w "$@" -DPS3RECOMP_PAD_USE_SDL2 \
    -I "$P/include" -I "$P/libs/input" $(sdl2-config --cflags) \
    "$ROOT/tools/tests/test_pad_slow_search.c" $(sdl2-config --libs) -pthread -lm -o "$out/$name"
}
run() {   # COMMAND...: the made-up search lasts 5 s, so 4 s for "exit" proves that nothing waited for it
  timeout 60 "$@" slow
  timeout 60 "$@" quick
  timeout 4 "$@" exit
}
build plain
run "$out/plain"
if [[ -z "${KZ_SANITIZE:-}" ]]; then   # the thread sanitizer does not mix with the others
  build tsan -fsanitize=thread
  noaslr=(setarch "$(uname -m)" -R)    # its shadow memory and a very random address space do not get along
  "${noaslr[@]}" true 2>/dev/null || noaslr=()
  export TSAN_OPTIONS="halt_on_error=1 exitcode=66"
  run "${noaslr[@]}" "$out/tsan"
fi
