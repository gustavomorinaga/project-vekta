#!/usr/bin/env python3
"""Host test for tools/fpw_steps.py, which reads a KZ_FPW_LOG file (port/kz1hd/native_ppu/fp_camera.cpp): an even
walk of the weapon's root bone gives a jerk far below its step and no uneven pairs; the same walk with steps of 0.20
and 0.04 in turn (the shape reported from the yard of chapter 9) gives a jerk as large as the step and uneven pairs on
almost every frame; the ticks a frame and the frames with the view's shake on are counted. No game data: the logs are
made here."""
import pathlib
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parents[2]
TOOL = ROOT / "tools" / "fpw_steps.py"
HEAD = "frame fp ticks dt shake rx ry rz cx cy cz vx vy vz\n"

fails = 0


def check(cond, what):
    global fails
    if not cond:
        fails += 1
        print("FAIL:", what)
    else:
        print("ok  ", what)


def log(path, steps, shake_from=None):
    x = 0.0
    with open(path, "w", encoding="utf-8") as f:
        f.write(HEAD)
        for i, s in enumerate(steps):
            x += s
            shake = 0.5 if shake_from is not None and i >= shake_from else 0.0
            f.write(f"{i + 1} 17BE2220 1 0.006944 {shake:.5f} {x:.6f} 0.1 -1.6 0 0 0 1 2 3\n")


def run(path):
    r = subprocess.run([sys.executable, str(TOOL), str(path)], capture_output=True, text=True, check=True)
    return {ln.split()[0] + (" " + ln.split()[1] if ln.startswith("shake") else ""): ln for ln in r.stdout.splitlines()}


def field(line, name):
    p = line.split()
    return float(p[p.index(name) + 1])


with tempfile.TemporaryDirectory() as d:
    even, uneven = pathlib.Path(d, "even.fpw"), pathlib.Path(d, "uneven.fpw")
    log(even, [0.12] * 400, shake_from=300)
    log(uneven, [0.20, 0.04] * 200)
    a, b = run(even), run(uneven)
    check("ticks a frame {1: 400}" in a["frames"], "frames and ticks a frame counted")
    check(field(a["all"], "jerk/step") < 0.01 and field(a["all"], "pairs") == 0.0, "an even walk: no jerk, no uneven pairs")
    check(field(b["all"], "jerk/step") > 0.9, "steps of 0.20 and 0.04: the jerk is as large as the step")
    check(field(b["all"], "pairs") > 99.0, "steps of 0.20 and 0.04: nearly every pair uneven")
    check("shake on" in a and field(a["shake on"], "n") >= 95, "the frames with the shake on are split out")

sys.exit(1 if fails else 0)
