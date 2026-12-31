#!/bin/bash
# Checks a Linux release folder assembled with `assemble_payload.py --platform linux --cli` (its folder, or its .tar.xz)
# with no game: copied into a folder with a space and an accent in its path, its manifest agrees, the program, its
# tools and the scripts in scripts/ start from there, the Python scripts that stay (the lift's) find all they import,
# and nothing looks for a script the package does not have (strace, when it is installed: every .py and .sh asked for).
#   toolkit/tests/package-smoke.sh PACKAGE
# WAIT: that tool is still a todo!() stub of the port (toolkit/PORTING.md); run this again when it is in. No home folder,
# screen or network of yours is used. Exit 0 = ok (waiting ones too, counted), 1 = a check failed, 2 = usage.
set -u
[ $# = 1 ] && [ -e "$1" ] || { echo "usage: package-smoke.sh PACKAGE (the --cli Linux folder or its .tar.xz)" >&2; exit 2; }
repo=$(cd "$(dirname "$(readlink -f "$0")")/../.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
box="$tmp/a caf"$'\xc3\xa9'" folder/Project Vekta"
mkdir -p "$box" "$tmp/home"
if [ -d "$1" ]; then cp -a "$1/." "$box"; else tar -xf "$1" -C "$box" --strip-components=1; fi
[ -x "$box/project-vekta" ] && [ ! -e "$box/tools/release/launch.py" ] ||
  { echo "package-smoke: $1 is not a folder of --cli (project-vekta is no program, or launch.py is there)" >&2; exit 2; }
fails=0 waits=0 oks=0
ok() { echo "ok    $1"; oks=$((oks + 1)); }
fail() { echo "FAIL  $1"; shift; printf '%s\n' "$@" | head -12 | sed 's/^/        /'; fails=$((fails + 1)); }
trace=()
command -v strace >/dev/null && trace=(strace -f -qq -e trace=%file -s 4096 -A -o "$tmp/files")

# t WHAT EXIT TEXT COMMAND...: runs it (60 s, no input, no screen, a home of its own); EXIT a list like "0 1", or "any"
# for whatever is no crash; TEXT a pattern its output must have
t() {
  what=$1 want=$2 text=$3
  shift 3
  out=$(cd "$tmp" && env -i PATH=/usr/local/bin:/usr/bin:/bin HOME="$tmp/home" LC_ALL=C.UTF-8 PYTHONDONTWRITEBYTECODE=1 \
        timeout 60 ${trace[@]+"${trace[@]}"} "$@" </dev/null 2>&1)
  rc=$?
  if grep -q "not yet implemented" <<<"$out"; then
    echo "WAIT  $what: a stub: $(grep -o 'src/[a-z_0-9]*\.rs' <<<"$out" | head -1)"; waits=$((waits + 1)); return
  fi
  case " $want " in *" any "*) [ $rc -lt 124 ] ;; *" $rc "*) ;; *) false ;; esac && grep -qE "$text" <<<"$out" &&
    ! grep -qE "panicked at|Traceback|No such file or directory: .*\.(py|sh)" <<<"$out" && { ok "$what"; return; }
  fail "$what: exit $rc (expected $want, with /$text/)" "$out"
}

t "the folder agrees with its manifest" 0 ": ok$" python3 "$repo/tools/release/check_install.py" "$box"
p="$box/project-vekta"
t "--help" 0 "^usage: vekta" "$p" --help
t "--version is the package's" 0 "^vekta $(cat "$box/VERSION")$" "$p" --version
t "an unknown word" 2 "no tool named" "$p" no-such-tool
# with options only, and with no build: the launcher says so, and --dry-run starts nothing
t "--dry-run" "any" "." "$p" --dry-run
t "started through a link" 0 "^vekta $(cat "$box/VERSION")$" sh -c 'ln -s "$1" "$2/link" && "$2/link" --version' - "$p" "$tmp"
for tool in $("$p" --help | sed -n '/^The tools:/,$p' | awk 'NR > 1 { print $1 }'); do
  case $tool in   # four of them take no --help, as the Python tools they stand for
    check-game-files|psarc-ls|console-feed|symbols) t "$tool starts" "0 1 2" "." "$p" "$tool" --help ;;
    *) t "$tool --help" 0 "^usage: " "$p" "$tool" --help ;;
  esac
done
t "scripts/play.sh --dry-run" "any" "." "$box/scripts/play.sh" --dry-run
t "scripts/prepare.sh: a copy that is not there is one Reason line" "any" "^Reason: " \
  "$box/scripts/prepare.sh" --game "$tmp/no copy here"
t "scripts/run.sh --help" 0 "^usage: " "$box/scripts/run.sh" --help
t "scripts/support.sh" "any" "." "$box/scripts/support.sh" --out "$tmp/home"
# tools that need no game
t "fetch-toolchain --check: every script the manifest names is there" 0 "ok" "$p" fetch-toolchain --check
t "check-game-files, no game" 1 "MISSING .*EBOOT.elf" "$p" check-game-files --root "$box" --work "$box/work"
t "precheck" "any" "." "$p" precheck --root "$box"
t "oneq find" 0 "^oneq=1" "$p" oneq find
t "kzbuild env" 0 "^KZ_WORK=$box/work$" "$p" kzbuild env
t "gen-hle-nids" 0 "" "$p" gen-hle-nids --out "$tmp/nids.cpp" --all
# the lift's Python: each script of the package starts with all it imports. ps3recomp's own smoke title, an ELF made
# here, then goes through the PPU half of the lift
r="$box/work/ps3recomp-patched/tools"
for f in "$box"/tools/*.py "$r"/*.py; do
  t "python: ${f##*/}" 0 "" python3 -c 'import ast, os, sys
sys.path.insert(0, os.path.dirname(sys.argv[1])); sys.path.insert(0, sys.argv[2])
for n in ast.walk(ast.parse(open(sys.argv[1], encoding="utf-8").read())):   # also what a function imports later
    for m in [a.name for a in n.names] if isinstance(n, ast.Import) else [n.module] if isinstance(n, ast.ImportFrom) else []:
        __import__(m)' "$f" "$r"
done
mkdir -p "$tmp/lift"
e="$tmp/lift/smoke.elf"
t "the smoke title's ELF" 0 "" python3 "$r/make_smoke_elf.py" --out "$e" --header "$tmp/lift/smoke.h"
t "ppu_loader.py" 0 "" python3 "$r/ppu_loader.py" "$e" -o "$tmp/lift/"
t "find_functions.py" 0 "" python3 "$r/find_functions.py" "$e" --seed-json "$tmp/lift/smoke.functions.json" \
  --output "$tmp/lift/functions.json"
t "ppu_lifter.py" 0 "" python3 "$r/ppu_lifter.py" "$e" --functions "$tmp/lift/functions.json" --output "$tmp/lift/gen/"
t "gen_hle_nids.py" 0 "" python3 "$r/gen_hle_nids.py" --out "$tmp/lift/nids.cpp" --all

if [ ${#trace[@]} = 0 ]; then
  echo "note  no strace here: only the messages were looked at for missing scripts"
else
  # a script of the package that was asked for and is not there (strace writes the accent in octal)
  gone=$(grep -a ENOENT "$tmp/files" | sed 's/\\303\\251/'$'\xc3\xa9''/g' |
         grep -aoE '"[^"]*/Project Vekta/[^"]*\.(py|sh)"' | sed 's/.*Project Vekta.//; s/"$//' | sort | uniq -c |
         grep -vE ' tools/(kzbuild|check-game-files|psarc_ls|edition_map)\.py$')   # asked for only to know a source clone
  if [ -z "$gone" ]; then ok "no script the package lacks was looked for"; else fail "looked for, and not in the package:" "$gone"; fi
fi
echo "package-smoke: $oks ok, $waits waiting for the port, $fails failed"
[ "$fails" = 0 ]
