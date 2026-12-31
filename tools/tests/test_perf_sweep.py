#!/usr/bin/env python3
"""Host test for the sweep (tools/perf/sweep.py, tools/perf/sweep.tsv): no game, no GPU, files only in a temporary
folder. The checked-in list holds the campaign's 36 sections (4,4,3,4,4,3,3,3,2,2,4 per level) and the 37 mode and
map cells (8,8,6,5,5,5 per mode), names unique; a malformed or duplicated row is refused; a pattern or a kind selects
cells and one that names none is refused; each cell's input walks its rows on the menus (DOWN to the level and the
section on the level list, to the mode and the map on Battlefields' lists) and ends with the 64 s measured between
marks A and B; the verdict passes a 60 ticks/s span with the game alive and fails the rest; a cell's .run.json and
results.tsv line are written beside its log; a dry run prints every cell's files and input and skips the cells
already done; a run refuses the player's work/vfs and the mp cells refuse to start without --save.
--chain: runs of sections that follow each other; Chain on made-up log lines (a clean end inside a chapter and at a
chapter's end, the last section to the main menu, the cheat byte left set, a wrong level, a lost section, no save, no
end movie, the game gone in each state, a pause); and one shard driven against a stand-in game that ends a section
whenever the byte is set."""
import json
import os
import signal
import subprocess
import sys
import tempfile
import threading
import time
import types

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(ROOT, "tools", "perf"))
import sweep  # noqa: E402

fails = 0


def check(cond, what):
    global fails
    if not cond:
        fails += 1
        print("FAIL:", what)


def run(*args, env=None):
    return subprocess.run([sys.executable, os.path.join(ROOT, "tools/perf/sweep.py"), *args], capture_output=True,
                          text=True, env=env)


rows = sweep.load()
camp = [r for r in rows if r["kind"] == "campaign"]
mp = [r for r in rows if r["kind"] == "mp"]
check(len(camp) == 36 and len(mp) == 37, f"{len(camp)} campaign and {len(mp)} mp cells, not 36 and 37")
per_level = [sum(1 for r in camp if r["row1"] == k) for k in range(11)]
check(per_level == [4, 4, 3, 4, 4, 3, 3, 3, 2, 2, 4], f"sections per level {per_level}")
per_mode = [sum(1 for r in mp if r["row1"] == k) for k in range(6)]
check(per_mode == [8, 8, 6, 5, 5, 5], f"maps per mode {per_mode}")
check(all(r["row2"] == i for k in range(11) for i, r in enumerate(x for x in camp if x["row1"] == k)),
      "a level's sections are not rows 0, 1, ... in order")
check(len({r["name"] for r in rows}) == 73, "cell names are not unique")
check(len({r["level"] for r in camp}) == 36 and all(r["level"].startswith(f"{r['row1'] + 1}.") for r in camp),
      "the campaign cells' level names are not unique, or not their level's")
check(set(sweep.END_MOVIES) < {r["name"] for r in camp} and len(sweep.END_MOVIES) == 13, "END_MOVIES' cells")

with tempfile.TemporaryDirectory() as tmp:
    for bad, why in (("c1.1\tcampaign\t0\t0\tL1\t1.A\nc1.1\tcampaign\t0\t1\tL1b\t1.B\n", "a duplicated name"),
                     ("c1.1\tcoop\t0\t0\tL1\t1.A\n", "an unknown kind"),
                     ("c1.1\tcampaign\tx\t0\tL1\t1.A\n", "a row not a number"),
                     ("c1.1\tcampaign\t0\t0\tL1\n", "five columns"),
                     ("c1.1\tcampaign\t0\t0\tL1\t-\n", "a campaign cell with no level name"),
                     ("mp-1\tmp\t0\t0\tM1\t1.A\n", "an mp cell with a level name")):
        p = os.path.join(tmp, "bad.tsv")
        with open(p, "w") as f:
            f.write("# comment\nname\tkind\trow1\trow2\tlabel\tlevel\n" + bad)
        try:
            sweep.load(p)
            check(False, f"a list with {why} was read")
        except ValueError:
            pass

    check([r["name"] for r in sweep.select(rows, ["c3.*"])] == ["c3.1", "c3.2", "c3.3"], "c3.* selects Level 3")
    check(len(sweep.select(rows, ["mp"])) == 37 and len(sweep.select(rows, [])) == 73, "kind or empty selection")
    check([r["name"] for r in sweep.select(rows, ["mp-SD-2", "c1.1"])] == ["c1.1", "mp-SD-2"], "list order kept")
    try:
        sweep.select(rows, ["c12.*"])
        check(False, "a pattern naming no cell was accepted")
    except ValueError:
        pass

    def downs(st):   # the DOWN presses in a row, between other steps
        runs, n = [], 0
        for s in st:
            if s[0] == "press" and s[1] == sweep.DOWN:
                n += 1
            elif s[0] == "press" and n:
                runs.append(n)
                n = 0
        return runs

    c = next(r for r in rows if r["name"] == "c3.2")
    st = sweep.steps(c)
    check(downs(st) == [2, 1], f"c3.2: DOWN runs {downs(st)}, not [2, 1] (level row 2, section row 1)")
    check(("until", sweep.PLAY, 240) in st, "a campaign cell does not wait for the level's scripts")
    m = next(r for r in rows if r["name"] == "mp-DOM-4")
    st = sweep.steps(m)
    check(downs(st) == [1, 2, 3], f"mp-DOM-4: DOWN runs {downs(st)}, not [1, 2, 3] (Battlefields, mode 2, map 3)")
    check(("until", sweep.PLAY, 240) in st, "an mp cell does not wait for the map's scripts")
    a, b = st.index(("mark", "A")), st.index(("mark", "B"))
    check(sum(s[1] for s in st[a:b] if s[0] == "sleep") == 64, "the measured span is not 64 s")
    check(st[b - 1] == ("stick", "128 128 128 128") and ("shot", "play1") == st[-1], "sticks centred, play1 at the end")

    ok = sweep.verdict({"A": (100, 6000, 6000), "B": (160, 9590, 9600)}, True)
    check(ok[0] and abs(ok[1] - 59.83) < 0.01 and ok[2] == 60.0, f"a 60 ticks/s span fails: {ok}")
    check(not sweep.verdict({"A": (100, 6000, 6000), "B": (160, 9590, 9600)}, False)[0], "a dead game passes")
    check(not sweep.verdict({"A": (100, 6000, 6000), "B": (160, 7000, 7000)}, True)[0], "a slow game clock passes")
    check(not sweep.verdict({"A": None, "B": None}, True)[0], "no stats passes")
    check(not sweep.verdict({}, True, reached=False)[0], "a level never in play passes")

    out = os.path.join(tmp, "out")
    os.makedirs(out)
    with open(os.path.join(out, "c1.1.log"), "w") as f:
        f.write("[kz-sys] os: Linux\n[RSX vulkan] gpu: Test GPU (driver 1.2.3)\n")
    binary = os.path.join(tmp, "KZ1HD")
    with open(binary, "wb") as f:
        f.write(b"not a game")
    line = sweep.finish(camp[0], out, binary, True, 59.8, 60.0, "in play")
    check(line.startswith("c1.1\tLevel 1, section 1\tPASS\t59.8\t60.0"), f"results line {line!r}")
    with open(os.path.join(out, "c1.1.run.json")) as f:
        j = json.load(f)
    check(j["gpu"] == "Test GPU (driver 1.2.3)" and j["binary"]["name"] == "KZ1HD" and j["log"] == "c1.1.log" and
          j["note"].startswith("sweep c1.1 (Level 1, section 1): PASS, 59.8 fps"), f"c1.1.run.json: {j}")
    with open(os.path.join(out, "results.tsv")) as f:
        res = f.read().splitlines()
    check(res[0].startswith("cell\t") and len(res) == 2, f"results.tsv: {res}")

    r = run("--out", out, "--dry-run", "c1.*", "mp-DD-5")
    lines = r.stdout.splitlines()
    check(r.returncode == 0 and len(lines) == 5, f"dry run: {r.returncode} {r.stdout} {r.stderr}")
    check(lines[0].startswith("c1.1 (Level 1, section 1): done, kept") and "c1.2 (Level 1, section 2): run: " +
          os.path.join(out, "c1.2") in lines[1], f"dry run states: {lines[:2]}")
    check("press 0x0040 x4; press 0x0040 x4; press 0x0040 x4; press 0x0040 x4; sleep 2; shot menu" in lines[4],
          f"dry run of mp-DD-5 does not walk to map row 4: {lines[4][:300]}")
    check(not os.path.exists(os.path.join(out, "c1.2.log")), "a dry run wrote a log")
    check(run("--list").stdout.count("\n") == 73, "--list does not print 73 cells")
    check(run("--list", "c99").returncode != 0, "--list of an unknown cell exits 0")

    work = os.path.join(tmp, "work")
    os.makedirs(os.path.join(work, "vfs/PS3_GAME/USRDIR"))
    open(os.path.join(work, "vfs/PS3_GAME/USRDIR/EBOOT.elf"), "w").close()
    env = dict(os.environ, KZ_WORK=work)
    r = run("--out", out, "--vfs", os.path.join(work, "vfs"), "c1.2", env=env)
    check(r.returncode != 0 and "player's run folder" in r.stderr, f"the player's vfs was accepted: {r.stderr}")
    test_vfs = os.path.join(tmp, "vfs-test")
    os.makedirs(os.path.join(test_vfs, "PS3_GAME/USRDIR"))
    open(os.path.join(test_vfs, "PS3_GAME/USRDIR/EBOOT.elf"), "w").close()
    r = run("--out", out, "--vfs", test_vfs, "mp-DM-1", env=env)
    check(r.returncode != 0 and "--save" in r.stderr, f"an mp cell started without --save: {r.stderr}")
    check(not os.path.exists(os.path.join(test_vfs, "kz1hd_pc.ini")), "a refused run touched the test VFS")
    # a test VFS of hard links into work/vfs: rewriting its ini leaves the player's ini alone
    player_ini = os.path.join(work, "vfs", "kz1hd_pc.ini")
    with open(player_ini, "w") as f:
        f.write("display=fullscreen\n")
    os.link(player_ini, os.path.join(test_vfs, "kz1hd_pc.ini"))
    sweep.prepare_vfs(test_vfs, camp[0], None)
    with open(player_ini) as f:
        check(f.read() == "display=fullscreen\n", "the test VFS's ini was written through a hard link")
    with open(os.path.join(test_vfs, "kz1hd_pc.ini")) as f:
        check("resolution=1280x720\n" in f.read(), "the test VFS's ini was not rewritten")

# stopping a cell kills the game, not only the `timeout` that forked it (the 2026-12-17 full sweep
# left every game running until systemd-oomd killed the lot)
p = sweep.launch(["timeout", "-s", "KILL", "60", "sleep", "300"])
child = None
for _ in range(100):
    with open(f"/proc/{p.pid}/task/{p.pid}/children") as f:
        kids = f.read().split()
    if kids:
        child = int(kids[0])
        break
    time.sleep(0.02)
check(child is not None, "the stand-in game did not start")
sweep.stop(p)
time.sleep(0.2)
gone = child is None or not os.path.exists(f"/proc/{child}") or \
    open(f"/proc/{child}/stat").read().split(")")[1].split()[0] == "Z"
check(gone, f"the game ({child}) outlived its cell")
if child is not None and not gone:
    os.kill(child, 9)

# --chain
by = {r["name"]: r for r in camp}


def names(sh):
    return [[c["name"] for c in s] for s in sh]


check([len(s) for s in sweep.shards(camp, camp, 4)] == [4] * 9, "36 sections by 4 are not 9 game runs")
check(names(sweep.shards(camp, [by[n] for n in ("c1.1", "c1.2", "c1.4", "c2.1", "c2.2")], 2)) ==
      [["c1.1", "c1.2"], ["c1.4", "c2.1"], ["c2.2"]], "a section already done does not split a run")


class Log:
    """A made-up game log fed to a Chain: what the driver would be told, in order, in .did"""
    def __init__(self, *cells, movies=False, won=1):
        self.c = sweep.Chain(camp, [by[n] for n in cells], 20, movies, lambda i: won)
        self.t, self.k, self.did = 100, 147, []
        self.drain()
        self.did.clear()   # the menus

    def drain(self):
        while (s := self.c.next())[0] not in ("wait", "done"):
            self.did.append(s)

    def line(self, text):
        self.c.feed(text + "\n")
        self.drain()
        return self

    def stats(self, level, n=1, ticks=0, dt=2):
        for _ in range(n):
            self.t, self.k = self.t + dt, self.k + ticks
            self.line(f"[kz-stats] t={self.t}s flips={self.t * 60} queued=0 gap=16ms heap=9MB ticks={self.k} uh=0/0/0/0"
                      f" rumble=0/0 level={level}")
        return self

    def movie(self, name):
        return self.line(f"[kz-sail] open /v/PS3_GAME/USRDIR/{name}.avi: 1280x720 video 0 audio 1, 3 frame buffers")

    def closed(self):
        return self.line("[cellSysmodule] UnloadModule(id=0x001D 'CELL_SYSMODULE_SAIL')")

    def played(self, level):   # the load, then play until the driver ends the section
        self.stats(level, 3).stats(level, ticks=508).stats(level, 2, 120)
        return self.stats(level, 10, 120)

    def save(self):
        return self.line("[cellSaveData] AutoSave2(version=0, dir='X')").line("[cellSaveData] SAVE complete for 'X'")

    def results(self):
        return [(s[1]["name"], s[2], s[-1]) for s in self.did if s[0] == "result"]

    def kinds(self):
        return [s[0] + (str(s[1]) if s[0] == "poke" else "") for s in self.did]


def failed(log, state, what):
    r = log.results()
    check(len(r) == 1 and not r[0][1] and r[0][2]["failed_at"] == state and log.c.next() == ("done",),
          f"{what}: {r}, not one FAIL at {state}")


g = Log("c2.1", "c2.2").played("2.Offices")
check(g.kinds()[-3:] == ["stick", "shot", "poke1"] and "result" not in g.kinds(), f"after 20 s of play: {g.kinds()}")
check([s[1] for s in g.did if s[0] == "shot"] == ["play0", "play1"], "a section's pictures")
g.did.clear()
g.stats("2.Courtyard", 4)
check(g.did[:3] == [("poke", 0), ("sleep", 2.5), ("press", sweep.X, 6)], f"Continue before the byte was cleared: {g.did}")
g.save().stats("2.Courtyard", ticks=488).stats("2.Courtyard", 2, 120)
r = g.results()
check(len(r) == 1 and r[0][0] == "c2.1" and r[0][1], f"a clean 2.1 does not pass: {r}")
check(r and r[0][2]["next"] == "2.Courtyard" and r[0][2]["play_s"] == 20 and r[0][2]["ticks_per_s"] == 60.0 and
      r[0][2]["saved"] and r[0][2]["won_count"] == 1 and r[0][2]["movie"] is None and
      r[0][2]["place_in_shard"] == 1, f"2.1's chain object: {r}")
g.stats("2.Courtyard", 10, 120).stats("2.Research", 4).save().stats("2.Research", ticks=488).stats("2.Research", 2, 120)
check([x[:2] for x in g.results()] == [("c2.1", True), ("c2.2", True)] and g.c.next() == ("done",),
      f"the second section of the run: {g.results()}")

# a chapter's end: the end movie, VICTORY, the save, the character select, the next chapter's movie
g = Log("c1.4").played("1.HQGrounds").movie("Movies/Level 1/Outro").stats("2.Offices", 4).closed().stats("2.Offices", 4)
g.save().movie("Menu/FrontendAssets/Campaign").stats("2.Offices", 3).closed().movie("Movies/Level 2/Intro")
g.stats("2.Offices", 3).closed().stats("2.Offices", ticks=700).stats("2.Offices", 2, 120)
check(g.results() and g.results()[0][1] and g.results()[0][2]["movie"] == "Level 1/Outro.avi",
      f"a chapter's end does not pass: {g.results()}")
failed(Log("c1.4").played("1.HQGrounds").stats("2.Offices", 4).save(), "VICTORY", "no end movie")
g = Log("c1.4", movies=True).played("1.HQGrounds").movie("Movies/Level 1/Outro")
g.did.clear()
g.stats("2.Offices", 90)
check(g.kinds() == ["poke0", "sleep"], f"--movies pressed a button or gave up in a movie: {g.kinds()}")

# the last section: the main menu (its background movie opens twice) ends it, and no X follows (it would start a new game)
g = Log("c11.4").played("11.Controlroom").movie("Movies/Level 11/Outro").stats("1.HQGrounds", 4).closed().save()
g.stats("1.HQGrounds", 5).movie("Menu/FrontendAssets/Campaign").movie("Menu/FrontendAssets/Campaign").stats("1.HQGrounds", 9)
check(len(g.results()) == 1 and g.results()[0][1] and g.kinds()[-1] == "result", f"11.4 to the main menu: {g.kinds()}")

# the trap: one write, and the next section ends at once too (seen on 1.4 -> 2.1, 2026-12-31)
g = Log("c2.1", "c2.2").played("2.Offices").stats("2.Courtyard", 4).save().stats("2.Research")
failed(g, "NEXT", "the byte left set")
g = Log("c2.1", "c2.2").played("2.Offices").stats("2.Research")
failed(g, "ENDING", "two sections ended by one write")
failed(Log("c1.4").stats("2.Offices", 2), "LOAD", "the wrong level")
failed(Log("c2.1").stats("2.Offices", 61), "LOAD", "a level never in play")
failed(Log("c2.1").played("2.Offices").stats("2.Offices", 11), "ENDING", "a lost section")
failed(Log("c2.1").played("2.Offices").stats("2.Courtyard", 20), "VICTORY", "no save")
failed(Log("c2.1", won=0).played("2.Offices").stats("2.Courtyard", 4).save(), "VICTORY", "a save that does not count it")
failed(Log("c2.1").stats("2.Offices", 3).stats("2.Offices", 2, 120).stats("2.Offices", 31, 100), "PLAY", "a slow clock")
failed(Log("c2.1").stats("2.Offices", 3).stats("2.Offices", 2, 120).stats("2.Offices", 10, 112), "PLAY", "a clock 7 % slow")
failed(Log("c2.1").stats("2.Offices", 3).stats("2.Offices", 3, 120).stats("2.Courtyard"), "PLAY", "ended by itself")
# a heat pause: a hole in t= costs no time limit and does not count as play; the game clock makes up for it in the next
# pair of lines (4 s and 63 ticks, then 2 s and 302; 7 and 7, then 546: runs of 2026-12-31)
g = Log("c2.1").stats("2.Offices", 3).stats("2.Offices", 5, 120).stats("2.Offices", 1, 63, dt=4)
g.stats("2.Offices", 1, 302).stats("2.Offices", 1, 7, dt=7).stats("2.Offices", 1, 546).stats("2.Offices", 4, 120)
check(not g.results() and "poke1" not in g.kinds(), f"pauses failed or ended the section: {g.kinds()}")
g.stats("2.Offices", 1, 60)   # a pause in the last pair: play goes on until the clock has caught up
check(not g.results() and "poke1" not in g.kinds(), f"the span ended in a pause: {g.kinds()}")
g.stats("2.Offices", 1, 180).stats("2.Offices", 1, 120).stats("2.Courtyard", 1, 0, dt=60).stats("2.Courtyard", 3)
g.save().stats("2.Courtyard", 1, 488).stats("2.Courtyard", 2, 120)
check(g.results() and g.results()[0][1] and abs(g.results()[0][2]["ticks_per_s"] - 60) < 1 and
      g.results()[0][2]["play_s"] == 24, f"after a pause: {g.results()}")
# the game gone right after a section passed: the pass is kept, the next section fails
g = Log("c2.1", "c2.2").played("2.Offices").stats("2.Courtyard", 4).save()
for k in (488, 120, 120):   # fed without taking the steps, as when the rest of a dead game's log is read
    g.t, g.k = g.t + 2, g.k + k
    g.c.feed(f"[kz-stats] t={g.t}s flips={g.t * 60} queued=0 ticks={g.k} level=2.Courtyard\n")
g.c.fail("the game ended")
g.drain()
check([x[:2] for x in g.results()] == [("c2.1", True), ("c2.2", False)], f"a pass before the end was lost: {g.results()}")
# the game gone, in each state
for state, lg in (("LOAD", Log("c2.1")), ("PLAY", Log("c2.1").stats("2.Offices", 3).stats("2.Offices", 3, 120)),
                  ("ENDING", Log("c2.1").played("2.Offices")),
                  ("VICTORY", Log("c2.1").played("2.Offices").stats("2.Courtyard")),
                  ("NEXT", Log("c2.1").played("2.Offices").stats("2.Courtyard").save()),
                  ("END", Log("c11.4").played("11.Controlroom").movie("Movies/Level 11/Outro")
                   .stats("1.HQGrounds").save())):
    lg.c.fail("the game ended")
    lg.drain()
    failed(lg, state, "the game gone")

with tempfile.TemporaryDirectory() as tmp:
    out = os.path.join(tmp, "out")
    r = run("--out", out, "--chain", "4", "--dry-run", "campaign")
    check(r.returncode == 0 and r.stdout.count("\n") == 9 and r.stdout.startswith("c1.1 c1.2 c1.3 c1.4: one game: ") and
          r.stdout.endswith("after the last: 1.HQGrounds\n"), f"--chain 4 --dry-run: {r.stdout} {r.stderr}")
    for bad in (["--chain", "4"], ["--chain", "0", "campaign"], ["--movies", "c1.1"], ["--shards", "1", "c1.1"]):
        r = run("--out", out, "--dry-run", *bad)
        check(r.returncode != 0 and "--chain" in r.stderr, f"{bad} was accepted: {r.stdout} {r.stderr}")

    # one shard against a stand-in for the game: a stats line per 0.5 s, the poke file read and written into its
    # "memory" as main.cpp does (every frame), a section that ends when the byte is set, X for Continue
    vfs = os.path.join(tmp, "vfs")
    os.makedirs(vfs)
    os.makedirs(out)
    fake = os.path.join(tmp, "KZ1HD")
    with open(fake, "w") as f:
        f.write(f"#!{sys.executable}\n" + """
import os, struct, time
LV = ["2.Offices", "2.Courtyard", "2.Research", "2.Shaft"]
save = os.path.join(os.getcwd(), "gamedata/dev_hdd0/home/00000001/savedata/NPUA80856")
os.makedirs(save)
won, lv, play, byte, word, ticks, t = [0] * 48, 0, 0, 0, None, 147, 100
frame, load = 0, 25
while True:
    frame += 1
    time.sleep(0.05)
    x = os.path.getsize(os.environ["PAD_FILE"]) > 0
    if x: open(os.environ["PAD_FILE"], "w").close()
    if frame % 4 == 0: word = open(os.environ["KZ_POKE"]).read().split()
    if word: byte = int(word[1], 16) >> 24
    if load:
        load -= 1
        play = not load
    elif play and byte:
        byte, play, lv = 0, 0, lv + 1
        won[4 + lv - 1] += 1
    elif not play and x:
        with open(save + "/PROFILE.SAV", "wb") as f: f.write(bytes(0x2DC) + struct.pack(">48i", *won))
        print("[cellSaveData] SAVE complete for 'NPUA80856'", flush=True)
        load = 25
    if os.path.exists(os.environ["PS3RECOMP_VK_DUMP_TRIGGER"]):
        open(os.environ["PS3RECOMP_VK_DUMP"] % frame, "w").close()
    if frame % 10 == 0:
        t, ticks = t + 2, ticks + 120 * bool(play)
        print(f"[kz-stats] t={t}s flips={t * 60} queued=0 ticks={ticks} rumble=0/0 level={LV[lv]}", flush=True)
""")
    os.chmod(fake, 0o755)
    a = types.SimpleNamespace(out=out, vfs=vfs, bin=fake, save=None, window=False, cool=0, secs=90,
                              cores=str(min(os.sched_getaffinity(0))),
                              lock=os.path.join(tmp, "lock"), play=4, movies=False)
    real, sweep.steps = sweep.steps, lambda c: [("press", sweep.X, 4), ("until", sweep.PLAY, 240)]
    res = sweep.run_shard(camp, [by["c2.1"], by["c2.2"]], 1, a)
    sweep.steps = real
    with open(os.path.join(out, "c2.1.driver.txt")) as f:
        drv = f.read()
    check([x.split("\t")[:3:2] for x in res] == [["c2.1", "PASS"], ["c2.2", "PASS"]], f"the stand-in run: {res}\n{drv}")
    j = {"log": None, "chain": {}}
    if len(res) == 2:
        with open(os.path.join(out, "c2.2.run.json")) as f:
            j = json.load(f)
    check(j["log"] == "c2.1.log" and j["chain"]["shard"] == 1 and j["chain"]["place_in_shard"] == 2 and
          j["chain"]["won_count"] == 1 and j["chain"]["next"] == "2.Research", f"c2.2.run.json: {j}")
    check({f for f in os.listdir(out) if f.endswith(".ppm")} ==
          {f"c2.{n}.play{k}.ppm" for n in (1, 2) for k in (0, 1)}, f"the sections' pictures: {os.listdir(out)}")
    check(not [f for f in os.listdir(out) if f.endswith((".poke", ".pad", ".stick", ".trigger", ".dump"))],
          f"input files left in the out folder: {os.listdir(out)}")

# a paused game (SIGSTOP): its time does not run
p = sweep.launch(["timeout", "-s", "KILL", "60", "sleep", "300"])
g = sweep.Game("unused", p, print)
for _ in range(100):
    with open(f"/proc/{p.pid}/task/{p.pid}/children") as f:
        kids = f.read().split()
    if kids:
        break
    time.sleep(0.02)
check(not g.stopped(), "a running game reads as paused")
os.kill(int(kids[0]), signal.SIGSTOP)
time.sleep(0.1)
check(g.stopped(), "a paused game reads as running")
threading.Timer(1.0, os.kill, (int(kids[0]), signal.SIGCONT)).start()
t0 = time.monotonic()
g.wait(0.3)
check(time.monotonic() - t0 > 1.0, "the pause counted as running time")
sweep.stop(p)

print("test_perf_sweep:", "FAIL" if fails else "PASS")
sys.exit(1 if fails else 0)
