#!/bin/sh
# Project Vekta, Linux release folder (scripts/support.sh): makes the support package, one zip of the logs, the crash
# reports and the settings for a bug report (tools/release/launch.py --support-package, as ./project-vekta
# --support-package), in your home folder's Desktop (else the home folder); --out DIR puts it elsewhere. Your home
# folder is written as ~, and it holds no saves and no game files. Nothing is sent anywhere: you attach the zip.
here=$(cd "$(dirname "$(readlink -f "$0")")/.." && pwd)
cd "$here" || exit 1
py="$here/work/toolchain-cache/python-linux/bin/python3.13"   # the bundled Python (toolchain.json python-linux)
[ -x "$py" ] ||
  { echo "support.sh: the bundled Python is missing ($py): unpack the whole release again" >&2; exit 1; }
exec "$py" "$here/tools/release/launch.py" --root "$here" --support-package "$@"
