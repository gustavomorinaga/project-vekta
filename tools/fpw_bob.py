#!/usr/bin/env python3
"""Reads a KZ_FPW_LOG file (port/kz1hd/native_ppu/fp_camera.cpp) and says how much the first-person camera bobs, by
weapon and by what the player is doing.

    python3 tools/fpw_bob.py <log>

The view is built from the camera bone in the body's frame (fp+0x220), so the player's own turning and walking are not
in it. A stretch is at least 1.5 s with the same weapon, stance and movement, alive, unscoped and with no use action;
its first 0.3 s are left out (the change of pose). For the bone's place (x, y, z, game units) and its turn against the
stretch's mean (degrees, all axes together) it prints the range, half of the 5th to 95th percentile, and the strongest
frequency from 0.4 to 8 Hz. Standard library only.
"""
import argparse
import cmath
import math
import statistics

MIN_S, SKIP_S = 1.5, 0.3
STANCE = {4: "stand", 2: "crouch", 1: "prone"}


def state(r):
    """what the player is doing, or None for a frame that is not plain movement"""
    if r["alive"] != 1 or r["scope"] != 0 or r["use"] != 0 or r["stance"] not in STANCE:
        return None
    move = "still" if r["speed"] < 0.3 else "sprint" if r["sprint"] else "walk" if r["speed"] < 3.5 else "run"
    return int(r["weapon"]), int(r["bones"]), STANCE[r["stance"]], move


def stretches(path):
    with open(path, encoding="utf-8", errors="replace") as f:
        head = f.readline().split()
        if "mx" not in head:
            raise SystemExit(f"{path}: no camera bone in this log (made by an older build)")
        keys = [k for k in head if k != "fp"]
        cur, last = [], None
        for line in f:
            p = line.split()
            if len(p) != len(head):
                continue
            r = {k: float(v) for k, v in zip(head, p) if k in keys}
            s = state(r)
            if cur and (s != last or r["frame"] != cur[-1]["frame"] + 1):
                yield last, cur
                cur = []
            if s is not None:
                cur.append(r)
            last = s
        if cur:
            yield last, cur


def swing(v):
    q = sorted(v)
    return (q[(len(q) - 1) * 95 // 100] - q[(len(q) - 1) * 5 // 100]) / 2


def peak(t, v):
    m = statistics.fmean(v)
    return max((abs(sum((a - m) * cmath.exp(-2j * math.pi * hz / 10 * u) for a, u in zip(v, t))), hz / 10)
               for hz in range(4, 81))[1]


def turn(rows):
    """each frame's angle to the mean direction, summed over the bone's three axes as a small rotation would be"""
    ax = [[(r[f"m{i}0"], r[f"m{i}1"], r[f"m{i}2"]) for i in range(3)] for r in rows]
    mean = [[statistics.fmean(a[i][k] for a in ax) for k in range(3)] for i in range(3)]
    return [math.degrees(math.sqrt(sum(math.dist(a[i], mean[i]) ** 2 for i in range(3)) / 2)) for a in ax]


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("log")
    out = {}
    for s, rows in stretches(ap.parse_args().log):
        t = [0.0]
        for r in rows[1:]:
            t.append(t[-1] + r["dt"])
        if s is None or t[-1] < MIN_S:
            continue
        first = next(i for i, u in enumerate(t) if u >= SKIP_S)
        rows, t = rows[first:], t[first:]
        o = [t[-1] - t[0]]
        for k in ("mx", "my", "mz"):
            v = [r[k] for r in rows]
            o += [swing(v), peak(t, v)]
        o.append(max(turn(rows)))
        out.setdefault(s, []).append(o)
    if not out:
        raise SystemExit("no stretch of plain movement of 1.5 s or more")
    print("weapon bones stance move   n  seconds  x      Hz   y      Hz   z      Hz   turn")
    for s in sorted(out):
        o = out[s]
        m = [statistics.median(c) for c in zip(*o)]
        print(f"{s[0]:>6} {s[1]:>5} {s[2]:<6} {s[3]:<6} {len(o):>2} {sum(c[0] for c in o):>7.1f}  "
              f"{m[1]:.3f} {m[2]:>4.1f}  {m[3]:.3f} {m[4]:>4.1f}  {m[5]:.3f} {m[6]:>4.1f}  {m[7]:.1f}")


if __name__ == "__main__":
    main()
