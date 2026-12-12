#!/bin/bash
# Soak test: a recorded route replayed in a loop (KZ_ROUTE_LOOP, loose, God mode) for hours,
# headless, sampling the game's memory every few seconds.
#
#   tools/perf/soak.sh <binary> <route> <level n> <hours> [out dir]
#
# The start is the one tools/perf/route_play.sh makes (which this script runs): ROUTE_SAVE, a saved profile's
# savedata folder, copied into the test VFS (KZ_VFS, never the player's), then level n from the top of its level
# list, Normal. Writes to <out dir> (default soak-<date> in the working directory):
#   game.log     the game's output: a [route] and [perf] summary for each loop
#   samples.csv  every SOAK_EVERY seconds (default 30): RSS, threads, fds, VRAM (nvidia-smi)
#   frames.txt   each loop's present intervals (KZ_PERF_OUT)
#   game.cpu     every thread's CPU time once a second (route_play.sh)
# and ends with tools/perf/frametimes.py soak <out dir>: memory growth per hour and fps per loop.
# Benchmarks must not overlap: run it under the shared lock, e.g.
#   flock <repo>/work/bench.lock tools/perf/soak.sh ...
set -u
[ $# -ge 4 ] || { echo "usage: tools/perf/soak.sh <binary> <route> <level n> <hours> [out dir]" >&2; exit 2; }
bin=$(readlink -f "$1"); route=$(readlink -f "$2"); n=$3; hours=$4
here=$(cd "$(dirname "$(readlink -f "$0")")/../.." && pwd)
out=$(readlink -m "${5:-soak-$(date +%Y%m%d-%H%M)}")
every=${SOAK_EVERY:-30}
mkdir -p "$out"; : > "$out/frames.txt"
pidfile=$out/game.pid; rm -f "$pidfile"
ROUTE_MAX=$(awk "BEGIN{printf \"%d\", $hours * 3600 + 600}") \
EXTRA_ENV="KZ_ROUTE_LOOP=1000000 KZ_PERF_OUT=$out/frames.txt ${EXTRA_ENV:-}" \
  "$here/tools/perf/route_play.sh" "$bin" "$route" "$n" "$out/game" > /dev/null &
runner=$!
for _ in $(seq 60); do [ -s "$pidfile" ] && break; sleep 1; done
[ -s "$pidfile" ] || { echo "soak: the game did not start (see $out/game.log)" >&2; wait "$runner"; exit 1; }
pid=$(cat "$pidfile")
echo "t_s,rss_mb,threads,fds,vram_mb,loops" > "$out/samples.csv"
t0=$(date +%s); end=$((t0 + $(awk "BEGIN{printf \"%d\", $hours * 3600}")))
while kill -0 "$pid" 2>/dev/null && [ "$(date +%s)" -lt "$end" ]; do
    # C locale: mawk prints the user's decimal comma (pt_BR), which splits the CSV row
    rss=$(LC_ALL=C awk '/^VmRSS/{print $2/1024}' "/proc/$pid/status" 2>/dev/null)
    thr=$(awk '/^Threads/{print $2}' "/proc/$pid/status" 2>/dev/null)
    fds=$(find "/proc/$pid/fd" -mindepth 1 -maxdepth 1 2>/dev/null | wc -l)
    # the process table of nvidia-smi: "... <pid> <type> <name> <n>MiB |"
    vram=$(nvidia-smi 2>/dev/null | awk -v p="$pid" '$5 == p { v = $(NF-1); sub(/MiB/, "", v); print v }')
    loops=$(grep -ac '^\[route\] loop' "$out/game.log")
    echo "$(( $(date +%s) - t0 )),${rss:-0},${thr:-0},$fds,${vram:-0},$loops" >> "$out/samples.csv"
    sleep "$every"
done
kill -9 "$pid" 2>/dev/null; wait "$runner" 2>/dev/null
python3 "$here/tools/perf/frametimes.py" soak "$out"
