#!/usr/bin/env python3
"""In-game check of the languages (Menu, Voice and Subtitle Language on the PC page) and of Aim Mode and Sprint Mode, for
both editions (made for the European one, which has six languages). Needs the game and a GPU; not a host test. The menus
are walked on PAD_FILE, and what is checked is read from the running game's own memory and its log:

  movies    a start with each language as the menus': the voices' stream the game itself picks for the opening movie is
            the one languages.h says (movie_track), and with another voice_language the movie takes that one's
  campaign  every Menu Language on the PC page: the game's language name and its text tables are the new language's at
            once; then Level 1 with the menus, the voices and the subtitles in three languages: the voices' sounds in
            memory, every line's subtitle against the copy's own lumps; every Subtitle Language from the pause menu:
            nothing changes until the menu closes, then every line; a Voice Language changed there is heard after Restart
  split     the same in a two-player Battlefields match (the voices with the next match)
  pads      Aim Mode and Sprint Mode in such a match, for each player on a virtual gamepad of his own
  keys      Aim Mode and Sprint Mode, each value with each of the other's, in Level 1: with real key and mouse presses
            (xdotool) and with a virtual gamepad, the rows changed on Controls > Advanced Settings

    tools/tests/ingame_language_aim.py --vfs work/vfs-test --out work/language-aim [--runs movies,campaign,split,pads]
    tools/tests/ingame_language_aim.py --vfs work/vfs-test --out work/language-aim --runs keys --display :78

The game runs from <out>/saves, apart from the VFS, as in an install of the Windows setup (launch.py data_dir); the
settings, the saves and the key file there are deleted. Give it a test copy of the VFS all the same. `keys` types into the X
display it is given, so give it one of its own and never the desktop's: Xvfb, or a nested one, for example
`dbus-run-session gnome-shell --headless --no-x11 --virtual-monitor 1920x1080 --wayland-display=wl-test` and in it
`WAYLAND_DISPLAY=wl-test Xwayland :78 -geometry 1920x1080 -fullscreen -ac -noreset`. Every run waits for the machine's
benchmark lock (one game at a time) and runs on CPUs 0-3. Pictures go to <out>/<run>-*.png, for a person to look at.
"""
import argparse
import contextlib
import fcntl
import os
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import time

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path[:0] = [os.path.join(ROOT, "tools"), os.path.join(ROOT, "tools", "perf")]
import edition_map  # noqa: E402
import subtitle_export  # noqa: E402
import sweep  # noqa: E402

START, X, O, SQ, UP, RIGHT, DOWN, LEFT = 0x8, 0x4000, 0x2000, 0x8000, 0x10, 0x20, 0x40, 0x80
# languages.h: ini value, the game's name, the movies' stream
LANGS = {"en": ("English", 1), "fr": ("French", 2), "es": ("Spanish", 5), "de": ("German", 4), "it": ("Italian", 3),
         "nl": ("Dutch", 1)}
LANG_ROW, VOICE_ROW, SUB_ROW = 27, 28, 29   # the PC page's rows (pcoptions.cpp, KZPCROWS)
AIM_ROW, SPRINT_ROW = 10, 11                # Advanced Settings' (ControllerConfigAdvancedEntry)
GAME = 0x00828734                           # the game object; +0xCC its language's name
TALK = (0x0055A460, 0x0055A4F8, 0x0055A590, 0x0056DC50)   # native_ppu/subtitle.cpp; US addresses
RADIO, LIST_BOX = 0x0056AB70, 0x00567340
HEAP = (0x10000000, 0x30000000)
SAVES = "gamedata/dev_hdd0/home/00000001/savedata"
L3, R3 = 0x80, 0x100                        # SDL_CONTROLLER_BUTTON_LEFTSTICK, _RIGHTSTICK as masks

results = []


def ok(run, name, cond, note=""):
    results.append((run, name, bool(cond)))
    print(f"{'PASS' if cond else 'FAIL'}  {run:<9} {name}{f'  ({note})' if note else ''}", flush=True)
    return bool(cond)


class Game:
    """One run of the game: input, its memory (/proc/PID/mem; KZ_PTRACER=1 lets this process read it), its log."""

    def __init__(self, a, name, ini, env, display=None):
        self.a, self.name, self.display = a, name, display
        base = os.path.join(a.out, name)
        self.log, self.pad, self.dump = base + ".log", base + ".pad", base + ".dump"
        self.vpad = [base + ".vpad", base + ".vpad1"]
        shutil.rmtree(self.dump, ignore_errors=True)
        os.makedirs(self.dump)
        open(self.pad, "w").close()
        for i in range(2):
            self.virtual(pad=i)
        shutil.rmtree(os.path.join(a.saves, SAVES), ignore_errors=True)
        with contextlib.suppress(FileNotFoundError):
            os.remove(os.path.join(a.saves, "kz1hd_keys.ini"))
        self.ini_path = os.path.join(a.saves, "kz1hd_pc.ini")
        with open(self.ini_path + ".t", "w") as f:
            f.writelines(f"{k}={v}\n" for k, v in dict(sweep.INI, **ini).items())
        os.replace(self.ini_path + ".t", self.ini_path)
        self.proc = subprocess.Popen(
            ["taskset", "-c", "0-3", a.bin, os.path.join(a.vfs, "PS3_GAME/USRDIR/EBOOT.elf")], cwd=a.saves,
            stdout=open(self.log, "wb"), stderr=subprocess.STDOUT, env=dict(
                {k: v for k, v in os.environ.items() if k not in ("PS3_LANG", "WAYLAND_DISPLAY", "DISPLAY")},
                PS3RECOMP_VK_WINDOW="1" if display else "0", GCM_PARK_SKIP="1", PS3RECOMP_VK_GUEST_PROGRAMS="1",
                PS3_VFS_ROOT=a.vfs, KZ_PTRACER="1", KZ_LOOKLOG="1", KZ_STATS="1", KZ_DEBUG_GOD="1", KZ_DEBUG_MENU="1", KZ_UNLOCK_LEVELS="1",
                PAD_FILE=self.pad, PAD_VIRTUAL_FILE=self.vpad[0], PAD_VIRTUAL_FILE_1=self.vpad[1],
                PS3RECOMP_VK_DUMP=self.dump + "/f%06u.ppm", PS3RECOMP_VK_DUMP_TRIGGER=self.dump + "/go",
                LD_LIBRARY_PATH=os.path.join(os.path.dirname(a.bin), "lib"),
                **({"DISPLAY": display, "SDL_VIDEODRIVER": "x11"} if display else {}), **env))
        self.mem = None

    def close(self):
        alive = self.proc.poll() is None
        self.proc.kill()
        self.proc.wait()
        if self.mem:
            self.mem.close()
        shutil.rmtree(self.dump, ignore_errors=True)
        for f in (self.pad, *self.vpad):
            os.remove(f)
        subprocess.run([sys.executable, os.path.join(ROOT, "tools/perf/run_manifest.py"), self.log, "--binary", self.a.bin,
                        "--note", f"ingame_language_aim {self.name}"])
        bad = [p for p in ("device lost", "[kz-crash]", "[kz-hang]") if p in self.text()]
        ok(self.name, "the game runs to the end", alive and not bad, ", ".join(bad))

    # ---- the log
    def text(self, start=0):
        with open(self.log, "rb") as f:
            f.seek(start)
            return f.read().decode("latin1")

    def end(self):
        return os.path.getsize(self.log)

    def wait(self, rx, secs, start=0):
        """the last match of rx in the log from `start` on, waited for"""
        t = time.time() + secs
        while True:
            m = list(re.finditer(rx, self.text(start)))
            if m or time.time() > t or self.proc.poll() is not None:
                return m[-1] if m else None
            time.sleep(0.3)

    def ini(self):
        with open(self.ini_path) as f:
            return dict(ln.strip().split("=", 1) for ln in f if "=" in ln)

    # ---- input
    def press(self, mask, wait=0.5, frames=4):
        t = time.time() + 20
        with open(self.pad, "w") as f:
            f.write(f"0x{mask:04X} {frames}\n")
        while os.path.getsize(self.pad):
            if time.time() > t or self.proc.poll() is not None:
                raise RuntimeError(f"{self.name}: the game does not read the pad")
            time.sleep(0.03)
        time.sleep(wait + frames / 60)

    def virtual(self, buttons=0, ly=0, pad=0):
        with open(self.vpad[pad] + ".t", "w") as f:
            f.write(f"{buttons:X} 0 {ly} 0 0 0 0\n")
        os.replace(self.vpad[pad] + ".t", self.vpad[pad])

    def x(self, *a):
        return subprocess.run(["xdotool", *map(str, a)], env=dict(os.environ, DISPLAY=self.display), check=True,
                              capture_output=True, text=True).stdout

    def shot(self, label):
        old = set(os.listdir(self.dump))
        go = os.path.join(self.dump, "go")
        open(go, "w").close()
        time.sleep(0.5)
        os.remove(go)
        time.sleep(0.5)
        new = sorted(set(os.listdir(self.dump)) - old)
        if new:
            subprocess.run(["ffmpeg", "-y", "-loglevel", "error", "-i", os.path.join(self.dump, new[-1]),
                            os.path.join(self.a.out, f"{self.name}-{label}.png")], check=True)
        for f in new:
            os.remove(os.path.join(self.dump, f))

    # ---- memory
    def host(self, at, n):
        return os.pread(self.mem.fileno(), n, at)

    def attach(self):
        """after the first frame: the guest's memory"""
        if not self.wait(r"\[kz-stats\]", 60):
            raise RuntimeError(f"{self.name}: no first frame")
        self.mem = open(f"/proc/{self.proc.pid}/mem", "r+b", 0)
        self.sym = {m[1]: int(m[0], 16) for m in re.findall(
            r"^(\w+) \w (?:_ZL\d+)?(vm_base|s_boxes|s_nboxes)$",
            subprocess.run(["nm", self.a.bin], capture_output=True, text=True).stdout, re.M)}
        self.vm = struct.unpack("<Q", self.host(self.sym["vm_base"], 8))[0]

    def r(self, at, f=">I"):
        return struct.unpack(f, self.host(self.vm + at, struct.calcsize(f)))[0]

    def string(self, at):
        p = self.r(at)
        return self.host(self.vm + p + 0x10, self.r(p + 8)).decode("latin1") if p else ""

    def heap(self):
        """the guest's memory that is in use, in pieces of 1 MiB"""
        out = []
        for at in range(*HEAP, 1 << 20):
            with contextlib.suppress(OSError):
                d = self.host(self.vm + at, 1 << 20)
                if d.count(0) < len(d):
                    out.append((at, d))
        return out

    def language(self):
        return self.string(self.r(GAME) + 0xCC)

    def lines(self):
        """[(name, the lump it was read from, subtitle)] of the talk lines and radio messages in memory"""
        heap = dict(self.heap())

        def string(p):
            d, o = heap.get(p & ~0xFFFFF), p & 0xFFFFF
            n = struct.unpack_from(">I", d, o + 8)[0] if d and o < 0xFFFF0 else 0
            return d[o + 16:o + 16 + n].decode("latin1") if 0 < n < 4096 else ""
        out = []
        for vt, sub in [(v, 0x1C) for v in TALK] + [(RADIO, 0x18)]:
            word = re.escape(struct.pack(">I", self.a.ga(vt)))
            for d in heap.values():
                for m in re.finditer(word, d):
                    if m.start() % 4 == 0 and m.start() + 0x20 <= len(d):
                        name, lump, text = (string(struct.unpack_from(">I", d, m.start() + i)[0]) for i in (0xC, 8, sub))
                        if name:
                            out.append((name, lump, plain(text)))
        return out

    def shown(self):
        """the subtitle on the screen (GameSystem::SetSubtitle func_0021C808: count +0x1E4, 12-byte rows +0x1EC)"""
        gs = self.r(GAME)
        return " ".join(self.string(self.r(gs + 0x1EC) + 12 * i).strip() for i in range(min(self.r(gs + 0x1E4), 8)))

    def player(self, p=0):
        """(record's player, its actor)"""
        fp = self.r(self.r(self.r(self.r(GAME) + 0x78) + 0x220) + p * 0x1E0 + 0xD8)
        return fp, self.r(fp + 0x31C)

    def aims(self, p=0):
        return self.r(self.player(p)[1] + 0x438) != 0

    def sprints(self, p=0):
        return bool(self.r(self.player(p)[0] + 0x30) >> 2 & 1)

    def place(self, p=0, at=None):
        """the actor's position, or puts it there (the mover holds its own copy)"""
        act = self.player(p)[1]
        if not at:
            return self.host(self.vm + act + 0x50, 12)
        for ea in (act + 0x50, self.r(act + 0x9C) + 0x38):
            os.pwrite(self.mem.fileno(), at, self.vm + ea)

    # ---- menus
    def row(self):
        """the selected row of the list in front, or None"""
        n = struct.unpack("<I", self.host(self.sym["s_nboxes"], 4))[0]
        boxes = struct.unpack("<64I", self.host(self.sym["s_boxes"], 256))
        for i in range(min(n, 64)):
            b = boxes[(n - 1 - i) % 64]
            if b and self.r(b) == self.a.ga(LIST_BOX) and self.r(b + 0x38, ">f") == 1.0 and self.r(b + 0x41, "B"):
                return self.r(b + 0x12C, ">i")
        return None

    def go_row(self, want):
        for _ in range(60):
            at = self.row()
            if at is None:
                raise RuntimeError(f"{self.name}: no list in front")
            if at == want:
                return
            self.press(DOWN if at < want else UP, 0.15)
        raise RuntimeError(f"{self.name}: row {want} not reached")

    def front_end(self):
        """from the start to the front end's bar, on Game"""
        time.sleep(14)
        self.press(START, 3)
        self.press(X, 3)
        self.press(O, 1.5)

    def pause(self, *rows):
        """the pause menu, then a page of it by its rows; back() closes both"""
        self.press(START, 2.5)
        for r in rows:
            self.go_row(r)
            self.press(X, 2)

    def back(self, n):
        for _ in range(n):
            self.press(O, 1.5)
        time.sleep(1)

    def choose(self, row, key, want):
        """steps the row to the ini value `want`"""
        self.go_row(row)
        for _ in range(12):
            if self.ini().get(key) == want:
                return True
            self.press(RIGHT, 0.4)
        return False


def table(a, game):
    """{key: text} of the front end's table in the player's copy (docs/dev/formats.md, SimpleText.dat)"""
    if game not in a.tables:
        with tempfile.TemporaryDirectory() as tmp:
            name = f"Localized/{game}/FrontEnd/SimpleText.dat"
            subprocess.run([sys.executable, os.path.join(ROOT, "tools/psarc_ls.py"), a.psarc, tmp, name], check=True,
                           capture_output=True)
            with open(os.path.join(tmp, name), "rb") as f:
                d = f.read()
        out, o = {}, 0
        while o < len(d):
            n = struct.unpack_from("<I", d, o + 4)[0]
            key, o = d[o + 8:o + 8 + n], o + 8 + n
            n = struct.unpack_from("<I", d, o)[0]
            out[key], o = d[o + 4:o + 4 + n], o + 4 + n
        a.tables[game] = out
    return a.tables[game]


def plain(text):
    """a subtitle with spaces for its control bytes, as the port writes it (languages.cpp, kz_subtitle_rows); the European
    Spanish lines have \\x01\\x1C and \\x01\\x1D"""
    return re.sub(r"[\0-\x1F]", " ", text)


def pack(a, game):
    if game not in a.packs:
        a.packs[game] = {n: plain(t) for n, t in subtitle_export.export(a.psarc, game).items()}
    return a.packs[game]


def setup(a):
    """what the runs need to know about the copy"""
    rows = edition_map.load()
    with open(os.path.join(a.vfs, "PS3_GAME/PARAM.SFO"), "rb") as f:
        title = edition_map.sfo_fields_bytes(f.read()).get("TITLE_ID", "")
    a.eu = edition_map.edition_of(title) == "EU"
    a.ga = (lambda at: edition_map.eu(at, rows)) if a.eu else (lambda at: at)
    a.psarc = os.path.join(a.vfs, "PS3_GAME/USRDIR/data_ps3.psarc")
    a.langs = list(LANGS)[:None if a.eu else 3]
    a.tables, a.packs = {}, {}


def check_lines(g, run, name, voice, sub):
    """the level's lines were read from the voices' lumps, and each shows the subtitle the copy has for it in `sub`"""
    lines, texts = g.lines(), pack(g.a, sub)
    said = sum(f"localized/{voice.lower()}/" in lump.lower() for _, lump, _ in lines)
    right = [n for n, _, text in lines if texts.get(n) == text]
    ok(run, name, lines and said == len(right) == len(lines),
       f"{len(lines)} lines, {said} from {voice} lumps, {len(right)} with the {sub} subtitle")


def check_movie(g, run, name, sub):
    """while a movie plays: its lines, all in memory at once, show the copy's subtitles in `sub`; a line the copy has
    empty in `sub` (German 09_outro_27, three Italian ones) keeps the menus' text (native_ppu/subtitle.cpp)"""
    lines, texts = g.lines(), pack(g.a, sub)
    right, bare = sum(texts.get(n) == text for n, _, text in lines), [n for n, _, _ in lines if n not in texts]
    ok(run, name, len(lines) > 100 and len(bare) < 5 and right == len(lines) - len(bare),
       f"{len(lines)} lines, {right} with the {sub} subtitle{', none in the copy for ' + ' '.join(bare) if bare else ''}")


def loaded(g, lumps, secs=150):
    """waits until lines of these lumps are in memory and the player stands in the level"""
    t = time.time() + secs
    while time.time() < t and g.proc.poll() is None:
        with contextlib.suppress(OSError):
            if any(lumps in lump.lower() for _, lump, _ in g.lines()) and g.r(g.player()[1] + 0x354) == 4:
                time.sleep(6)
                return True
        time.sleep(1)
    return False


def movie(g, name, start, secs=60):
    m = g.wait(rf"\[kz-sail\] open \S*{name}[^\n]* audio (\d)", secs, start)
    return int(m[1]) if m else None


def run_movies(a):
    cases = [(k, None) for k in a.langs] + [("en", "fr"), ("fr", "en")]
    if a.eu:
        cases += [("en", "de"), ("de", "it"), ("it", "nl"), ("nl", "es")]
    for menus, voice in cases:
        run = "movie-" + menus + (f"-{voice}" if voice else "")
        g = Game(a, run, {"language": menus, "intro": "on", **({"voice_language": voice} if voice else {})}, {})
        try:
            g.attach()
            got, want = movie(g, "Movies/Intro/Intro.avi", 0, 90), LANGS[voice or menus][1]
            ok(run, "the opening movie's voices", got == want,
               f"stream {got}, languages.h says {want}; {'voice_language' if voice else 'the game picked it'}")
        finally:
            g.close()


def run_campaign(a):
    run = "campaign"
    g = Game(a, run, {"language": "en"}, {})
    try:
        g.attach()
        g.front_end()
        g.press(LEFT, 1.5)
        g.press(X, 2)
        g.press(X, 2.5)
        # Menu Language: at once
        def there():
            heap = g.heap()
            return sum(any(v in d for _, d in heap) for v in own)
        been = {"en"}
        for k in [k for k in a.langs if k != "en"] + ["en", "de" if a.eu else "es"]:
            name, start = LANGS[k][0], g.end()
            others = {v for o in a.langs if o != k for v in table(a, LANGS[o][0]).values()}
            own = [v for v in table(a, name).values() if len(v) >= 12 and v not in others]
            before = there()   # a language not chosen before is not there yet (a text or two may be: part of another's)
            g.choose(LANG_ROW, "language", k)
            g.wait(rf"\[kz\] menus: {name}", 5, start)
            time.sleep(0.5)
            after = there()
            ok(run, f"Menu Language {name}, at once",
               g.language() == name and own and after == len(own) and (k in been or 10 * before < len(own)),
               f"the game says {g.language()}, {after} of {len(own)} of its own texts in memory, {before} before")
            been.add(k)
            g.shot("menus-" + k)
        menus = g.ini()["language"]
        g.choose(VOICE_ROW, "voice_language", "en")
        g.choose(SUB_ROW, "subtitle_language", "fr")
        g.back(1)
        g.press(DOWN)
        g.press(X, 2)
        g.go_row(3)
        g.press(RIGHT)
        ok(run, "Options > Audio > Subtitles on", g.r(g.r(GAME) + 0x17D, "B") == 1)
        g.back(2)
        g.press(RIGHT, 1.5)
        g.press(X, 2)
        g.press(X, 3)
        for _ in range(11):
            g.press(UP, 0.4)
        start = g.end()
        for _ in range(3):
            g.press(X, 3)
        ok(run, "Level 1's movie: English voices", movie(g, "Level 1/Intro.avi", start) == 1)
        time.sleep(20)
        g.shot("movie")
        check_movie(g, run, "... and French subtitles", "French")
        ok(run, f"Level 1 loads: {LANGS[menus][0]} menus, English voices, French subtitles",
           loaded(g, "level_01_1") and g.language() == LANGS[menus][0])
        check_lines(g, run, "its lines", "English", "French")
        # a line on the screen
        t, text = time.time() + 90, ""
        while not text and time.time() < t:
            text = g.shown()
            time.sleep(0.2)
        g.shot("line")
        ok(run, "the line on the screen is a French one",
           text and any(" ".join(text.split()) == " ".join(v.split()) for v in pack(a, "French").values()))
        # Subtitle Language: when the menu closes
        now = "French"
        for k in [k for k in a.langs if k != "fr"] + ["fr"]:
            g.pause(3)
            g.choose(SUB_ROW, "subtitle_language", k)
            check_lines(g, run, f"Subtitle Language {LANGS[k][0]}, the menu still open", "English", now)
            g.back(2)
            now = LANGS[k][0]
            check_lines(g, run, f"Subtitle Language {now}, the menu closed", "English", now)
        # Voice Language: with the next level; until then the subtitles that follow the voices follow the old ones
        said = "English"
        steps = [("es", "de", "voices"), ("it", "menus", "voices"), ("nl", "menus", "en")] if a.eu else [
            ("es", "fr", "voices")]
        steps += [("fr", "menus", "voices"), ("en", "es", "voices")]
        for menus, voice, sub in steps:
            g.pause(3)
            g.choose(LANG_ROW, "language", menus)
            g.choose(VOICE_ROW, "voice_language", voice)
            g.choose(SUB_ROW, "subtitle_language", sub)
            g.back(2)
            label = f"menus {menus}, voices {voice}, subtitles {sub}"
            check_lines(g, run, f"{label}: until the next load", said, said if sub == "voices" else LANGS[sub][0])
            start, said = g.end(), LANGS[menus if voice == "menus" else voice][0]
            g.pause(5, 0)
            g.press(X, 2)
            got = movie(g, "Level 1/Intro.avi", start)
            ok(run, f"{label}: the movie after Restart", got == {n: t for n, t in LANGS.values()}[said], f"stream {got}")
            time.sleep(20)
            g.shot(f"restart-{menus}-{voice}-{sub}")
            check_movie(g, run, f"{label}: its subtitles", said if sub == "voices" else LANGS[sub][0])
            loaded(g, "level_01_1")
            check_lines(g, run, f"{label}: after Restart", said, said if sub == "voices" else LANGS[sub][0])
    finally:
        g.close()


class Pad:
    """aim, sprint and forward on a virtual gamepad"""

    def __init__(self, g, p=0):
        self.g, self.p, self.held = g, p, set()

    def set(self, what, down):
        (self.held.add if down else self.held.discard)(what)
        self.g.virtual((L3 if "sprint" in self.held else 0) | (R3 if "aim" in self.held else 0),
                       -32767 if "forward" in self.held else 0, self.p)


class Keys:
    """the same on the keyboard and the mouse, by the default key map"""
    p = 0
    KEYS = {"forward": ("key", "w"), "sprint": ("key", "Shift_L"), "aim": ("mouse", "3")}

    def __init__(self, g):
        self.g = g

    def set(self, what, down):
        kind, name = self.KEYS[what]
        self.g.x(kind + ("down" if down else "up"), name)


def check_aim_sprint(g, run, dev, aim, sprint, other=None):
    """one device's aim and sprint in these modes; `other`: a player whose state must not move meanwhile"""
    p, moved = dev.p, []

    def seen(read, secs=0.7):
        """the state's values over these seconds"""
        vals, t = [], time.time() + secs
        while time.time() < t:
            vals.append(read(p))
            if other is not None:
                moved.append(g.aims(other) or g.sprints(other))
            time.sleep(0.02)
        return vals

    def tap(what, settle=0.45):
        dev.set(what, True)
        time.sleep(0.15)
        dev.set(what, False)
        time.sleep(settle)

    home = g.place(p)
    # Aim
    tap("aim")
    after = all(seen(g.aims))
    if aim == "toggle":
        tap("aim")
        ok(run, f"aim=toggle, sprint={sprint}: a press aims, the next one stops", after and not any(seen(g.aims)))
    else:
        dev.set("aim", True)
        time.sleep(0.4)
        held = all(seen(g.aims, 1.5))
        dev.set("aim", False)
        time.sleep(0.45)
        ok(run, f"aim=hold, sprint={sprint}: aims while the button is held only",
           held and not after and not any(seen(g.aims)))
    # Sprint: the game's bit goes off for a moment at a bump, so "sprints" is most of the time. Each run is short:
    # in Level 1's second section a wall 8.3 m ahead of the start ends a sprint in either mode
    def runs():
        v = seen(g.sprints, 0.5)
        return sum(v) > len(v) / 2

    def go(on):
        """back at the start with a full stamina, and off from there; whether that was a walk"""
        dev.set("forward", False)
        time.sleep(0.6)
        g.place(p, home)
        t = time.time() + 15
        while g.r(g.player(p)[0] + 0x30C, ">f") < 95 and time.time() < t:
            time.sleep(0.2)
        dev.set("forward", on)
        time.sleep(0.2)
        return not any(seen(g.sprints, 0.3))
    walk = go(True)
    if sprint == "toggle":
        tap("sprint", 0.25)
        on = runs()
        tap("sprint", 0.25)
        off = not any(seen(g.sprints, 0.4))
        walk &= go(True)
        tap("sprint", 0.25)
        again = runs()
        dev.set("forward", False)
        time.sleep(0.5)
        dev.set("forward", True)
        time.sleep(0.3)
        stopped = not any(seen(g.sprints, 0.4))
        ok(run, f"sprint=toggle, aim={aim}: a press sprints until the next one, or until the player stops",
           walk and on and off and again and stopped, f"walk {walk}, on {on}, off {off}, on {again}, stopped {stopped}")
    else:
        dev.set("sprint", True)
        time.sleep(0.3)
        on = runs()
        dev.set("sprint", False)
        time.sleep(0.3)
        off = not any(seen(g.sprints, 0.4))
        ok(run, f"sprint=hold, aim={aim}: sprints while the button is held only", walk and on and off,
           f"walk {walk}, on {on}, off {off}")
    go(False)
    if other is not None:
        ok(run, f"aim={aim}, sprint={sprint}: the other player neither aims nor sprints", moved and not any(moved))


def modes(g, aim, sprint):
    """sets the two rows in Pause > Controls > Advanced Settings"""
    g.pause(2, 0)
    done = g.choose(AIM_ROW, "aim", aim) and g.choose(SPRINT_ROW, "sprint", sprint)
    g.shot(f"aim-{aim}-sprint-{sprint}")
    g.back(3)
    return done


def match(a, run, ini):
    """a game in a two-player Battlefields match, each player on a virtual gamepad of his own"""
    g = Game(a, run, {"controllers": "separate", **ini}, {"PAD_VIRTUAL": "xbox,xbox"})
    try:
        g.attach()
        g.front_end()
        g.press(X, 2)
        g.press(DOWN)
        g.press(X, 3)
        g.go_row(1)          # Two Player
        for _ in range(6):   # the teams, the game type, the map, the bots, the settings: as offered
            g.press(X, 3)
        ok(run, "a two-player match loads", loaded(g, "/online/"))
        g.shot("match")
        return g
    except BaseException:
        g.close()
        raise


def run_split(a):
    run = "split"
    g = match(a, run, {"language": "de" if a.eu else "es", "voice_language": "en", "subtitle_language": "fr"})
    try:
        check_lines(g, run, "English voices, French subtitles", "English", "French")
        steps = [("nl", "it", "de"), ("it", "de", "voices")] if a.eu else [("fr", "es", "en"), ("en", "fr", "voices")]
        said = "English"
        for menus, voice, sub in steps:
            start = g.end()
            g.pause(3)
            g.choose(LANG_ROW, "language", menus)
            name = LANGS[menus][0]
            ok(run, f"Menu Language {name}", g.language() == name and g.wait(rf"\[kz\] menus: {name}", 5, start))
            g.choose(VOICE_ROW, "voice_language", voice)
            g.choose(SUB_ROW, "subtitle_language", sub)
            g.back(1)
            g.shot("menus-" + menus)
            g.back(1)
            label = f"voices {voice}, subtitles {sub}"
            check_lines(g, run, f"{label}: until the next match", said, said if sub == "voices" else LANGS[sub][0])
            said = LANGS[voice][0]
            g.pause(5)
            g.press(X, 2)
            time.sleep(10)
            loaded(g, "/online/")
            check_lines(g, run, f"{label}: after Restart", said, said if sub == "voices" else LANGS[sub][0])
    finally:
        g.close()


def run_pads(a):
    run = "pads"
    g = match(a, run, {"language": "it" if a.eu else "fr"})
    try:
        for aim, sprint in (("hold", "toggle"), ("toggle", "hold")):
            ok(run, f"Advanced Settings: aim={aim}, sprint={sprint}", modes(g, aim, sprint))
            for p in (0, 1):
                check_aim_sprint(g, f"pads p{p + 1}", Pad(g, p), aim, sprint, 1 - p)
    finally:
        g.close()


def run_keys(a):
    run = "keys"
    g = Game(a, run, {"language": "de" if a.eu else "es"}, {"PAD_VIRTUAL": "xbox"}, a.display)
    try:
        g.attach()
        g.front_end()
        g.press(X, 2)
        g.press(X, 3)
        g.press(SQ, 1, 10)   # the debug menu's list: Level 1, its second section
        g.press(X, 1, 10)
        g.press(DOWN)
        for _ in range(3):
            g.press(X, 1, 30)
        ok(run, "Level 1 loads", loaded(g, "level_01"))
        g.shot("level")
        window = g.x("search", "--onlyvisible", "--class", "KZ1HD").split()[-1] if a.display else None
        for aim in ("hold", "toggle"):
            for sprint in ("toggle", "hold"):
                ok(run, f"Advanced Settings: aim={aim}, sprint={sprint}", modes(g, aim, sprint))
                if window:
                    g.x("windowfocus", "--sync", window)
                    check_aim_sprint(g, "keyboard", Keys(g), aim, sprint)
                check_aim_sprint(g, "gamepad", Pad(g), aim, sprint)
    finally:
        g.close()


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--vfs", required=True, help="a test copy of the game's VFS")
    ap.add_argument("--out", required=True)
    ap.add_argument("--runs", default="movies,campaign,split,pads,keys")
    ap.add_argument("--display", help="the X display `keys` types into; without it only the gamepad is checked")
    ap.add_argument("--bin", default=os.path.join(ROOT, "work", "build", "KZ1HD"))
    ap.add_argument("--lock", default=os.environ.get("BENCH_LOCK", os.path.join(ROOT, "work/bench.lock")))
    a = ap.parse_args()
    a.vfs, a.out, a.bin = (os.path.abspath(p) for p in (a.vfs, a.out, a.bin))
    work = os.environ.get("KZ_WORK") or os.path.join(ROOT, "work")
    if os.path.realpath(os.path.join(a.vfs, SAVES)) == os.path.realpath(os.path.join(work, "vfs", SAVES)):
        sys.exit("--vfs is the player's run folder: use a test copy")
    a.saves = os.path.join(a.out, "saves")
    os.makedirs(a.saves, exist_ok=True)
    setup(a)
    with open(a.lock, "a") as lock:
        for name in a.runs.split(","):
            fcntl.flock(lock, fcntl.LOCK_EX)   # one game at a time; given back between the runs
            try:
                {"movies": run_movies, "campaign": run_campaign, "split": run_split, "pads": run_pads,
                 "keys": run_keys}[name](a)
            finally:
                fcntl.flock(lock, fcntl.LOCK_UN)
    bad = [r for r in results if not r[2]]
    print(f"{len(results) - len(bad)} of {len(results)} pass")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
