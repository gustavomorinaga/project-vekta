#!/usr/bin/env python3
"""The sweep: every campaign section and every multiplayer mode and map cell of tools/perf/sweep.tsv opened from the
game's menus, one headless game run each, with a .run.json per cell (docs/dev/perf-bench.md, "The sweep"). Needs the
game and a GPU; not a host test (tools/tests/test_perf_sweep.py checks everything here that needs no game).

    tools/perf/sweep.py --list [CELL...]
    tools/perf/sweep.py --out DIR --dry-run [CELL...]
    tools/perf/sweep.py --out DIR --vfs TEST_VFS [--bin KZ1HD] [--save SAVEDATA] [CELL...]
    tools/perf/sweep.py --out DIR --vfs TEST_VFS --chain N [--shards M] [--play S] [--movies] [CELL...]

CELL: a cell's name or a pattern on it (c3.*, mp-TDM-*), or a kind (campaign, mp); none = all 73. Each cell: the test
VFS's kz1hd_pc.ini rewritten (1280x720, 60 fps limit, V-Sync off) and its savedata replaced (campaign: none, a fresh
profile with KZ_UNLOCK_LEVELS=1 and KZ_DEBUG_MENU=1, whose main menu then opens a list of every level and its
sections on SQUARE; mp: a copy of --save, a savedata folder, put under the name its PARAM.SFO gives as route_play.sh
does), the menus walked on PAD_FILE, then 64 s measured in play while the player walks and turns (PAD_STICK_FILE),
God mode (KZ_DEBUG_GOD). The cell passes when the game is alive at the end of the 64 s and the game clock ran at 60
ticks a second (within 3 %) over them; fps is the flips over the same span ([kz-stats]).
Files in DIR, per cell: <name>.log (the game's output), <name>.driver.txt (each step, with the [kz-stats] line at the
marks), <name>.run.json (tools/perf/run_manifest.py: commit, binary, GPU and driver, the session; the note holds the
result), <name>.<shot>.ppm (PS3RECOMP_VK_DUMP_TRIGGER: the menu where the cell is picked, play0 and play1 at the start
and end of the 64 s); results.tsv, a line per cell. A cell with its .run.json in DIR is not run again (the sweep can
be restarted); delete the file to redo it.
Each cell waits for the shared benchmark lock (BENCH_LOCK, default $KZ_WORK/bench.lock or work/bench.lock: one game at
a time on the machine), then until the CPU package is under --cool degrees (lm-sensors' "Package id 0"; 0 = no wait),
and runs on --cores. The game's other variables come from the environment (an A/B of a switch: export it).

--chain N (campaign cells only) plays up to N sections that follow each other in one game run (a shard). Each section is
walked for --play seconds, then ended with the game's own cheat byte 4 (KZ_POKE; see Chain), and the run goes on as a
player would: the end movie, VICTORY, Continue, the save, the next section. A section passes when it was the right one,
its clock ran at 60 ticks a second, its end movie opened (if it has one), the save was written and counts it as finished,
and the next section came into play (after the last one: the main menu). This checks the ending sequence, not that a
player can complete the section: its objectives are never played. A section that fails ends its game, and the next shard
starts at the section after it. A shard's <first cell>.log, .driver.txt are its game's; every section has its own
.run.json (with a "chain" object), pictures and line in results.tsv. --shards M stops after M games; the same command
again goes on. Time limits count the game's [kz-stats] lines, so a game paused by a heat guard (SIGSTOP) fails nothing;
only --secs is wall time.
"""
import argparse
import collections
import contextlib
import fcntl
import fnmatch
import json
import os
import re
import shutil
import signal
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, HERE)
sys.path.insert(0, os.path.join(ROOT, "tools"))
import edition_map  # noqa: E402
import run_manifest  # noqa: E402

COLS = ("name", "kind", "row1", "row2", "label", "level")
START, X, SQ, DOWN = 0x0008, 0x4000, 0x8000, 0x0040
EDITIONS = ("NPUA80856", "BCUS98116", "NPEA00418", "BCES01743")
INI = {"display": "window", "resolution": "1280x720", "fps_limit": "60", "vsync": "off", "intro": "off",
       "widescreen": "on", "aspect": "auto", "scale": "100", "upscaler": "linear", "temporal": "off", "overlay": "off",
       "reflex": "off", "controllers": "merged", "antialiasing": "mlaa"}
HZ = 60   # the game clock at the 60 fps limit (pc_tick_hz)
PLAY = r"mission scripts' OnUpdate"   # a campaign level's scripts run: the level is in play
STATS = re.compile(r"\[kz-stats\] t=(\d+)s flips=(\d+) .*?ticks=(\d+)")
LEVEL = re.compile(r" level=(\S+)")   # the last field of the same line
MOVIE = re.compile(r"\[kz-sail\] open .*/(Movies|FrontendAssets)/(.+?\.avi): ")
# --chain: the sections whose mission script plays a movie at its end (OnOutro)
END_MOVIES = {"c1.4": "Level 1/Outro.avi", "c2.4": "Level 2/Outro.avi", "c3.3": "Level 3/Outro.avi",
              "c4.4": "Level 4/Outro.avi", "c5.3": "Level 5/Mid.avi", "c5.4": "Level 5/Outro.avi",
              "c6.3": "Level 6/Outro.avi", "c7.3": "Level 7/Outro.avi", "c8.3": "Level 8/Outro.avi",
              "c9.2": "Level 9/Outro.avi", "c10.2": "Level 10/Outro.avi", "c11.1": "Level 11/Mid1.avi",
              "c11.4": "Level 11/Outro.avi"}
AFTER_LAST = "1.HQGrounds"   # the level name 11.4's OnFinish sets, before the main menu
CHEAT = "0131896C"   # the word of cheat byte 4, "finish the level" (0x131896C, the same in the European edition)


def load(path=None):
    """The cells of the sweep list, in order"""
    path = path or os.path.join(HERE, "sweep.tsv")
    rows, seen = [], set()
    for line in open(path, encoding="utf-8"):
        line = line.rstrip("\n")
        if not line or line.startswith("#") or line.startswith("name\t"):
            continue
        f = line.split("\t")
        if len(f) != len(COLS) or f[1] not in ("campaign", "mp") or not (f[2].isdigit() and f[3].isdigit()):
            raise ValueError(f"{path}: not a cell (name, kind campaign|mp, row1, row2, label, level): {line[:60]}")
        if (f[5] == "-") != (f[1] == "mp"):
            raise ValueError(f"{path}: {f[0]}: a campaign cell names its level file, an mp cell has -")
        if f[0] in seen:
            raise ValueError(f"{path}: {f[0]} twice")
        seen.add(f[0])
        rows.append(dict(zip(COLS, f), row1=int(f[2]), row2=int(f[3])))
    return rows


def select(rows, pats):
    """The cells a pattern or a kind names, in the list's order; no pattern: all. A pattern that names none: error"""
    if not pats:
        return rows
    for p in pats:
        if not any(p == r["kind"] or fnmatch.fnmatchcase(r["name"], p) for r in rows):
            raise ValueError(f"{p}: no cell in the sweep list")
    return [r for r in rows if any(p == r["kind"] or fnmatch.fnmatchcase(r["name"], p) for p in pats)]


def steps(cell):
    """The input of one cell: ('sleep', s), ('press', mask, frames), ('until', regex, s), ('shot', label),
    ('mark', label), ('stick', "lx ly rx ry"). A press waits until the game has read the previous one, so the sleeps
    only need to cover a menu's animation. The menu paths are the 0.8.0 sweeps'."""
    if cell["kind"] == "campaign":
        # main menu > SQUARE: the level list of a build that is not a submission one (KZ_DEBUG_MENU) > level >
        # section > difficulty (the first) > character (the first)
        s = [("sleep", 28), ("press", START, 4), ("sleep", 3), ("press", X, 4), ("sleep", 3), ("press", X, 4),
             ("sleep", 4), ("press", SQ, 10), ("sleep", 4)] + [("press", DOWN, 4)] * cell["row1"] + \
            [("press", X, 10), ("sleep", 2)] + [("press", DOWN, 4)] * cell["row2"] + \
            [("sleep", 1), ("shot", "menu"), ("press", X, 30), ("sleep", 3), ("press", X, 30), ("sleep", 3),
             ("press", X, 30), ("until", PLAY, 240), ("sleep", 30)]
    else:   # main menu > Battlefields > One Player > mode > map > bots > Create
        s = [("sleep", 28), ("press", START, 4), ("sleep", 3), ("press", X, 4), ("sleep", 3), ("press", DOWN, 4),
             ("sleep", 1), ("press", X, 30), ("sleep", 4), ("press", X, 30), ("sleep", 4), ("press", X, 30),
             ("sleep", 4)] + [("press", DOWN, 4)] * cell["row1"] + [("sleep", 1), ("press", X, 30), ("sleep", 4)] + \
            [("press", DOWN, 4)] * cell["row2"] + \
            [("sleep", 2), ("shot", "menu"), ("press", X, 30), ("sleep", 4), ("press", X, 30), ("sleep", 4),
             ("press", X, 30), ("sleep", 75), ("until", PLAY, 240)]   # the map's scripts run too (2026-12-17 logs)
    walk = []
    for _ in range(4):   # 64 s: forward and turning right, then strafing left and turning left
        walk += [("stick", "128 40 170 128"), ("sleep", 8), ("stick", "60 128 90 128"), ("sleep", 8)]
    return s + [("shot", "play0"), ("mark", "A")] + walk + [("stick", "128 128 128 128"), ("mark", "B"),
                                                           ("shot", "play1")]


def fmt(step):
    k = step[0]
    if k == "press":
        return f"press 0x{step[1]:04X} x{step[2]}"
    return f"{k} {step[1]}" + (f" {step[2]}s" if k == "until" else "")


def verdict(marks, alive, reached=True):
    """(passed, fps, ticks per second, why) from the [kz-stats] (t, flips, ticks) at marks A and B"""
    a, b = marks.get("A"), marks.get("B")
    if not reached:
        return False, None, None, "the level never reached play"
    if not a or not b or b[0] <= a[0]:
        return False, None, None, "no [kz-stats] span between the marks: the game stopped before play"
    dt = b[0] - a[0]
    fps, tps = (b[1] - a[1]) / dt, (b[2] - a[2]) / dt
    if not alive:
        return False, fps, tps, "the game ended during the measured span"
    if abs(tps / HZ - 1.0) > 0.03:
        return False, fps, tps, f"game clock {tps:.1f} ticks/s, not {HZ}"
    return True, fps, tps, "in play"


def temp():
    try:
        out = subprocess.run(["sensors"], capture_output=True, text=True).stdout
    except OSError:
        return None
    m = re.search(r"Package id 0:\s+\+([\d.]+)", out)
    return float(m.group(1)) if m else None


def prepare_vfs(vfs, cell, save):
    ini = os.path.join(vfs, "kz1hd_pc.ini")
    with open(ini + ".t", "w") as f:   # a new file: a test VFS made of hard links must not write through to work/vfs
        f.writelines(f"{k}={v}\n" for k, v in INI.items())
    os.replace(ini + ".t", ini)
    sd = os.path.join(vfs, "gamedata/dev_hdd0/home/00000001/savedata")
    for e in EDITIONS:
        shutil.rmtree(os.path.join(sd, e), ignore_errors=True)
    os.makedirs(sd, exist_ok=True)
    if cell["kind"] == "mp":
        name = edition_map.sfo_fields(os.path.join(save, "PARAM.SFO")).get("SAVEDATA_DIRECTORY", "")
        if name not in EDITIONS:
            raise ValueError(f"--save: no Killzone HD PARAM.SFO (SAVEDATA_DIRECTORY '{name}')")
        shutil.copytree(save, os.path.join(sd, name))


def launch(argv, **kw):
    """Start the game in its own process group: `timeout` forks the game, so killing `timeout` alone
    leaves a hung game running (the 2026-12-17 full sweep piled them up until systemd-oomd stepped in)."""
    return subprocess.Popen(argv, start_new_session=True, **kw)


def stop(p):
    try:   # the whole group, even when `timeout` itself is already gone
        os.killpg(p.pid, signal.SIGKILL)
    except ProcessLookupError:
        pass
    p.wait()


class Game:
    """One running game and its input files; made by running()"""
    def __init__(self, base, p, say):
        self.base, self.p, self.say = base, p, say
        self.log, self.dump = base + ".log", base + ".dump"
        self.pad, self.stick_file, self.trig = base + ".pad", base + ".stick", base + ".trigger"

    def text(self):
        with open(self.log, "rb") as f:
            return f.read().decode("latin1")

    def stats(self):
        m = STATS.findall(self.text())
        return tuple(map(int, m[-1])) if m else None

    def press(self, st):
        end = time.time() + 20
        while os.path.getsize(self.pad) and self.p.poll() is None and time.time() < end:
            time.sleep(0.05)
        if os.path.getsize(self.pad):
            self.say("PAD NOT READ: the game is stuck")
            return False
        with open(self.pad, "w") as f:
            f.write(f"0x{st[1]:04X} {st[2]}\n")
        time.sleep(0.35 + st[2] / 60.0)
        self.say(fmt(st))
        return True

    def stick(self, v):
        with open(self.stick_file + ".t", "w") as f:
            f.write(v + "\n")
        os.replace(self.stick_file + ".t", self.stick_file)

    def shot(self, label, base=None):
        before = set(os.listdir(self.dump))
        open(self.trig, "w").close()
        time.sleep(0.5)
        os.remove(self.trig)
        time.sleep(0.5)
        new = sorted(set(os.listdir(self.dump)) - before)
        if new:
            os.replace(os.path.join(self.dump, new[-1]), f"{base or self.base}.{label}.ppm")
        self.say(f"shot {label} ({len(new)} frames)")

    def stopped(self):
        """The game is paused by a SIGSTOP (a heat guard)"""
        try:
            with open(f"/proc/{self.p.pid}/task/{self.p.pid}/children") as f:   # `timeout` forked the game
                pids = [self.p.pid, *f.read().split()]
            for pid in pids:
                with open(f"/proc/{pid}/stat") as f:
                    if f.read().rsplit(")", 1)[1].split()[0] == "T":
                        return True
        except OSError:
            pass
        return False

    def wait(self, secs, until=lambda: False):
        """Until until() holds, the game ends or it ran for secs (paused time does not count); returns until()"""
        last = time.monotonic()
        while secs > 0 and self.p.poll() is None:
            if until():
                return True
            time.sleep(min(secs, 0.05))
            now = time.monotonic()
            if not self.stopped():
                secs -= now - last
            last = now
        return until()


@contextlib.contextmanager
def running(cell, a, **more):
    """The game started for a cell, under the bench lock, on the prepared test VFS; stopped and tidied at the end"""
    n = cell["name"]
    base = os.path.join(a.out, n)
    dump = base + ".dump"
    shutil.rmtree(dump, ignore_errors=True)
    os.makedirs(dump)
    pad, stick, trig = base + ".pad", base + ".stick", base + ".trigger"
    open(pad, "w").close()
    with open(stick, "w") as f:
        f.write("128 128 128 128\n")
    env = dict(os.environ, KZ_STATS="1", PAD_FILE=pad, PAD_STICK_FILE=stick, PS3RECOMP_VK_DUMP=dump + "/f%06u.ppm",
               PS3RECOMP_VK_DUMP_TRIGGER=trig, PS3RECOMP_VK_WINDOW="1" if a.window else "0", GCM_PARK_SKIP="1",
               PS3RECOMP_VK_GUEST_PROGRAMS="1", KZ_DEBUG_GOD="1", **more)
    if cell["kind"] == "campaign":
        env.update(KZ_UNLOCK_LEVELS="1", KZ_DEBUG_MENU="1")
    libdir = os.path.join(os.path.dirname(a.bin), "lib")   # the pinned Linux toolchain's FFmpeg (tools/run.sh)
    if os.path.isdir(libdir):
        env["LD_LIBRARY_PATH"] = libdir + (":" + env["LD_LIBRARY_PATH"] if env.get("LD_LIBRARY_PATH") else "")
    lock = open(a.lock, "a")
    fcntl.flock(lock, fcntl.LOCK_EX)
    try:
        prepare_vfs(a.vfs, cell, a.save)
        c = temp()
        while a.cool and c is not None and c >= a.cool:
            time.sleep(15)
            c = temp()
        dl = open(base + ".driver.txt", "w")
        t0 = time.time()

        def say(s):
            dl.write(f"{time.time() - t0:7.1f} {s}\n")
            dl.flush()

        say(f"{n} ({cell['label']}): package {c} C")
        with open(base + ".log", "wb") as lf:
            p = launch(["taskset", "-c", a.cores, "timeout", "-s", "KILL", str(a.secs), a.bin,
                                  os.path.join(a.vfs, "PS3_GAME/USRDIR/EBOOT.elf")],
                                 cwd=a.vfs, env=env, stdout=lf, stderr=subprocess.STDOUT)
        try:
            yield Game(base, p, say)
        finally:
            stop(p)
            say(f"exit {p.returncode}")
            dl.close()
    finally:
        fcntl.flock(lock, fcntl.LOCK_UN)
        lock.close()
        shutil.rmtree(dump, ignore_errors=True)
        for f in (pad, stick, trig):
            if os.path.exists(f):
                os.remove(f)


def run_cell(cell, a):
    marks, reached = {}, True
    with running(cell, a) as g:
        for st in steps(cell):
            if g.p.poll() is not None:
                g.say("game exited")
                break
            k = st[0]
            if k == "sleep":
                time.sleep(st[1])
            elif k == "until":
                end = time.time() + st[2]
                while time.time() < end and g.p.poll() is None and not re.search(st[1], g.text()):
                    time.sleep(0.3)
                reached = bool(re.search(st[1], g.text()))
                g.say(f"until {st[1]}: {'ok' if reached else 'TIMEOUT'}")
                if not reached:
                    break
            elif k == "press":
                if not g.press(st):
                    break
            elif k == "stick":
                g.stick(st[1])
            elif k == "shot":
                g.shot(st[1])
            elif k == "mark":
                marks[st[1]] = g.stats()
                g.say(f"MARK {st[1]} | {marks[st[1]]}")
        alive = g.p.poll() is None
    ok, fps, tps, why = verdict(marks, alive, reached)
    return finish(cell, a.out, a.bin, ok, fps, tps, why)


def shards(camp, todo, n):
    """The cells still to do as runs of up to n that follow each other in the campaign (camp: all its cells)"""
    names, out, last = {c["name"] for c in todo}, [], None
    for i, c in enumerate(camp):
        if c["name"] not in names:
            continue
        if last != i - 1 or len(out[-1]) == n:
            out.append([])
        out[-1].append(c)
        last = i
    return out


class Chain:
    """One shard of --chain, decided from the game's log alone: feed() takes its lines, next() says what to do:
    a step of steps() (press, sleep, stick, shot), ("poke", 0 or 1), ("result", cell, ok, fps, ticks/s, why, dict),
    ("wait",) for the next [kz-stats] line, or ("done",). No I/O and no clock: time is the t= of those lines, one per 2 s
    of running. won(i): how often the save says section i of the campaign was finished.

    The trap: KZ_POKE writes its words every frame, so after the game took the cheat byte the port sets it once more, and
    a section that starts with it set ends on its first tick. So the byte is written 0 as soon as the level name moves on,
    and Continue is pressed only when the game has read the file again (once a second)."""
    LINES = {"LOAD": 60, "ENDING": 10, "VICTORY": 15, "NEXT": 60, "END": 60}   # the most [kz-stats] lines in a state

    def __init__(self, camp, shard, play, movies, won):
        self.camp, self.shard, self.play, self.movies, self.won = camp, shard, play, movies, won
        self.i, self.over, self.last, self.movie = 0, False, None, None
        self.still, self.steady = False, 0
        s = steps(shard[0])
        self.todo = collections.deque(s[:s.index(("until", PLAY, 240))])   # the menus, as a cell of its own
        self.enter("MENU")
        self.begin()

    def begin(self):
        self.r = {"failed_at": None, "ended_s": None, "movie": None, "saved": False, "won_count": None,
                  "next_in_play_s": None}
        self.dt = self.flips = self.span = self.ticks = 0
        self.at = self.camp.index(self.cell)
        self.after = self.camp[self.at + 1]["level"] if self.at + 1 < len(self.camp) else AFTER_LAST

    @property
    def cell(self):
        return self.shard[self.i]

    def enter(self, state):
        self.state, self.lines, self.pressed = state, 0, 0

    def next(self):
        if self.todo:
            return self.todo.popleft()
        if self.over:
            return ("done",)
        if self.state == "MENU":
            self.enter("LOAD")
        return ("wait",)

    def result(self, ok, why):
        fps, tps = (self.flips / self.dt, self.ticks / self.span) if self.dt else (None, None)
        self.todo.append(("result", self.cell, ok, fps, tps, why, {
            "level": self.cell["level"], "next": self.after, "result": "PASS" if ok else "FAIL",
            "why": "" if ok else why, "play_s": self.dt, "fps": fps, "ticks_per_s": tps,
            "place_in_shard": self.i + 1, **self.r}))

    def fail(self, why):
        if self.over:
            return
        self.todo = collections.deque(s for s in self.todo if s[0] == "result")   # the section before may have passed
        self.r["failed_at"] = self.state
        self.result(False, f"{self.state}: {why}")
        self.over = True

    def feed(self, line):
        """One log line; True for a [kz-stats] line"""
        m = STATS.search(line)
        if m:
            lv = LEVEL.search(line)
            if not self.over:
                self.tick(*map(int, m.groups()), lv.group(1) if lv else "-")
            return True
        if self.over:   # the main menu opens its background movie twice
            return False
        m = MOVIE.search(line)
        if m:
            self.movie = m.group(2) if m.group(1) == "Movies" else None   # not the front end's background
            if self.movie and self.state in ("ENDING", "VICTORY") and not self.r["movie"]:
                self.r["movie"] = self.movie
            elif self.state == "END" and m.group(1) == "FrontendAssets":   # the main menu: X would start a new game
                self.passed("the main menu")
        elif "UnloadModule(id=0x001D" in line:   # cellSail: the movie is closed
            self.movie = None
        elif "[cellSaveData] SAVE complete" in line and self.state == "VICTORY":
            self.saved()
        return False

    def saved(self):
        self.r["saved"], self.r["won_count"] = True, self.won(self.at)
        want = END_MOVIES.get(self.cell["name"])
        if want and self.r["movie"] != want:
            self.fail(f"the end movie {want} did not open")
        elif not self.r["won_count"]:
            self.fail("the save does not count the section as finished")
        else:
            self.enter("NEXT" if self.at + 1 < len(self.camp) else "END")

    def passed(self, what):
        self.r["next_in_play_s"] = self.last[0] - self.poked
        self.result(True, f"in play, ended, saved, then {what}")
        self.i += 1
        self.over = self.state == "END" or self.i == len(self.shard)

    def start_play(self):
        self.enter("PLAY")
        self.todo.append(("shot", "play0"))

    def tick(self, t, flips, ticks, level):
        prev, self.last = self.last, (t, flips, ticks, level)
        self.lines += not (self.movies and self.movie)   # --movies: a movie runs as long as it is
        self.pressed += 1
        if not prev:
            return
        dt, df, dk = t - prev[0], flips - prev[1], ticks - prev[2]
        self.still = self.still or dk == 0   # the clock stands in every menu, movie and load
        self.steady = self.steady + 1 if dt and abs(dk / dt / HZ - 1.0) < 0.1 else 0
        in_play = self.still and self.steady >= 2 and not self.movie
        own, st = self.cell["level"], self.state
        if st == "MENU":
            return
        if st == "LOAD":
            if level not in ("-", own):
                self.fail(f"the menus opened {level}, not {own}: a press was lost")
            elif level == own and in_play:
                self.start_play()
        elif st == "PLAY":
            self.playing(dt, df, dk, level)
        elif st == "ENDING":
            if level == self.after:
                self.r["ended_s"] = t - self.poked
                self.todo += [("poke", 0), ("sleep", 2.5)]
                self.enter("VICTORY")
            elif level != own:
                self.fail(f"the level name went to {level}, not {self.after}")
        elif level != self.after:   # VICTORY, NEXT, END
            self.fail(f"the level name moved on from {self.after} to {level}: the next section ended at once")
        elif st == "NEXT" and in_play:
            self.passed(f"{level} in play")
            if not self.over:
                self.begin()
                self.start_play()
        if self.over or self.state != st:
            return
        if st != "PLAY" and self.lines >= self.LINES[st]:
            self.fail(f"nothing for {self.lines} [kz-stats] lines" + (
                ": the level name did not move on (a dead player or buddy makes the section lost)"
                if st == "ENDING" else ""))
        elif st not in ("PLAY", "ENDING") and dk == 0 and self.pressed >= 2 and not (self.movies and self.movie):
            self.todo.append(("press", X, 6))   # skips a movie, takes Continue and the character select's first
            self.pressed = 0

    def playing(self, dt, df, dk, level):
        if level != self.cell["level"]:
            return self.fail(f"the section ended by itself (the level name is {level})")
        # after a pause (a heat guard's) the game clock makes up the lost time at once, often in the next pair of lines:
        # its rate is taken over every pair, and the span ends on a pair with the clock at its rate
        self.span, self.ticks = self.span + dt, self.ticks + dk
        if dt <= 3:   # a longer pair holds a pause: not time walked
            self.dt, self.flips = self.dt + dt, self.flips + df
        if self.dt >= self.play and self.steady:
            # t= is in whole seconds: a second of slack where 3 % is less
            if abs(self.ticks - HZ * self.span) > max(0.03 * HZ * self.span, HZ):
                return self.fail(f"game clock {self.ticks / self.span:.1f} ticks/s, not {HZ}")
            self.poked, self.still, self.steady = self.last[0], False, 0
            self.todo += [("stick", "128 128 128 128"), ("shot", "play1"), ("poke", 1)]
            self.enter("ENDING")
        elif self.lines > self.play + 10:
            self.fail(f"no {self.play} s of play at a steady clock in {self.lines} [kz-stats] lines "
                      f"({self.ticks / max(self.span, 1):.1f} ticks/s)")
        elif self.lines % 4 == 1:   # as a cell's walk: 8 s each way
            self.todo.append(("stick", "128 40 170 128" if self.lines % 8 == 1 else "60 128 90 128"))


def won_count(vfs, i):
    """How often the profile in the test VFS finished section i (PROFILE.SAV + 0x2DC, a big-endian count each)"""
    for e in EDITIONS:
        p = os.path.join(vfs, "gamedata/dev_hdd0/home/00000001/savedata", e, "PROFILE.SAV")
        if os.path.isfile(p):
            with open(p, "rb") as f:
                f.seek(0x2DC + 4 * i)
                return int.from_bytes(f.read(4), "big")
    return 0


def run_shard(camp, shard, number, a):
    """One game run of --chain; returns its sections' results.tsv lines"""
    out, poke = [], os.path.join(a.out, shard[0]["name"] + ".poke")
    chain = Chain(camp, shard, a.play, a.movies, lambda i: won_count(a.vfs, i))

    def write_poke(text):
        with open(poke + ".t", "w") as f:
            f.write(text)
        os.replace(poke + ".t", poke)

    write_poke("")
    try:
        with running(shard[0], a, KZ_POKE=poke) as g, open(g.log, "rb") as log:
            part = b""

            def pump():   # up to one [kz-stats] line, so that what it asks for is done before the next
                nonlocal part
                while True:
                    part += log.readline()
                    if not part.endswith(b"\n"):
                        return False
                    line, part = part.decode("latin1"), b""
                    if chain.feed(line):
                        return True

            while True:
                st = chain.next()
                k = st[0]
                if k == "done":
                    break
                if k == "result":
                    _, cell, ok, fps, tps, why, info = st
                    g.say(f"{cell['name']} {info['result']}: {why}")
                    out.append(finish(cell, a.out, a.bin, ok, fps, tps, why, g.log, dict(info, shard=number)))
                    print(out[-1], flush=True)
                elif g.p.poll() is not None:
                    while pump():
                        pass
                    chain.fail(f"the game ended (exit {g.p.returncode})")
                elif k == "wait":
                    if not g.wait(60, pump) and g.p.poll() is None:
                        chain.fail("no [kz-stats] line for 60 s: the game hangs")
                elif k == "sleep":
                    g.wait(st[1], lambda: pump() and False)
                elif k == "press":
                    if not g.wait(60, lambda: not os.path.getsize(g.pad)) or not g.press(st):
                        if g.p.poll() is None:
                            chain.fail("PAD NOT READ: the game is stuck")
                elif k == "poke":
                    write_poke(f"{CHEAT} 0{st[1]}000000\n")
                    g.say(fmt(st))
                elif k == "stick":
                    g.stick(st[1])
                elif k == "shot":
                    g.shot(st[1], os.path.join(a.out, chain.cell["name"]))
    finally:
        os.remove(poke)
    return out


def finish(cell, out, binary, ok, fps, tps, why, log=None, chain=None):
    """The cell's .run.json and its results.tsv line; returns the line. --chain: its game's log and its chain object"""
    n = cell["name"]
    res = (f"{n}\t{cell['label']}\t{'PASS' if ok else 'FAIL'}\t{'-' if fps is None else f'{fps:.1f}'}\t"
           f"{'-' if tps is None else f'{tps:.1f}'}\t{why}")
    note = (f"sweep {n} ({cell['label']}): {'PASS' if ok else 'FAIL'}, "
            f"{'-' if fps is None else f'{fps:.1f}'} fps, {'-' if tps is None else f'{tps:.1f}'} ticks/s; {why}")
    j = run_manifest.manifest(log or os.path.join(out, n + ".log"), binary, None, note)
    if chain:
        j["chain"] = chain
    with open(os.path.join(out, n + ".run.json"), "w", encoding="utf-8") as f:
        json.dump(j, f, indent=1, sort_keys=True)
        f.write("\n")
    path = os.path.join(out, "results.tsv")
    new = not os.path.exists(path)
    with open(path, "a", encoding="utf-8") as f:
        if new:
            f.write("cell\tlabel\tresult\tfps\tticks_per_s\twhy\n")
        f.write(res + "\n")
    return res


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("cells", nargs="*")
    ap.add_argument("--list", action="store_true", help="print the cells and stop")
    ap.add_argument("--out")
    ap.add_argument("--dry-run", action="store_true", help="print each cell's files and input; run nothing")
    ap.add_argument("--vfs", help="a test VFS (never work/vfs): its kz1hd_pc.ini and savedata are replaced")
    ap.add_argument("--bin", default=os.path.join(os.environ.get("KZ_WORK") or os.path.join(ROOT, "work"),
                                                  "build/KZ1HD"))
    ap.add_argument("--save", help="a savedata folder with a Killzone HD profile: the start of the mp cells")
    ap.add_argument("--cores", default="0-3")
    ap.add_argument("--cool", type=float, default=75.0)
    ap.add_argument("--secs", type=int, help="the most one game may run (default 600; with --chain 120 + 150 x N)")
    ap.add_argument("--chain", type=int, metavar="N", help="campaign: end each section and go on, N per game run")
    ap.add_argument("--shards", type=int, metavar="M", help="with --chain: stop after M game runs (default: all)")
    ap.add_argument("--play", type=int, default=20, metavar="S", help="with --chain: seconds walked in each section")
    ap.add_argument("--movies", action="store_true", help="with --chain: let the movies run instead of skipping them")
    ap.add_argument("--window", action="store_true", help="a window instead of headless")
    ap.add_argument("--lock", default=os.environ.get("BENCH_LOCK") or os.path.join(
        os.environ.get("KZ_WORK") or os.path.join(ROOT, "work"), "bench.lock"))
    a = ap.parse_args(argv)
    if a.chain is not None and min(a.chain, a.play, 1 if a.shards is None else a.shards) < 1:
        sys.exit("sweep.py: --chain, --shards and --play take a number above 0")
    if a.chain is None and (a.shards is not None or a.movies or a.play != ap.get_default("play")):
        sys.exit("sweep.py: --shards, --play and --movies need --chain")
    if a.secs is None:
        a.secs = 120 + 150 * a.chain if a.chain else 600
    try:
        rows = load()
        cells = select(rows, a.cells)
    except ValueError as e:
        sys.exit(f"sweep.py: {e}")
    if a.list:
        for c in cells:
            print(f"{c['name']}\t{c['kind']}\t{c['label']}")
        return 0
    if a.chain and any(c["kind"] == "mp" for c in cells):
        sys.exit("sweep.py: --chain takes campaign cells only (name them, or say campaign)")
    camp = [c for c in rows if c["kind"] == "campaign"]
    if not a.out:
        sys.exit("sweep.py: --out is needed")
    a.out = os.path.abspath(a.out)
    todo = [c for c in cells if not os.path.exists(os.path.join(a.out, c["name"] + ".run.json"))]
    if a.dry_run and a.chain:
        for s in shards(camp, todo, a.chain)[:a.shards]:
            print(f"{' '.join(c['name'] for c in s)}: one game: {os.path.join(a.out, s[0]['name'])}.log .driver.txt, "
                  f"a .run.json per section; after the last: {Chain(camp, s[-1:], a.play, a.movies, None).after}")
        return 0
    if a.dry_run:
        for c in cells:
            state = "run" if c in todo else "done, kept"
            print(f"{c['name']} ({c['label']}): {state}: {os.path.join(a.out, c['name'])}.log .driver.txt "
                  f".run.json; {'; '.join(fmt(s) for s in steps(c))}")
        return 0
    if not a.vfs or not os.path.isfile(os.path.join(a.vfs, "PS3_GAME/USRDIR/EBOOT.elf")):
        sys.exit("sweep.py: --vfs must be a test VFS with PS3_GAME/USRDIR/EBOOT.elf")
    a.vfs = os.path.abspath(a.vfs)
    work = os.environ.get("KZ_WORK") or os.path.join(ROOT, "work")
    if os.path.realpath(a.vfs) == os.path.realpath(os.path.join(work, "vfs")):
        sys.exit("sweep.py: --vfs is the player's run folder: use a test copy")
    if any(c["kind"] == "mp" for c in todo) and not (a.save and os.path.isfile(os.path.join(a.save, "PARAM.SFO"))):
        sys.exit("sweep.py: the mp cells need --save, a savedata folder with its PARAM.SFO")
    a.bin = os.path.abspath(a.bin)
    os.makedirs(a.out, exist_ok=True)
    bad = 0
    if a.chain:
        res, number = [], 0
        while todo and number != a.shards:
            number += 1
            res += run_shard(camp, shards(camp, todo, a.chain)[0], number, a)
            todo = [c for c in todo if not os.path.exists(os.path.join(a.out, c["name"] + ".run.json"))]
        bad = sum("\tFAIL\t" in r for r in res)
        print(f"sweep: {len(res) - bad} of {len(res)} sections passed in {number} game runs ({len(todo)} still to do)")
        return 1 if bad else 0
    for c in todo:
        r = run_cell(c, a)
        bad += "\tFAIL\t" in r
        print(r, flush=True)
    print(f"sweep: {len(todo) - bad} of {len(todo)} cells passed ({len(cells) - len(todo)} kept from before)")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
