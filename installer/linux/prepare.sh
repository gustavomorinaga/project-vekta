#!/bin/sh
# Project Vekta, Linux release folder (scripts/prepare.sh): checks your files and builds without a window or a question
# (tools/release/launch.py --prepare), for a launcher. Prints "progress <0..1> <text>" lines and, on a failure, one
# "reason <text>" line; exit 0 when built, else a code of port/kz1hd/kz_exit.h. Its options pass through: --game DIR,
# --eboot FILE, --psarc FILE, --rpcs3 [DIR], --disc PATH, --timeout SECS. Runs on the folder's own Python.
here=$(cd "$(dirname "$(readlink -f "$0")")/.." && pwd)
cd "$here" || exit 1
py="$here/work/toolchain-cache/python-linux/bin/python3.13"   # the bundled Python (toolchain.json python-linux)
[ -x "$py" ] ||
  { echo "reason the bundled Python is missing ($py): unpack the whole release again"; exit 1; }
exec "$py" "$here/tools/release/launch.py" --root "$here" --prepare "$@"
