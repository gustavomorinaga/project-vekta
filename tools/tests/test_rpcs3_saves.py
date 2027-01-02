#!/usr/bin/env python3
"""Host test for tools/release/rpcs3_saves.py (the save in the player's RPCS3): in a made-up RPCS3 tree and a made-up
install it finds the whole saves only, newest first; a copy has the three files, byte for byte, under the title the
install's game uses, and leaves RPCS3's tree as it was (bytes and times); a save the port has is never touched; a
copy that fails leaves nothing behind; the question is asked once. Also the doors: launch.py asks before the game
starts only where a question reaches the player, and passes --saves on. Every file is made here; no game data."""
import io
import os
import pathlib
import subprocess
import sys
import tempfile
import zlib

ROOT = pathlib.Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools" / "release"))
import fake_game_files  # noqa: E402
import launch  # noqa: E402
import rpcs3_saves as rs  # noqa: E402

fails = 0


def check(cond, what):
    global fails
    print(("ok   " if cond else "FAIL ") + what)
    if not cond:
        fails += 1


def profile(tag=b"", flip=False):
    """A stand-in PROFILE.SAV: the magic, a tag, and the sum (flip: its complement)."""
    b = bytearray(2048)
    b[:8] = b"KLZ_PP__"
    b[0x28:0x28 + len(tag)] = tag
    b[0x700:0x704] = b"tail"        # outside the sum
    crc = zlib.crc32(bytes(b[:0x640])) ^ (0xFFFFFFFF if flip else 0)
    b[0x0C:0x10] = crc.to_bytes(4, "big")
    return bytes(b)


def sfo(name):
    return fake_game_files.sfo({"CATEGORY": "SD", "DETAIL": f"Profile {name}", "SAVEDATA_DIRECTORY": name,
                                "TITLE": "Killzone HD"})


def save(home, name, when, data=None, sfo_name=None):
    d = pathlib.Path(home) / "savedata" / name
    d.mkdir(parents=True)
    (d / "PARAM.SFO").write_bytes(sfo(sfo_name or name))
    (d / "PROFILE.SAV").write_bytes(profile(name.encode()) if data is None else data)
    (d / "ICON0.PNG").write_bytes(b"\x89PNG icon")
    (d / "notes.txt").write_text("not the game's\n")
    os.utime(d / "PROFILE.SAV", (when, when))
    return d


def tree(d):
    """Every file below d: its bytes and time; and every folder."""
    out = {}
    for p in sorted(pathlib.Path(d).rglob("*")):
        out[str(p)] = (p.read_bytes(), p.stat().st_mtime_ns) if p.is_file() else None
    return out


def no_question(text):
    raise AssertionError("asked: " + text)


class World:
    """An RPCS3 with two users, and an install whose game is title."""
    def __init__(self, tmp, title="BCUS98116"):
        self.tmp = pathlib.Path(tmp)
        self.rp = self.tmp / "rpcs3"
        (self.rp / "config").mkdir(parents=True)
        (self.rp / "config" / "vfs.yml").write_text("")
        self.home = self.rp / "dev_hdd0" / "home" / "00000001"
        self.home2 = self.rp / "dev_hdd0" / "home" / "00000002"
        self.root = self.tmp / "vekta"
        self.work = self.root / "work"
        self.vfs = self.work / "vfs"
        (self.vfs / "PS3_GAME").mkdir(parents=True)
        (self.vfs / "PS3_GAME" / "PARAM.SFO").write_bytes(fake_game_files.sfo({"TITLE_ID": title}))
        self.savedata = self.vfs / "gamedata" / "dev_hdd0" / "home" / "00000001" / "savedata"
        self.said = []
        rs.loc._ROOTS.clear()
        rs.loc._candidate_paths = lambda hint: [(pathlib.Path(h), s) for h, s in ((hint, "hint"), (self.rp, "test"))
                                                if h]

    def offer(self, yes_no=no_question, **kw):
        self.said.clear()
        return rs.offer(str(self.vfs), str(self.vfs), str(self.work), yes_no,
                        lambda text, error=False: self.said.append((text, error)), **kw)

    def marker(self):
        p = self.work / "saves-offer"
        return p.read_text().strip() if p.exists() else None

    def left(self):
        return sorted(p.name for p in self.savedata.iterdir()) if self.savedata.is_dir() else []


real_places = rs.loc._candidate_paths
old_env = dict(os.environ)
for v in ("PS3_GAMEDATA_ROOT", "KZ_WORK", "KZ_VFS", "KZ_GAME", "KZ_EBOOT", "KZ_PSARC"):
    os.environ.pop(v, None)

# What is a whole save
check(zlib.crc32(b"123456789") == 0xCBF43926, "the sum is the CRC-32")
check(rs.profile_problem(profile()) is None and rs.profile_problem(profile(flip=True)) is None,
      "a whole profile passes, with either form of the sum")
bad_sum = bytearray(profile())
bad_sum[0x30] ^= 1
beyond = bytearray(profile())
beyond[0x700] ^= 1
check(all(rs.profile_problem(bytes(b)) for b in (profile()[:-1], profile() + b"\0", b"KLZ_PQ__" + profile()[8:],
                                                 bad_sum, b"")) and rs.profile_problem(bytes(beyond)) is None,
      "another size, another magic or a wrong sum is refused; the bytes after 0x640 are outside the sum")
check(rs.TITLES == ("NPUA80856", "BCUS98116", "NPEA00418", "BCES01743"), f"the four titles: {rs.TITLES}")

with tempfile.TemporaryDirectory() as tmp:
    w = World(tmp)
    check(rs.find() == [], "an RPCS3 with no save: none")
    a = save(w.home, "BCUS98116", 1_700_000_000)
    b = save(w.home2, "NPUA80856", 1_700_000_500)
    c = save(w.home2, "BCES01743", 1_700_000_900)
    got = rs.find()
    check([s["path"] for s in got] == [str(c), str(b), str(a)] and [s["region"] for s in got] == ["EU", "US", "US"],
          f"two users, three names: the newest first: {got}")
    check(rs.find(str(w.rp)) == got, "an RPCS3 named by hand and found again is listed once")
    check([s["name"] for s in rs.find(str(w.tmp / 'gone'))] == [s["name"] for s in got],
          "a folder that is no RPCS3 adds nothing")

with tempfile.TemporaryDirectory() as tmp:
    w = World(tmp)
    u = [w.rp / "dev_hdd0" / "home" / f"{i:08d}" for i in range(1, 12)]
    save(u[0], "BCUS98116", 1, data=profile()[:2047])
    save(u[1], "BCUS98116", 1, data=b"NOTAPROF" + profile()[8:])
    save(u[2], "BCUS98116", 1, data=bytes(bad_sum))
    (save(u[3], "BCUS98116", 1) / "PARAM.SFO").unlink()
    (save(u[4], "BCUS98116", 1) / "PROFILE.SAV").unlink()
    save(u[5], "BCUS98116", 1, sfo_name="NPUA80856")
    (save(u[6], "BCUS98116", 1) / "PARAM.SFO").write_bytes(b"\0PSF cut short")
    save(u[7], "BCUS98116-OLD", 1)
    save(u[8], "BCUS98232", 1)
    save(u[9], ".working_BCUS98116", 1)
    try:
        elsewhere = save(w.tmp / "elsewhere", "BCUS98116", 1)
        (u[10] / "savedata").mkdir(parents=True)
        os.symlink(elsewhere, u[10] / "savedata" / "BCUS98116", target_is_directory=True)
    except OSError:
        print("     (links cannot be made here)")
    check(rs.find() == [], "wrong size, magic or sum, a file missing or cut short, a PARAM.SFO of another folder, "
                           f"another name, RPCS3's own half-written folder and a link are not offered: {rs.find()}")

# The copy
with tempfile.TemporaryDirectory() as tmp:
    w = World(tmp)
    src = save(w.home, "BCUS98116", 1_700_000_000)
    before = tree(w.rp)
    (w.savedata / ".rpcs3-123").mkdir(parents=True)
    (w.savedata / ".rpcs3-123" / "PROFILE.SAV").write_bytes(b"half")
    why = rs.bring(rs.find()[0], str(w.vfs), "BCUS98116")
    d = w.savedata / "BCUS98116"
    check(why is None and w.left() == ["BCUS98116"], f"copied; an old half copy is gone: {why} {w.left()}")
    check(sorted(p.name for p in d.iterdir()) == ["ICON0.PNG", "PARAM.SFO", "PROFILE.SAV"] and
          all(p.read_bytes() == (src / p.name).read_bytes() for p in d.iterdir()),
          "the game's three files, byte for byte, and nothing else")
    check(tree(w.rp) == before, "RPCS3's tree is the same: names, bytes and times")
    (d / "PROFILE.SAV").write_bytes(profile(b"played here"))
    mine = tree(w.vfs)
    check("already has a save" in (rs.bring(rs.find()[0], str(w.vfs), "BCUS98116") or "") and tree(w.vfs) == mine,
          "a save the port has is never overwritten")
    check("already has a save" in (rs.bring(rs.find()[0], str(w.vfs), "NPUA80856") or "") and tree(w.vfs) == mine,
          "nor is another one put beside it")
    check(w.offer(answer="copy") == "has-save" and not w.said[0][1] and w.offer() == "has-save" and not w.said and
          tree(w.vfs) == mine and w.marker() is None, "offer: nothing asked, written or looked for then")

with tempfile.TemporaryDirectory() as tmp:
    w = World(tmp, "NPUA80856")
    src = save(w.home, "BCUS98116", 1_700_000_000)
    check(w.offer(lambda q: True) == "copied" and w.left() == ["NPUA80856"], f"the disc's save in a Store install: {w.said}")
    d = w.savedata / "NPUA80856"
    new, old = (d / "PARAM.SFO").read_bytes(), (src / "PARAM.SFO").read_bytes()
    check(rs.loc.param_sfo(d)["keys"]["SAVEDATA_DIRECTORY"] == "NPUA80856" and len(new) == len(old) and
          new == old.replace(b"BCUS98116", b"NPUA80856") and rs.save_problem(str(d)) is None and
          (d / "PROFILE.SAV").read_bytes() == (src / "PROFILE.SAV").read_bytes(),
          "the folder and PARAM.SFO have this install's title, the file its length; the profile is the same")

for title, other in (("NPEA00418", "BCUS98116"), ("BCUS98116", "BCES01743")):
    with tempfile.TemporaryDirectory() as tmp:
        w = World(tmp, title)
        save(w.home, other, 1_700_000_000)
        check(w.offer() == "none" and w.left() == [] and w.marker() == "none",
              f"{other}'s save is not offered to {title}: another region")
        rs.CROSS_REGION = True
        check([s["name"] for s in rs.fitting(rs.find(), title)] == [other], "with CROSS_REGION it would be")
        rs.CROSS_REGION = False

# A copy that fails leaves nothing, and says why
real_open, real_copy = rs.loc._open_ro, rs.loc.copy_save
with tempfile.TemporaryDirectory() as tmp:
    w = World(tmp)
    save(w.home, "BCUS98116", 1_700_000_000)
    found = rs.find()[0]
    opened = []

    def full_disk(path, mode="rb"):
        opened.append(os.path.basename(path))
        if opened[-1] == "PARAM.SFO":
            raise OSError(28, "No space left on device")
        return real_open(path, mode)
    rs.loc._open_ro = full_disk
    try:
        why = rs.bring(found, str(w.vfs), "BCUS98116")
    finally:
        rs.loc._open_ro = real_open
    check("No space left" in (why or "") and "ICON0.PNG" in opened and w.left() == [], f"the disk is full after one file: {why} {w.left()}")

    def damaging(src, dst, **kw):
        r = real_copy(src, dst, **kw)
        (pathlib.Path(dst) / "PROFILE.SAV").write_bytes(bytes(bad_sum))
        return r
    rs.loc.copy_save = damaging
    try:
        why = rs.bring(found, str(w.vfs), "BCUS98116")
        check("not whole" in (why or "") and w.left() == [], f"a copy that is not whole (RPCS3 was writing) is dropped: {why}")
        check(w.offer(lambda q: True) == "failed" and w.said[-1][1] and w.marker() is None,
              f"offer says why as an error, and asks again next time: {w.said}")
    finally:
        rs.loc.copy_save = real_copy

    def race(src, dst, **kw):
        r = real_copy(src, dst, **kw)
        (w.savedata / "BCUS98116").mkdir()
        (w.savedata / "BCUS98116" / "PROFILE.SAV").write_bytes(b"made by the game meanwhile")
        return r
    rs.loc.copy_save = race
    try:
        why = rs.bring(found, str(w.vfs), "BCUS98116")
    finally:
        rs.loc.copy_save = real_copy
    check(why and w.left() == ["BCUS98116"] and
          (w.savedata / "BCUS98116" / "PROFILE.SAV").read_bytes() == b"made by the game meanwhile",
          f"a save made while the copy ran stays: {why}")
    (w.savedata / ".rpcs3-9").mkdir()
    try:
        rs._into_place(str(w.savedata / ".rpcs3-9"), str(w.savedata / "BCUS98116"))
        check(False, "a rename over a save is refused")
    except OSError:
        check((w.savedata / "BCUS98116" / "PROFILE.SAV").is_file(), "and the rename itself never replaces a save")

# Never into RPCS3: an install inside its folder, and a savedata folder that is a link into it
with tempfile.TemporaryDirectory() as tmp:
    w = World(tmp)
    save(w.home, "BCUS98116", 1_700_000_000)
    found = rs.find()[0]
    before = tree(w.rp)
    check("inside an RPCS3 folder" in (rs.bring(found, str(w.rp / "vekta"), "BCUS98116") or "") and
          tree(w.rp) == before, "a destination in RPCS3's folder is refused, nothing written there")
    try:
        w.savedata.parent.mkdir(parents=True)
        (w.home2 / "savedata").mkdir(parents=True)
        os.symlink(w.home2 / "savedata", w.savedata, target_is_directory=True)
        before = tree(w.rp)
        check("inside an RPCS3 folder" in (rs.bring(found, str(w.vfs), "BCUS98116") or "") and w.offer() == "none" and
              tree(w.rp) == before, "nor through a link; and it is not offered")
    except OSError:
        print("     (links cannot be made here)")

# offer(): once
with tempfile.TemporaryDirectory() as tmp:
    w = World(tmp)
    src = save(w.home, "BCUS98116", 1_700_000_000)
    asked = []
    check(w.offer(lambda q: asked.append(q)) == "declined" and w.left() == [] and w.marker() == "declined" and
          len(asked) == 1 and str(src) in asked[0] and "20" in asked[0] and "not changed" in asked[0],
          f"the question names the folder and the day; no: nothing copied: {asked}")
    check(w.offer() == "asked", "and it is not asked again")
    check(w.offer(answer="copy") == "copied" and w.marker() == "copied" and w.left() == ["BCUS98116"],
          f"--saves copy still copies later, without a question: {w.said}")
with tempfile.TemporaryDirectory() as tmp:
    w = World(tmp)
    save(w.home, "BCUS98116", 1_700_000_000)
    real_find, rs.find = rs.find, lambda hint=None: no_question("looked")
    try:
        check(w.offer(answer="skip") == "declined" and w.marker() == "declined", "--saves skip looks for nothing")
        (w.work / "saves-offer").unlink()
        check(w.offer() == "failed" and w.said[-1][1] and w.offer() == "asked",
              f"a surprise is told once and stops nothing: {w.said}")
    finally:
        rs.find = real_find
with tempfile.TemporaryDirectory() as tmp:
    w = World(tmp, "BLES00001")
    save(w.home, "BCUS98116", 1_700_000_000)
    check(w.offer() == "none" and w.marker() is None and rs.wanted_name(str(w.tmp)) is None,
          "no PARAM.SFO of this game: nothing offered, no marker")
with tempfile.TemporaryDirectory() as tmp:
    w = World(tmp)
    save(w.home, "BCUS98116", 1_700_000_000)
    moved = w.tmp / "saves here"
    check(w.offer(answer="copy", environ={"PS3_GAMEDATA_ROOT": str(moved)}) == "copied" and w.left() == [] and
          (moved / "dev_hdd0/home/00000001/savedata/BCUS98116/PROFILE.SAV").is_file(),
          "PS3_GAMEDATA_ROOT: where the game itself keeps its saves then")
    lib = ROOT / "work" / "ps3recomp-patched" / "libs" / "system" / "cellSaveData.c"
    if os.name != "nt" or lib.is_file():    # the Windows CI job has no patched tree
        t = lib.read_text(encoding="utf-8", errors="replace")
        check('"./gamedata/dev_hdd0/home/00000001/savedata"' in t and 'getenv("PS3_GAMEDATA_ROOT")' in t and
              "fd.cFileName[0] == '.'" in t and "de->d_name[0] == '.'" in t,
              "the folder is cellSaveData.c's own, whose listing skips names that start with a dot")

# The player's RPCS3 in an unusual place: the one the game files of the install lie in
with tempfile.TemporaryDirectory() as tmp:
    w = World(tmp)
    save(w.home, "BCUS98116", 1_700_000_000)
    game = w.rp / "dev_hdd0" / "game" / "NPUA80856"
    game.mkdir(parents=True)
    import firstrun  # noqa: E402
    firstrun.write_paths(str(w.work), {"game": str(game), "eboot": str(w.work / "prep" / "EBOOT.elf")}, str(w.root))
    rs.loc._candidate_paths = lambda hint: [(pathlib.Path(hint), "hint")] if hint else []
    check(rs.saved_hint(str(w.work)) == str(w.rp) and w.offer(lambda q: True) == "copied",
          f"found through work/paths.env: {rs.saved_hint(str(w.work))} {w.said}")

# launch.py's door before the game starts, and --saves on its way
with tempfile.TemporaryDirectory() as tmp:
    w = World(tmp)
    save(w.home, "BCUS98116", 1_700_000_000)
    real = {k: getattr(launch, k) for k in ("ask", "can_ask", "notify")}
    asked, told, so = [], [], sys.stdout
    launch.ask = lambda text: asked.append(text) or False
    launch.notify = lambda text, error=True: told.append(text)
    env = {"KZ_VFS": str(w.vfs), "KZ_WORK": str(w.work)}

    def door(started="setup", can=True, answer=None):
        launch.can_ask = lambda: can
        sys.stdout = io.StringIO()
        try:
            return launch.offer_saves_before_play(str(w.root), dict(env, KZ_STARTED_BY=started), answer)
        finally:
            sys.stdout = so
    try:
        check(door("recomplauncher") is None and door("quiver") is None and door(can=False) is None and
              not asked and w.marker() is None, "started by RecompLauncher or Quiver, or with no way to ask: not looked for")
        check(door() == "declined" and len(asked) == 1 and door() == "asked" and len(asked) == 1,
              "the first start of an install the setup built asks, once")
        check(door("recomplauncher", False, "copy") == "copied" and w.left() == ["BCUS98116"] and not told,
              f"--saves copy needs no question: {w.left()}")
    finally:
        for k, v in real.items():
            setattr(launch, k, v)
p = launch.parser()
check(launch.firstrun_args(str(ROOT / "nowhere"), p.parse_args(["--game", "/g", "--saves=copy"]), {})[-2:] ==
      ["--saves", "copy"] and "--saves" not in launch.firstrun_args(str(ROOT / "nowhere"), p.parse_args([]), {}),
      "launch.py passes --saves on to firstrun.py, and only when given")

# The command, by hand
with tempfile.TemporaryDirectory() as tmp:
    w = World(tmp)
    src = save(w.home, "BCUS98116", 1_700_000_000)
    other = save(w.home, "BCES01743", 1_700_000_900)
    env = {k: v for k, v in os.environ.items() if k not in ("XDG_CONFIG_HOME",)}
    empty = w.tmp / "nobody"
    empty.mkdir()
    env.update(HOME=str(empty), USERPROFILE=str(empty), LOCALAPPDATA=str(empty), APPDATA=str(empty))

    def command(*args):
        r = subprocess.run([sys.executable, str(ROOT / "tools" / "release" / "rpcs3_saves.py"), "--root", str(w.root),
                            "--rpcs3", str(w.rp), *args], capture_output=True, text=True, env=env)
        return r.returncode, r.stdout + r.stderr
    rc, out = command("--list")
    lines = [ln for ln in out.splitlines() if str(w.rp) in ln]
    check(rc == 0 and len(lines) == 2 and str(other) in lines[0] and "another edition" in lines[0] and
          str(src) in lines[1] and "another" not in lines[1] and w.left() == [] and w.marker() is None,
          f"--list shows the saves and writes nothing: {out}")
    rc, out = command("--copy")
    check(rc == 0 and w.left() == ["BCUS98116"], f"--copy takes this edition's: {rc} {out}")
    rc, out = command("--copy")
    check(rc == 1 and "has a save" in out, f"and not over it: {rc} {out}")

rs.loc._candidate_paths = real_places
os.environ.clear()
os.environ.update(old_env)
print("test_rpcs3_saves:", "FAIL" if fails else "ok")
sys.exit(1 if fails else 0)
