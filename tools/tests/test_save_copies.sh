#!/usr/bin/env bash
# Builds and runs test_save_copies.c against port/kz1hd/save_copies.h on made-up saves in a temporary folder, checks that
# the header compiles as C++ too, and that main.cpp gives its hook to cellSaveData.c (patch 3055) before the game runs.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
out=$(mktemp -d); trap 'rm -rf "$out"' EXIT
mkdir "$out/saves"
"${CC:-cc}" -std=gnu17 -O1 -UNDEBUG -Wall -Wextra -Werror -I "$ROOT/port/kz1hd" "$ROOT/tools/tests/test_save_copies.c" -o "$out/t"
timeout 60 "$out/t" "$out/saves"
printf '#include "save_copies.h"\nint main() { kz_save_copy_hook("", ""); }\n' > "$out/t.cpp"
"${CXX:-c++}" -std=gnu++20 -Wall -Wextra -Werror -I "$ROOT/port/kz1hd" "$out/t.cpp" -o "$out/tpp"
M="$ROOT/port/kz1hd/main.cpp"
set_at=$(grep -n '^    cellSaveData_set_before_write(kz_save_copy_hook);' "$M" | cut -d: -f1)
run_at=$(grep -n 'dispatching entry OPD' "$M" | cut -d: -f1)
[[ -n "$set_at" && -n "$run_at" && "$set_at" -lt "$run_at" ]] ||
    { echo "FAIL: main.cpp does not set the hook before the game runs"; exit 1; }
