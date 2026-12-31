#!/usr/bin/env python3
"""Host test for tools/fpw_bob.py: a camera bone that swings 0.05 up and down at 2.4 Hz while running, and stands still
otherwise, is found with that size and frequency under "run" and with none under "still"; scoped frames, a dead player
and a stretch too short are left out; a log of an older build is refused. No game data: the logs are made here."""
import math
import pathlib
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parents[2]
TOOL = ROOT / "tools" / "fpw_bob.py"
HEAD = ("frame fp dt bones m00 m01 m02 m10 m11 m12 m20 m21 m22 mx my mz speed alive stance sprint scope use weapon\n")
fails = 0


def check(cond, what):
    global fails
    print("ok  " if cond else "FAIL:", what)
    fails += not cond


def log(path, parts):
    """parts: (seconds, bob height, speed, alive, stance, sprint, scope, weapon)"""
    n, dt = 0, 1 / 60
    with open(path, "w", encoding="utf-8") as f:
        f.write(HEAD)
        for sec, h, speed, alive, stance, sprint, scope, weapon in parts:
            for i in range(round(sec / dt)):
                n += 1
                z = 1.62 + h * math.sin(2 * math.pi * 2.4 * i * dt)
                f.write(f"{n} 17BE2220 {dt:.6f} 57 1 0 0 0 1 0 0 0 1 0 0.05 {z:.6f} {speed} {alive} {stance} {sprint} "
                        f"{scope} 0 {weapon}\n")


def run(path):
    return subprocess.run([sys.executable, str(TOOL), str(path)], capture_output=True, text=True)


with tempfile.TemporaryDirectory() as d:
    p = pathlib.Path(d) / "a.fpw"
    log(p, [(4, 0, 0, 1, 4, 0, 0, 1), (5, 0.05, 5, 1, 4, 0, 0, 1), (4, 0.05, 5, 1, 4, 0, 2, 1), (4, 0.05, 5, 0, 4, 0, 0, 1),
            (1, 0.05, 2, 1, 2, 0, 0, 1), (4, 0.08, 7, 1, 4, 1, 0, 2)])
    r = run(p)
    rows = {tuple(ln.split()[:4]): ln.split() for ln in r.stdout.splitlines()[1:]}
    check(r.returncode == 0 and set(rows) == {("1", "57", "stand", "still"), ("1", "57", "stand", "run"),
                                              ("2", "57", "stand", "sprint")},
          "still, run and sprint found; scoped, dead and short stretches left out")
    q = rows.get(("1", "57", "stand", "run"), ["0"] * 13)
    check(abs(float(q[10]) - 0.05) < 0.003 and abs(float(q[11]) - 2.4) < 0.11, "the run's bob: 0.05 at 2.4 Hz")
    check(float(q[6]) == 0 and float(q[8]) == 0, "nothing sideways")
    q = rows.get(("1", "57", "stand", "still"), ["9"] * 13)
    check(float(q[10]) == 0 and float(q[12]) == 0, "standing still: none")
    p.write_text("frame fp dt bones\n1 17BE2220 0.016 57\n", encoding="utf-8")
    r = run(p)
    check(r.returncode != 0 and "older build" in r.stderr, "a log without the camera bone is refused")
sys.exit(1 if fails else 0)
