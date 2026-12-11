#!/usr/bin/env python3
"""The route registry (tools/perf/routes.tsv) and the acceptance of a replay against it.

    routes.py path <name>               the route file of a registered name: $KZ_ROUTES/<name>.route
                                        (KZ_ROUTES default: $KZ_WORK/routes, or work/routes); exit 1 if unknown
    routes.py check <name> <log>...     PASS or FAIL for each replay log; exit 1 if any fails

A replay passes when its log (port/kz1hd/route.cpp's [route] lines) shows a full replay, "replay ended" with every
route event consumed and no desync, the registered frame and event counts, and an outcome the registry accepts:
"none" (no difference from the route; it passes on every route that accepts anything) or the first difference as rng@<line>=<now> (the global random generator
0x012D8018, "random state ... differs"), rng2@<line>=<now> ("second random state differs") or pos@<line> ("position
differs"); the first is the one with the lowest route line. A route not in the registry accepts only "none".
KZ_ROUTE_REGISTRY names another registry file (the host test uses it). docs/dev/perf-bench.md, "The route registry".
"""
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
COLS = ("name", "level", "phase", "tick_hz", "rebased", "measures", "frames", "events", "accept", "save", "notes")

SUMMARY = re.compile(r"^\[route\] replay (ended|desynced|stuck[^:]*): (\d+) frames in [^\n]*?(?:, (\d+) of (\d+) events)?"
                     r"( \(loose: desynced[^\n]*)?$", re.M)
DIFFS = (  # (kind, pattern): each gives the route line and, for the generators, the value now
    ("rng", re.compile(r"^\[route\] random state 0x012D8018 differs at line (\d+) after \d+ frames: recorded \w+, now (\w+)", re.M)),
    ("rng", re.compile(r"^\[route\] random state differs as frame \d+ starts \(line (\d+)\): recorded \w+, now (\w+)", re.M)),
    ("rng2", re.compile(r"^\[route\] second random state differs as frame \d+ starts \(line (\d+)\): recorded \w+, now (\w+)", re.M)),
    ("pos", re.compile(r"^\[route\] position differs at line (\d+) ", re.M)),
)


def load(path=None):
    """{name: row dict} from the registry; accept as a list of signatures"""
    path = path or os.environ.get("KZ_ROUTE_REGISTRY") or os.path.join(HERE, "routes.tsv")
    rows = {}
    for line in open(path, encoding="utf-8"):
        line = line.rstrip("\n")
        if not line or line.startswith("#") or line.startswith("name\t"):
            continue
        f = line.split("\t")
        if len(f) != len(COLS):
            raise ValueError(f"{path}: {len(f)} columns, not {len(COLS)}: {line[:60]}")
        r = dict(zip(COLS, f))
        r["accept"] = [] if r["accept"] == "-" else r["accept"].split(",")
        rows[r["name"]] = r
    return rows


def outcome(text):
    """What a replay log shows: None if no summary line, else a dict with how, frames, events, of, loose, signature"""
    m = None
    for m in SUMMARY.finditer(text):
        pass   # the last summary: a log has one per replay
    if not m:
        return None
    first = None
    for kind, rx in DIFFS:
        for d in rx.finditer(text):
            line = int(d[1])
            sig = f"{kind}@{line}" + (f"={d[2]}" if kind != "pos" else "")
            if first is None or line < first[0]:
                first = (line, sig)
    return {"how": m[1], "frames": int(m[2]), "events": int(m[3]) if m[3] else None,
            "of": int(m[4]) if m[4] else None, "loose": bool(m[5]), "signature": first[1] if first else "none"}


def accept(text, row):
    """(True, signature) or (False, the reason) for one replay log; row None = a route not in the registry"""
    o = outcome(text)
    if o is None:
        return False, "no [route] summary: the replay did not finish"
    if o["how"] != "ended" or o["loose"] or re.search(r"^\[route\] (first )?desync at line", text, re.M):
        return False, f"the replay desynced ({o['how']}{', loose' if o['loose'] else ''})"
    if o["events"] is not None and o["events"] != o["of"]:
        return False, f"{o['events']} of {o['of']} events replayed"
    accepted = row["accept"] if row else ["none"]
    if row:
        for key in ("frames", "events"):
            if row[key] != "-" and str(o[key]) != row[key]:
                return False, f"{o[key]} {key}, the registry says {row[key]}"
    # an exact replay is the route itself: it passes on every route that accepts anything (not a source route)
    if o["signature"] not in accepted and not (o["signature"] == "none" and accepted):
        return False, f"outcome {o['signature']} is not accepted ({','.join(accepted) or '-'})"
    return True, o["signature"]


def route_path(name):
    base = os.environ.get("KZ_ROUTES") or os.path.join(os.environ.get("KZ_WORK") or os.path.join(HERE, "..", "..", "work"),
                                                       "routes")
    return os.path.join(base, name + ".route")


def main(argv):
    if len(argv) == 2 and argv[0] == "path":
        if argv[1] not in load():
            sys.exit(f"routes.py: {argv[1]} is not in the route registry (tools/perf/routes.tsv)")
        print(os.path.normpath(route_path(argv[1])))
        return 0
    if len(argv) >= 3 and argv[0] == "check":
        row = load().get(argv[1])
        if row is None:
            print(f"routes.py: {argv[1]} is not in the registry: only an exact replay (none) passes")
        bad = 0
        for log in argv[2:]:
            ok, why = accept(open(log, errors="replace").read(), row)
            bad += not ok
            print(f"{'PASS' if ok else 'FAIL'} {log}: {why}")
        return 1 if bad else 0
    sys.exit(__doc__)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
