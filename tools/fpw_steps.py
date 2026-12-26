#!/usr/bin/env python3
"""Reads a KZ_FPW_LOG file (port/kz1hd/native_ppu/fp_camera.cpp) and says how evenly the first-person weapon moves on
the screen: the arms' root bone in the view's frame, one row a frame.

    python3 tools/fpw_steps.py <log> [--from N] [--to N]

Per frame the step is the distance the root moved in the view since the frame before, and the jerk the size of its
second difference (|r[i] - 2 r[i-1] + r[i-2]|). Smooth motion has a jerk well below its step; steps such as 0.20 then
0.04 have a jerk as large as the step. It prints the frames, the ticks a frame took, the median step and jerk (with
the jerk over the step, the number that compares runs), the share of frame pairs whose steps differ more than 3 times
(both above 1 mm), and the same split by whether the view's shake (fp+0x2D4) was on. Standard library only.
"""
import argparse
import math
import statistics


def read(path, lo, hi):
    rows = []
    with open(path, encoding="utf-8", errors="replace") as f:
        head = f.readline().split()
        for line in f:
            p = line.split()
            if len(p) != len(head):
                continue
            r = dict(zip(head, p))
            fr = int(r["frame"])
            if fr < lo or (hi and fr > hi):
                continue
            rows.append((fr, int(r["ticks"]), float(r["shake"]), (float(r["rx"]), float(r["ry"]), float(r["rz"]))))
    return rows


def summary(rows):
    steps, jerks, uneven, pairs = [], [], 0, 0
    for i in range(2, len(rows)):
        a, b, c = rows[i - 2][3], rows[i - 1][3], rows[i][3]
        if rows[i][0] != rows[i - 1][0] + 1 or rows[i - 1][0] != rows[i - 2][0] + 1:
            continue
        s1 = math.dist(a, b)
        s2 = math.dist(b, c)
        steps.append(s2)
        jerks.append(math.dist((0, 0, 0), tuple(c[k] - 2 * b[k] + a[k] for k in range(3))))
        if s1 > 1e-3 and s2 > 1e-3:
            pairs += 1
            if max(s1, s2) > 3 * min(s1, s2):
                uneven += 1
    if not steps:
        return None
    ms, mj = statistics.median(steps), statistics.median(jerks)
    return {"n": len(steps), "step": ms, "jerk": mj, "ratio": mj / ms if ms else float("nan"),
            "uneven": uneven / pairs if pairs else float("nan"), "pairs": pairs}


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("log")
    ap.add_argument("--from", dest="lo", type=int, default=0)
    ap.add_argument("--to", dest="hi", type=int, default=0)
    a = ap.parse_args()
    rows = read(a.log, a.lo, a.hi)
    ticks = {}
    for r in rows:
        ticks[r[1]] = ticks.get(r[1], 0) + 1
    print(f"frames {len(rows)}  ticks a frame {dict(sorted(ticks.items()))}")
    for name, part in (("all", rows), ("shake on", [r for r in rows if r[2] > 0]),
                       ("shake off", [r for r in rows if r[2] <= 0])):
        s = summary(part)
        if s:
            print(f"{name:9}  n {s['n']}  step {s['step']:.5f}  jerk {s['jerk']:.5f}  jerk/step {s['ratio']:.3f}"
                  f"  uneven pairs {100 * s['uneven']:.1f} % of {s['pairs']}")


if __name__ == "__main__":
    main()
