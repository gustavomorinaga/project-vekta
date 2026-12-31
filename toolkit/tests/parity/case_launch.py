"""launch.rs against tools/release/launch.py: the plan of many folders and settings, sessions of a made-up game (a
script on Linux, a small C program for Wine), a made-up firstrun, dialog programs that write down what they are asked,
and a terminal with typed answers. No game data."""
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time

from case_intake import installed, rpcs3
from parity import REPO, Case, norm_times

S = "tools/release/launch.py"
LINUX, WINDOWS = ("linux",), ("windows",)
WINE = "--wine" in sys.argv
MINGW = "/home/user/tc/llvm-mingw-linux/bin/x86_64-w64-mingw32-clang"
ROOT = ["--root", "{box}/root"]
# no real Vulkan loader is needed, and nothing of the PC's own is found
BASE = {"KZ_VULKAN_CHECK": "0", "PATH": "{box}/bin:/usr/bin:/bin"} if not WINE else {"KZ_VULKAN_CHECK": "0"}
SCREEN = {"DISPLAY": ":99"}


def norm(text):
    # datetimes with their zone; how long a session took; what the PC is (the support package's facts)
    text = norm_times(re.sub(r"(\d\d:\d\d:\d\d)[+-]\d\d:\d\d", r"\1", text))
    text = first_line(re.sub(r"after \d+ s", "after <n> s", text))
    text = re.sub(r'"seconds": \d+', '"seconds": <n>', text)
    # how much memory and disk is free changes between two runs
    text = re.sub(r"[\d.]+ GB free|\d+ GB of free memory|about \d+ to \d+ minutes", "<so much>", text)
    # the tools are this program here, scripts there
    text = re.sub(r"\S*python3?(\.\d+)?(\.exe)? \S*tools/release/(launch|firstrun)\.py", r"<tool> \3", text)
    return re.sub(r"\S*[/\\]vekta(\.exe)? (launch|firstrun)", r"<tool> \2", text)


def first_line(text):
    """Python holds what it prints back while firstrun writes to the same pipe; here the lines come in their order."""
    m = re.search(r"^launch: rebuilding first: .*\n", text, re.M)
    return m[0] + text.replace(m[0], "", 1) if m else text


def norm_url(text):
    text = norm(text)
    # with no browser to open, only the Rust program says the form's address
    text = re.sub(r"^launch: The bug report form: .*\n", "", text, flags=re.M)
    return re.sub(r"(system=)[^&\s]*", r"\1<system>", text)


def later(text):
    """A program started and not waited for (xdg-open) is given the time to write what it was asked."""
    time.sleep(0.15)
    return norm_url(text)


def put(path, data="", mode=None):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "wb") as f:
        f.write(data if isinstance(data, bytes) else data.encode())
    if mode:
        os.chmod(path, mode)


# --------------------------------------------------------------------------------------------------- the made-up game
GAME_C = r"""
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <windows.h>
/* Beside KZ1HD.exe, KZ1HD.plan: "log TEXT", "report NAME", "sleep MS", "raise", "exit CODE" */
int main(int argc, char **argv) {
    char p[4096], line[4096];
    GetModuleFileNameA(NULL, p, sizeof p);
    strcpy(strrchr(p, '.'), ".plan");
    FILE *f = fopen(p, "r"), *log = fopen(getenv("KZ_LOG"), "w");
    if (!f || !log) return 99;
    GetCurrentDirectoryA(sizeof p, p);
    fprintf(log, "cwd=%s argc=%d skip=%s vfs=%s\n", p, argc, getenv("GCM_PARK_SKIP"),
            getenv("PS3_VFS_ROOT") ? getenv("PS3_VFS_ROOT") : "");
    while (fgets(line, sizeof line, f)) {
        line[strcspn(line, "\r\n")] = 0;
        if (!strncmp(line, "log ", 4)) fprintf(log, "%s\n", line + 4);
        if (!strncmp(line, "report ", 7)) {
            snprintf(p, sizeof p, "%s\\%s", getenv("KZ_CRASH_DIR"), line + 7);
            FILE *r = fopen(p, "w");
            if (r) { fprintf(r, "begin\nend\n"); fclose(r); }
        }
        fflush(log);
        if (!strncmp(line, "sleep ", 6)) Sleep(atoi(line + 6));
        if (!strncmp(line, "raise", 5)) TerminateProcess(GetCurrentProcess(), 0xC0000005);
        if (!strncmp(line, "exit ", 5)) { fclose(log); ExitProcess(strtoul(line + 5, NULL, 0)); }
    }
    return 0;
}
"""
EXE = None
if WINE:
    d = tempfile.mkdtemp(prefix="parity-game-")
    put(f"{d}/game.c", GAME_C)
    subprocess.run([MINGW, "-O1", "-o", f"{d}/KZ1HD.exe", f"{d}/game.c"], check=True)
    with open(f"{d}/KZ1HD.exe", "rb") as fh:
        EXE = fh.read()
    shutil.rmtree(d)


def sh_of(plan):
    """The same plan as a shell script."""
    out = ['echo "cwd=$PWD argc=$# skip=$GCM_PARK_SKIP vfs=$PS3_VFS_ROOT flips=$PS3_GCM_MAX_QUEUED_FLIPS '
           'by=$KZ_STARTED_BY pipe=$KZ_KLIC_PIPE"']
    for ln in plan.splitlines():
        word, _, rest = ln.partition(" ")
        out.append({"log": f"cat <<'EOF'\n{rest}\nEOF", "report": f'echo begin > "$KZ_CRASH_DIR/{rest}"',
                    "sleep": f"sleep {int(rest or 0) / 1000 if word == 'sleep' else 0}", "raise": "kill -SEGV $$",
                    "kill": f"kill -{rest} $$", "exit": f"exit {rest}"}[word])
    return "#!/bin/sh\n" + "\n".join(out) + "\n"


def game(box, plan="exit 0", root="root"):
    """A folder that is ready to play."""
    r = f"{box}/{root}"
    put(f"{r}/work/vfs/PS3_GAME/USRDIR/EBOOT.elf", "made up")
    put(f"{r}/VERSION", "9.8.7\n")
    if WINE:
        put(f"{r}/work/build-win/KZ1HD.exe", EXE)
        put(f"{r}/work/build-win/KZ1HD.plan", plan + "\n")
    else:
        put(f"{r}/work/build/KZ1HD", sh_of(plan), 0o755)
    return r


def ready(plan="exit 0", more=lambda box, r: None):
    def setup(box):
        more(box, game(box, plan))
    return setup


def ini(text):
    return lambda box, r: put(f"{r}/vekta-install.ini", text)


def journal(*lines):
    return "".join((ln if isinstance(ln, str) else json.dumps(ln)) + "\n" for ln in lines)


def case(name, args, setup=lambda box: None, env=None, **kw):
    return Case(name, "launch", S, ROOT + args, setup, dict(BASE, **(env or {})), norm=kw.pop("norm", norm),
                ignore=("home/.*", "driver.py", "py", "py/*") + kw.pop("ignore", ()), **kw)


# ---------------------------------------------------------------------------------------------------- the plan's cases
def dangling(box, r):
    os.unlink(f"{r}/work/vfs/PS3_GAME/USRDIR/EBOOT.elf")
    os.symlink("gone.elf", f"{r}/work/vfs/PS3_GAME/USRDIR/EBOOT.elf")


def is_folder(box, r):
    os.unlink(f"{r}/work/vfs/PS3_GAME/USRDIR/EBOOT.elf")
    os.mkdir(f"{r}/work/vfs/PS3_GAME/USRDIR/EBOOT.elf")


def no_build(box, r):
    shutil.rmtree(f"{r}/work/build" + ("-win" if WINE else ""))


def edat(box, r):
    put(f"{r}/work/vfs/PS3_GAME/USRDIR/data_ps3.psarc.edat", "NPD\0")


def all_data(box, r):
    edat(box, r)
    put(f"{r}/work/vfs/PS3_GAME/USRDIR/data_ps3.psarc", "PSAR")


def paths_env(box, r):
    put(f"{r}/work/paths.env", ': "${KZ_FULLSCREEN:=1}"\n: "${KZ_STATS:=0}"\n')


DRY = [
    ("ready", ready(), {}),
    ("the archive is there", ready(more=all_data), {}),
    ("only the .edat", ready(more=edat), {}),
    ("no folder", lambda box: None, {}),
    ("no build", ready(more=no_build), {}),
    ("the EBOOT is a folder", ready(more=is_folder), {}),
    ("the environment wins", ready(), {"PS3_GCM_MAX_QUEUED_FLIPS": "2", "PS3_TITLE": "x", "KZ_FULLSCREEN": "1",
                                       "KZ_KLIC_PIPE": "5", "KZ_LOG": "own.log", "KZ_CRASH_DIR": "c d"}),
    ("other folders", lambda box: game(box, root="my games"),
     {"KZ_WORK": "{box}/my games/work", "KZ_VFS": "{box}/my games/work/vfs"}),
    ("a program that is not there", ready(), {"KZ_BIN": "{box}/no such/KZ1HD"}),
    ("saved settings", ready(more=paths_env), {}),
    ("RecompLauncher", ready(), {"RECOMPLAUNCHER_MODE": "desktop"}),
    ("Quiver", ready(more=ini("[install]\n")), {"QUIVER_APP": "x"}),
    ("said by the setup", ready(), {"KZ_STARTED_BY": "setup"}),
    ("a Git clone", ready(more=lambda box, r: put(f"{r}/.git", "gitdir: x")), {}),
    ("portable", ready(more=ini("[install]\nportable=1\n")), {"APPDATA": "{box}/appdata"}),
    ("not portable", ready(more=ini("\ufeff[install]\r\nPortable = 0 \r\n")), {"APPDATA": "{box}/appdata"}),
    ("not portable, no APPDATA", ready(more=ini("[install]\nportable=0\n")), {"APPDATA": ""}),
    ("a damaged .ini", ready(more=ini("portable=0\n")), {"APPDATA": "{box}/appdata"}),
    ("an .ini without the setting", ready(more=ini("[update]\ncheck=1\n")), {"APPDATA": "{box}/appdata"}),
]
CASES = [case(f"dry run: {n}", ["--dry-run"], s, e) for n, s, e in DRY]
CASES += [
    case("dry run: a link to nothing", ["--dry-run"], ready(more=dangling), systems=LINUX),
    case("dry run: full screen", ["--dry-run", "--fullscreen"], ready()),
    case("dry run: --build-if-needed builds nothing", ["--dry-run", "--build-if-needed"], lambda box: None),
    case("a wrong line", ["--dlss", "maybe"], compare=("rc", "out", "tree")),
    case("another wrong line", ["--move-data"], compare=("rc", "out", "tree")),
]

# ------------------------------------------------------------------------------------------------------- the sessions
CRASH = "\n".join(f"log [kz-crash] {x}" for x in ("begin", "module: KZ1HD+0x1234", "signature: KZ-1A2B-3C4D", "end"))
# the line comes between two looks of the launcher, which stops a game that says it quits
QUIT = "sleep 300\nlog [kz] quitting (Quit Game)\nexit 0"
CODES = [1, 2, 3, 70, 71, 72, 73, 74, 75, 76, 77, 78, 79, 130]
OWN = {75: "[kz] CPU check: This CPU is too old.  ", 76: "[kz] EBOOT check: built from 01\nlog [kz] EBOOT check: This "
       "build was made from another EBOOT.elf.", 77: "[kz] Vulkan check: <no driver> & none"}
ENDS = {
    "clean": "exit 0", "quit": QUIT, "crash": f"{CRASH}\nreport crash-20261123-101010.txt\nraise",
    "a hang": "log [kz-hang] begin\nreport hang-20261123-101011.txt\nexit 1",
    "a hang it came back from": f"log [kz-hang] begin\nreport hang-1.txt\nlog [kz] hang watch: frames again\n{QUIT}",
    "a lost GPU": "log [RSX vulkan] device lost in vkQueueSubmit\nexit 1",
    "the window closed": "log x window closed\nsleep 60000", "a long log": "\n".join(f"log line {i % 40 // 9} é" for i in
                                                                                    range(90)) + "\nexit 9",
}
if not WINE:
    ENDS.update({"killed": "kill TERM", "killed hard": "kill KILL", "aborted": "kill ABRT"})
else:
    ENDS.update({"a missing DLL": "exit 0xC0000135", "killed": "exit 0x40010004"})
# Python's sys.exit takes no code over 0x7fffffff: it ends with 0xffffffff, which is not the game's own (Wine shows the
# low byte of both)
BIG = {"crash", "a missing DLL"}
AFTER = ("rc", "out", "err", "tree")
# no answer: the end of the input on Windows, no way to ask on Linux
for name, plan in ENDS.items():
    CASES.append(case(f"a game that ends: {name}", [], ready(plan),
                      compare=AFTER[1:] if WINE and name in BIG else AFTER))
for c in CODES:
    CASES.append(case(f"exit code {c}", [], ready(f"exit {c}")))
for c, line in OWN.items():
    CASES.append(case(f"exit code {c} with its line", ["--build-if-needed"], ready(f"log {line}\nexit {c}")))


def earlier(line, more=lambda box, r: None):
    def f(box, r):
        put(f"{r}/work/play.log", "[kz] Project Vekta 9.8.6\n[kz] quitting (window closed)\n")
        put(f"{r}/work/logs/sessions.jsonl", journal(line))
        more(box, r)
    return f


UNFINISHED = {"start": "2026-11-23T10:00:00", "log": "play-20261123-100000.log", "version": "9.8.6"}


def saves(box, r):
    ini("[install]\nportable=0\n")(box, r)
    put(f"{r}/work/vfs/kz1hd_pc.ini", "old")
    put(f"{r}/work/vfs/gamedata/save/a", "1")
    put(f"{r}/work/vfs/kz1hd_keys.ini", "old keys")
    put(f"{box}/appdata/Project Vekta/kz1hd_keys.ini", "new keys")


CASES += [
    case("a session after one that ended", [], ready(QUIT, earlier(dict(UNFINISHED, end="x")))),
    case("a session after one that did not", [], ready(QUIT, earlier(UNFINISHED))),
    case("a version from the manifest", [], ready(QUIT, lambda box, r: put(f"{r}/manifest.json", '{"version": "9.9"}'))),
    case("an earlier version's saves", [], ready(QUIT, saves), {"APPDATA": "{box}/appdata"}, systems=LINUX),
    case("a saves folder that is a file", [], ready(QUIT, lambda box, r: (saves(box, r), put(f"{box}/file", ""))),
         {"APPDATA": "{box}/file"}, systems=LINUX),
    case("no driver", [], ready(QUIT), {"KZ_VULKAN_CHECK": "1"}, systems=LINUX),
    case("a game folder in another place", [], lambda box: game(box, QUIT, "é ü"), {"KZ_WORK": "{box}/é ü/work"}),
]

# -------------------------------------------------------------------------------------------- the saves and the folders
MOVE = {
    "appdata": saves, "none": lambda box, r: None, "clash": lambda box, r: put(f"{box}/appdata/Project Vekta/gamedata/x"),
    "damaged": ini("a line\n[install]\nx = 1\n"), "other settings": ini("; note\n[update]\ncheck=1\n[install]\nportable=1\n"),
}
for name, more in MOVE.items():
    for to in ("appdata", "portable"):
        def both(box, r, more=more):
            put(f"{r}/work/vfs/kz1hd_pc.ini", "old")
            put(f"{r}/work/vfs/gamedata/a", "1")
            if name == "clash":
                ini("[install]\nportable=1\n")(box, r)
            more(box, r)
        # Wine sets its own APPDATA, one for all cases: there the unit tests move files
        CASES.append(case(f"--move-data {to}: {name}", ["--move-data", to], ready(more=both),
                          {"APPDATA": "{box}/appdata"}, systems=LINUX))
CASES += [
    case("--move-data with no APPDATA", ["--move-data", "appdata"], ready(more=ini("[install]\nportable=1\n")),
         {"APPDATA": ""}, systems=LINUX),
    case("--open-data", ["--open-data"], ready(), systems=LINUX),
    case("--open-data that cannot be made", ["--open-data"], lambda box: put(f"{box}/file"), {"KZ_VFS": "{box}/file/x"}),
]


# ------------------------------------------------------------------------------------------------- the dialog programs
def dialogs(box, answers=(), tools=("zenity",)):
    """Stand-ins that write down their options; each question takes the next answer: its exit code, a space, its
    text."""
    put(f"{box}/bin/answers", "".join(a + "\n" for a in answers))
    for t in tools:
        put(f"{box}/bin/{t}", f"""#!/bin/sh
printf '%s' "{t}" >> "{box}/asked.txt"; for a in "$@"; do printf ' [%s]' "$a" >> "{box}/asked.txt"; done
echo >> "{box}/asked.txt"
case "$*" in *--pulsate*) cat >> "{box}/pulse.txt"; exit 0;; *--progress*) cat >> "{box}/bar.txt"; exit 0;; *--error*|*--info*|*--msgbox*) exit 0;; esac
read -r rc text < "{box}/bin/answers"; sed -i 1d "{box}/bin/answers"
printf '%s\\n' "$text"; exit "${{rc:-1}}"
""", 0o755)
    put(f"{box}/bin/xdg-open", f'#!/bin/sh\necho "xdg-open $*" >> "{box}/opened.txt"\n', 0o755)


def screen(name, args, setup, answers=(), tools=("zenity",), env=None, **kw):
    def both(box):
        dialogs(box, answers, tools)
        setup(box)
    return case(f"dialogs: {name}", args, both, dict(SCREEN, **(env or {})), systems=LINUX, norm=later, **kw)


# a support package holds what the PC says about itself: only its name is compared here (case_support has the rest)
ZIP = ("home/project-vekta-support-*.zip", "out/project-vekta-support-*.zip")
crashed = ready(f"{CRASH}\nraise")
CASES += [
    screen("a crash, no package", [], crashed, ["1"]),
    screen("a crash, a package, no form", [], crashed, ["0", "1"], ignore=ZIP),
    screen("a crash, a package, the form", [], crashed, ["0", "0"], ignore=ZIP),
    screen("a crash, kdialog", [], crashed, ["0", "0"], ("kdialog",), ignore=ZIP),
    screen("a crash, only a notification", [], crashed, [], ("notify-send",)),
    screen("a message with signs", ["--build-if-needed"], ready(f"log {OWN[77]}\nexit 77")),
    screen("--open-data", ["--open-data"], ready()),
    screen("--support-package", ["--support-package", "--out", "{box}/out"], ready(more=earlier(dict(
        UNFINISHED, end="x", exit=-11, exit_text="-11", meaning="signal 11, SIGSEGV: segmentation fault", kind="crash",
        seconds=72, signature="KZ-1A2B-3C4D"))), ["0"], ignore=ZIP),
    screen("--support-package with nothing to pack", ["--support-package"], lambda box: os.mkdir(f"{box}/root")),
    screen("--support-package that cannot be written", ["--support-package", "--out", "{box}/bin/xdg-open/x"],
           ready(more=earlier(UNFINISHED))),
    screen("a session that never ended", [], ready(QUIT, earlier(UNFINISHED)), ["1"]),
    case("--support-package with no way to ask", ["--support-package", "--out", "{box}/out"],
         ready(more=earlier(UNFINISHED)), systems=LINUX, ignore=ZIP),
    # Windows asks on the console it has
    case("a crash, typed no", [], crashed, systems=WINDOWS, stdin="no\n", compare=AFTER[1:]),
    case("--support-package with nothing to pack", ["--support-package"], lambda box: os.mkdir(f"{box}/root")),
]

# ------------------------------------------------------------------------------------------------ a made-up first run
FIRSTRUN = r"""
import os, sys
with open(r"@REAL@", encoding="utf-8") as f:   # its tables and functions are the real ones
    exec(compile(f.read().split("\nif __name__ ==")[0], "firstrun.py", "exec"))
if __name__ == "__main__":
    a = sys.argv[1:]
    root = a[a.index("--root") + 1]
    after = lambda n: a[a.index(n) + 1] if n in a else os.devnull
    with open(os.path.join(root, "firstrun.txt"), "a", encoding="utf-8") as f:
        f.write(" ".join(a) + f" | {os.environ.get('KZ_LINUX_TOOLCHAIN')} {os.getcwd()}\n")
    with open(os.path.join(root, "plan.txt"), encoding="utf-8") as f:
        plan = f.read().splitlines()
    rc = 0
    with open(after("--status-file"), "w", encoding="utf-8") as status:
        for ln in plan:
            word, _, rest = ln.partition(" ")
            if word == "exit":
                rc = int(rest)
            elif word == "built":   # the build is there from now on
                os.rename(os.path.join(root, "work.new"), os.path.join(root, "work", "vfs"))
            elif word == "wait":
                t = time.monotonic()
                while not os.path.exists(after("--stop-file")) and time.monotonic() - t < 20:
                    time.sleep(0.05)
            else:
                try:
                    print(ln, flush=True)
                except OSError:   # a new console under Wine with no display
                    sys.stdout = open(os.devnull, "w")
                if word in ("RESULT", "REASON"):
                    print(ln, file=status)
    sys.exit(rc)
"""


def first(plan, more=lambda box, r: None, setup=lambda box: os.makedirs(f"{box}/root")):
    """The Python side runs a copy of the tools with the made-up firstrun.py in it; the Rust one is told of it."""
    def both(box):
        for d, _, files in os.walk(f"{REPO}/tools"):
            rel = os.path.relpath(d, REPO)
            if rel in ("tools", "tools/release"):
                for f in files:
                    if f.endswith((".py", ".json")):
                        put(f"{box}/py/{rel}/{f}", open(f"{d}/{f}", "rb").read())
        put(f"{box}/py/port/kz1hd/kz_exit.h", open(f"{REPO}/port/kz1hd/kz_exit.h", "rb").read())
        real = f"{REPO}/tools/release/firstrun.py"
        put(f"{box}/py/tools/release/firstrun.py", FIRSTRUN.replace("@REAL@", "Z:" + real if WINE else real))
        setup(box)
        put(f"{box}/root/plan.txt", plan)
        more(box, f"{box}/root")
    return both


FAKE = {"VEKTA_FIRSTRUN": "{python}|{box}/py/tools/release/firstrun.py"}
MINE = ["{python}", "{box}/py/tools/release/launch.py"]


def run1(name, args, setup, env=None, **kw):
    return case(f"first run: {name}", args, setup, dict(FAKE, **(env or {})), py=MINE, **kw)


GOOD = """LOG /x/firstrun.log
checking...
PROGRESS step=0/8 name=rpcs3 done=1 total=2 elapsed=3 pct=0.0 file=EBOOT.BIN
PROGRESS step=1/8 name=copy done=1 total=2 elapsed=3 pct=0.05 file=the game from the disc é
PROGRESS step=1/8 name=check done=1 total=1 elapsed=4 pct=2.5
PROGRESS step=2/8 name=new-step pct=62.55
PROGRESS step=8/8 name=compile done=10 total=10 elapsed=900 pct=100.0
RESULT ok=1 step=- elapsed=901
"""


WINDOW = GOOD.replace("0.05", "2.0")   # a window's bar takes whole numbers


def bad(step, *reasons, rc=1):
    return "PROGRESS step=1/8 name=check pct=0.0\n" + "".join(f"REASON {r}\n" for r in reasons) + \
        f"RESULT ok=0 step={step} elapsed=2\nexit {rc}\n"


FAILS = {
    "a missing file": bad("check", "MISSING  EBOOT.elf (required):  nothing at x", "MISSING PARAM.SFO"),
    "another edition": bad("check", "DIFFERENT EBOOT.elf: SHA-256 1234..."),
    "a compile": bad("compile", 'the step "Compiling" failed (exit 1): error', "b", "c", "d"),
    "no reason": bad("compile"), "no RESULT": "exit 1", "ok, but exit 1": "RESULT ok=1 step=-\nexit 1",
    "stopped": bad("cancelled", rc=130), "usage": "exit 2", "an old CPU": bad("precheck", "FAIL CPU: too old"),
}
saved = lambda box, r: put(f"{r}/work/paths.env", "")  # noqa: E731
LIST = ["--prepare", "--game", "{box}/g", "--eboot", "{box}/e", "--psarc", "{box}/p", "--rpcs3", "{box}/r", "--jobs", "3",
        "--dlss", "accept"]
CASES += [
    run1("--prepare", ["--prepare"], first(GOOD)),
    run1("--prepare again", ["--prepare"], first(GOOD, saved)),
    run1("--prepare --game", ["--prepare", "--game", "{box}/g", "--rap", "{box}/x.rap"], first(GOOD)),
    run1("--prepare with every file", LIST, first(GOOD)),
    run1("--prepare --disc", ["--prepare", "--disc", "{box}/d", "--rap", "{box}/x"], first(GOOD)),
    run1("--prepare --game with KZ_EBOOT", ["--prepare", "--game", "{box}/g"], first(GOOD), {"KZ_EBOOT": "/e"}),
    run1("--prepare in the Linux folder", ["--prepare"],
         first(GOOD, lambda box, r: os.makedirs(f"{r}/work/toolchain-cache/zig"))),
    # Python's own timer keeps it alive until the limit even when the run ended before: a short one here
    run1("--prepare --timeout that is not reached", ["--prepare", "--timeout", "2"], first(GOOD)),
    run1("--prepare --timeout", ["--prepare", "--timeout", "0.5"], first("wait\n" + bad("compile", "x", rc=130))),
    run1("--repair of no install", ["--repair"], first(GOOD)),
]
CASES += [run1(f"--prepare: {n}", ["--prepare"], first(p, saved)) for n, p in FAILS.items()]
CASES += [run1(f"--build-if-needed: {n}", ["--build-if-needed"], first(p, saved)) for n, p in FAILS.items()]


def built(box):
    game(box, QUIT)
    os.rename(f"{box}/root/work/vfs", f"{box}/root/work.new")


def install(damage=lambda r: None):
    def more(box, r):
        files = {"bin/vekta": b"this program", "zconf.h": b"z", **{f"f{i}": b"x" for i in range(8)}}
        for n, b in files.items():
            put(f"{r}/{n}", b)
        put(f"{r}/manifest.json", json.dumps({"version": "9.8.7", "files": [
            {"path": n, "size": len(b), "sha256": hashlib.sha256(b).hexdigest()} for n, b in files.items()]}))
        os.rename(f"{r}/zconf.h", f"{r}/zconf.h.included")
        damage(r)
    return more


def stamp(**kw):
    """An install whose patch set is "new", with its paths saved, and the stamp of the build that is there."""
    def more(box, r):
        saved(box, r)
        put(f"{r}/work/ps3recomp-patched/.patchset", "new\n")
        if kw:
            put(f"{r}/work/build-stamp.json", json.dumps({k: v for k, v in kw.items() if k != "choice"}))
        if "choice" in kw:
            put(f"{r}/work/dlss-choice", kw["choice"] + "\n")
    return more


NOW = {"version": "9.8.7", "patchset": "new", "dlss": False}
STAMPS = {"none": {}, "the same": NOW, "another version": dict(NOW, version="9.8.6"), "no version": {"patchset": "new"},
          "another patch set": dict(NOW, patchset="old"), "DLSS accepted": dict(NOW, choice="accept"),
          "DLSS declined": dict(NOW, dlss=True, choice="decline"), "the same DLSS": dict(NOW, dlss=True, choice="accept"),
          "a choice that is none": dict(NOW, choice="maybe")}
EBOOT76 = ready(f"log {OWN[76]}\nexit 76")
CASES += [run1(f"a stale build: {n}", ["--build-if-needed"], first(GOOD, stamp(**k), ready(QUIT)))
          for n, k in STAMPS.items()]
CASES += [
    run1("builds, then plays", ["--build-if-needed"], first(GOOD + "built\n", saved, built)),
    run1("builds, and nothing is there", ["--build-if-needed"], first(GOOD, saved)),
    run1("a stale build that fails", ["--build-if-needed"], first(FAILS["a compile"], stamp(), ready(QUIT))),
    run1("--repair", ["--repair"], first(GOOD, install()), stdin="y\n"),
    run1("--repair, no", ["--repair"], first(GOOD, install()), stdin="n\n"),
    run1("--repair that fails", ["--repair"], first(FAILS["a missing file"], install()), stdin="yes\n"),
    run1("--repair of a changed file", ["--repair"], first(GOOD, install(lambda r: put(f"{r}/f1", "y")))),
    run1("--repair of a damaged install", ["--repair"], first(GOOD, install(lambda r: [
        os.unlink(f"{r}/{n}") for n in ("bin/vekta", "zconf.h.included", "f1", "f2", "f3", "f4")]))),
    run1("another EBOOT", ["--build-if-needed"], first(GOOD, saved, EBOOT76), stdin="y\n"),
]


def dialog(name, args, setup, answers=(), tools=("zenity",), env=None, **kw):
    def both(box):
        dialogs(box, answers, tools)
        setup(box)
    kw.setdefault("ignore", (*ZIP, "*/terminal-done.started"))
    return run1(f"dialogs: {name}", args, both, dict(SCREEN, **(env or {})), systems=LINUX, norm=later, **kw)


WRAP = '#!/bin/sh\n[ "$1" = -- ] && shift\n"$@" < /dev/null > /dev/null 2>&1 &\n'


def terminal(rc):
    """gnome-terminal: it returns at once, and the questions go on without it."""
    def more(box, r):
        put(f"{box}/bin/gnome-terminal", WRAP, 0o755)
        put(f"{r}/scripts/run.sh", f'echo "questions $*" > "{r}/questions.txt"\nsleep 0.5\nexit {rc}\n')
    return more


CASES += [
    dialog("a build in a window", ["--build-if-needed"], first(WINDOW + "built\n", saved, built)),
    dialog("a build in a window that fails", ["--build-if-needed"], first(FAILS["a compile"], saved), ["1"]),
    dialog("a stale build", ["--build-if-needed"], first(WINDOW, stamp(), ready(QUIT))),
    dialog("a stale build that fails", ["--build-if-needed"], first(FAILS["no reason"], stamp(), ready(QUIT))),
    dialog("Quit at the question", ["--build-if-needed"], first(GOOD), ["1"]),
    dialog("a dialog program that fails", ["--build-if-needed"], first(WINDOW, terminal(130)), ["9"]),
    dialog("--repair", ["--repair"], first(GOOD, install()), ["0"]),
    dialog("another EBOOT, rebuilt", ["--build-if-needed"], first(WINDOW, saved, EBOOT76), ["0"]),
    dialog("another EBOOT, not rebuilt", ["--build-if-needed"], first(GOOD, saved, EBOOT76), ["1"]),
]


def whole(*answers, plan=WINDOW + "built\n", **env):
    """The one question answered with the copy an RPCS3 in the home folder has, then what the window asks next."""
    def more(box, r):
        rpcs3(f"{box}/home", ".config/rpcs3")
        installed(f"{box}/home", ".config/rpcs3/dev_hdd0/game/NPUA80856")
    return dict(args=["--build-if-needed", "--jobs", "2"], setup=first(plan, more, built), answers=["0 0", *answers],
                env=dict({"XDG_DATA_HOME": "{box}/data"}, **env))


CASES += [
    dialog("the question, a build, a menu entry", **whole("1", "0", "0")),
    dialog("the question, DLSS, a build, no menu entry", **whole("0", "0", "1")),
    dialog("the question, a build in Game Mode", **whole("1", "0", XDG_CURRENT_DESKTOP="gamescope")),
    dialog("the question, a menu entry that cannot be written", **whole("1", "0", "0", XDG_DATA_HOME="{box}/asked.txt")),
    dialog("the question, a build that fails, a package", **whole("1", "0", "0", "1", plan=FAILS["a missing file"])),
    dialog("the question, a build that is stopped", **whole("1", "0", plan=FAILS["stopped"])),
]
# with no dialog program the questions go to a new terminal: only this folder's programs are found there
ONLY = {"PATH": "{box}/bin"}


def only(more):
    def f(box, r):
        more(box, r)
        for t in ("sh", "sleep", "mv", "cat", "sed", "rm"):
            os.symlink(shutil.which(t), f"{box}/bin/{t}")
    return f


CASES += [
    dialog(f"a new terminal, exit {rc}", ["--build-if-needed"], first(GOOD, only(terminal(rc))), [], (), ONLY)
    for rc in (0, 130)
]
CASES += [
    dialog("no terminal either", ["--build-if-needed"], first(bad("rpcs3", "x"), only(lambda box, r: None)), [], (), ONLY),
]

# the real firstrun of each side, stopped by its first check (its own files are case_firstrun's)
for name, args in {"a copy that is none": ["--copy", "{box}/nothing"], "files that are not there": [
        "--game", "{box}/g", "--eboot", "{box}/e", "--psarc", "{box}/p"]}.items():
    for door in ("--prepare", "--build-if-needed"):
        # Python's firstrun runs the tools of the folder it is given
        CASES.append(case(f"the real first run, {door}: {name}", [door, *args], lambda box: (put(
            f"{box}/root/VERSION", "9.8.7\n"), os.symlink(f"{REPO}/tools", f"{box}/root/tools")), systems=LINUX, compare=("rc", "err") if door != "--prepare" else ("rc", "out")))

# ------------------------------------------------------------------------------------------------------- in a terminal
DRIVER = r"""
import os, pty, sys
answers = os.environ.pop("TTY_ANSWERS", "").split("|")
pid, fd = pty.fork()
if pid == 0:
    os.execvp(sys.argv[1], sys.argv[1:])
out = b""
at = 0
while True:
    try:
        b = os.read(fd, 65536)
    except OSError:
        break
    if not b:
        break
    out += b
    if answers and any(q in out[at:] for q in (b"[y/N] ", b"(Enter skips): ")):
        at = len(out)
        os.write(fd, answers.pop(0).encode() + b"\n")
sys.stdout.buffer.write(out.replace(b"\r\n", b"\n"))
sys.stdout.flush()
sys.exit(os.waitstatus_to_exitcode(os.waitpid(pid, 0)[1]) & 255)
"""


def tty(name, args, setup, answers="", env=None, fake=False, **kw):
    def both(box):
        put(f"{box}/driver.py", DRIVER)
        dialogs(box)
        setup(box)
    script = ("{box}/py/" if fake else "{repo}/") + S
    env = dict(BASE, **(FAKE if fake else {}), TTY_ANSWERS=answers, VEKTA_TTY_DRIVER="{box}/driver.py", **(env or {}))
    return Case(f"terminal: {name}", "x-launch", "", ROOT + args, both, env, norm=later, systems=LINUX,
                ignore=("driver.py", "py", "py/*", *ZIP), py=["{python}", "{box}/driver.py", "{python}", script], **kw)


CASES += [
    tty("a quit", [], ready(QUIT)),
    tty("a crash, a package with a note, the form", [], crashed, "y|I was in the menu|yes"),
    tty("a crash, a package, no form", [], crashed, "Y||"),
    tty("a crash, no", [], crashed, "nope"),
    tty("the form in a browser", ["--support-package"], ready(more=earlier(UNFINISHED)), "a note|y", SCREEN),
    tty("a session that never ended", [], ready(QUIT, earlier(UNFINISHED)), "n"),
    tty("the exe's own message", [], ready(f"log {OWN[75]}\nexit 75")),
    tty("a stale build", ["--build-if-needed"], first(GOOD, stamp(), ready(QUIT)), fake=True),
    tty("a build with --bar", ["--build-if-needed", "--copy", "{box}/c", "--jobs", "2"], first(GOOD + "built\n", setup=built),
        fake=True),
    tty("the questions", ["--build-if-needed"], first(GOOD, terminal(0)), fake=True),
    tty("the questions, stopped", ["--build-if-needed"], first(GOOD, terminal(130)), fake=True),
    tty("the questions with no script", ["--build-if-needed"], first(bad("check", "x")), fake=True),
    tty("no RPCS3, then the questions", ["--build-if-needed", "--rpcs3"], first(
        bad("rpcs3", "your RPCS3 cannot be used: That folder is not an RPCS3 folder (no rpcs3.exe, vfs.yml or games.yml)."),
        terminal(3)), fake=True),
    tty("a build that fails", ["--build-if-needed"], first(FAILS["a compile"], saved), "n", fake=True),
    tty("--repair", ["--repair"], first(GOOD, install()), "y", fake=True),
]

# -------------------------------------------------------------------------------------------------- function by function
CALLS = r"""
import json, os, sys
repo = sys.argv[1]
sys.path[:0] = [repo + "/tools/release", repo + "/tools"]
import launch as L
class A:
    def __init__(self, d):
        self.__dict__.update(d)
seen = [0, b""]
def call(n, *a):
    if n == "exit":
        return sorted([k, *v] for k, v in L.EXIT.items())
    if n in ("firstrun_args", "nothing_given"):
        return getattr(L, n)(a[0], A(a[1]), a[2])
    if n == "progress":
        f = L.progress_fields(a[0])
        labels = {s.name: s.label for s in L.support and __import__("firstrun").STEPS}
        labels.update(copy="Getting your game ready", rpcs3="Making the decrypted copies with your RPCS3",
                      disc="Installing the game from your disc with the official RPCS3")
        return [float(f.get("pct", 0)), labels.get(f.get("name"), f.get("name", "")) +
                (f" ({f['file']})" if f.get("file") else "")]
    if n == "closed_since":
        return [L.closed_since(a[0], seen), seen[0]]
    if n == "append":
        open(a[0], "ab").write(a[1].encode())
        return None
    if n == "write":
        open(a[0], "wb").write(a[1].encode())
        return False
    return getattr(L, n)(*a)
for c in json.load(sys.stdin):
    print(json.dumps(call(*c)))
"""


def calls(name, what, setup=lambda box: None, **kw):
    return Case(f"calls: {name}", "x-launch", "", [], setup, dict(BASE, VEKTA_TTY_DRIVER=""), json.dumps(what),
                kw.pop("norm", norm), py=["{python}", "-c", CALLS, "{repo}"], **kw)


def helps():
    sys.path[:0] = [f"{REPO}/tools/release", f"{REPO}/tools"]
    import rpcs3_disc
    import rpcs3_import
    return {f"{m.__name__}.{k}": v for m in (rpcs3_disc, rpcs3_import) for k, v in m.HELP.items()}


GIVEN = [{}, {"game": "/g"}, {"game": "/g", "rap": "/r"}, {"game": "/g", "rpcs3": ""}, {"game": "/g", "rpcs3": "/x"},
         {"game": "/g", "eboot": "/e", "psarc": "/p"}, {"copy": "c d", "rap": "r"}, {"copy": "/c", "game": "/g"},
         {"disc": "/d", "rpcs3": ""}, {"disc": "/d", "copy": "/c"}, {"rpcs3": ""}, {"rpcs3": "x/../y"}, {"jobs": 4},
         {"jobs": 0, "dlss": "decline"}, {"rap": "/r"}, {"game": "", "copy": "", "rpcs3": None}, {"psarc": "p"}]
ENVS = [{}, {"KZ_GAME": "/g"}, {"KZ_EBOOT": "/e"}, {"KZ_PSARC": ""}]
STEPS = ["check", "rpcs3", "disc", "copy", "precheck", "patch", "lift", "compile", "data", "cancelled", "", "-"]


def ends(box):
    put(f"{box}/none.log", "")
    put(f"{box}/crlf.log", "a  \r\n\r\n b\rc\x0cd\u2028e\n")
    put(f"{box}/long.log", "\n".join(f"{i} " + "é" * 300 for i in range(30)))
    put(f"{box}/bytes.log", b"\xff\xfe\n[kz] CPU check:   old \xc3\xa9 \n[kz] CPU check: 2\n")
    put(f"{box}/eboot.log", "[kz] EBOOT check: built from\nx [kz] EBOOT check: This build x\n[kz] EBOOT check: This build y")
    put(f"{box}/status.txt", "LOG x\r\nREASON a b \r\nRESULT ok=0 step=a\r\nREASON c\r\nRESULT ok=1\r\n")


LOGS = ["no.log", "none.log", "crlf.log", "long.log", "bytes.log", "eboot.log"]
REC = {"exit_text": "0xC0000005", "meaning": "access violation", "kind": "crash", "seconds": 3, "signature": "KZ-1"}


def summary_log(box):
    r = game(box)
    put(f"{r}/work/play.log", "[kz] Project Vekta 9.8.7\n[kz-sys] os: Test OS 1\n[kz-sys] gpu: A&B <GPU> é\n"
        "[RSX vulkan] driver: 1.2 /home/x\n[kz-crash] signature: KZ-1A2B-3C4D\n")
    put(f"{r}/work/logs/sessions.jsonl", journal(dict(UNFINISHED, end="x", exit=3, kind="failed")))
    os.makedirs(f"{box}/pc/Desktop")


CASES += [
    calls("the exit codes", [["exit"]]),
    calls("what was given", [[f, "root", g, e] for f in ("firstrun_args", "nothing_given") for g in GIVEN for e in ENVS]),
    calls("what was given, with saved paths", [[f, "root", g, {}] for f in ("firstrun_args", "nothing_given")
                                               for g in GIVEN], lambda box: put(f"{box}/root/work/paths.env")),
    calls("why it failed", [["classify", s, r, rc, t] for s in STEPS for rc, t in ((1, False), (2, False), (130, False),
                                                                                (0, True))
                            for r in [[], ["a", "x DIFFERENT"], ["FAIL CPU: x"]]]
          + [["classify", s, ["x", "a: " + h], 1, False] for s in STEPS for h in helps().values()]),
    calls("progress", [["progress", "PROGRESS " + x] for x in (
        "", "pct=1", "name=copy pct=1.5 file= a  b ", "name=disc file=", "name=rpcs3 pct=3 file=x=y name=z",
        "name=compile name=lift pct=7", *(f"name={s}" for s in (
            "check", "venv", "patch", "lift", "vfs", "dlss", "compile", "data", "stamp", "precheck", "toolchain")))]),
    calls("the ends", [[f, p] for f in ("log_tail", "window_closed", "status_reasons") for p in [*LOGS, "status.txt"]]
          + [["exit_code_text", rc, p] for rc in (0, 1, 75, 76, 77, 78) for p in LOGS]
          + [["early_exit_text", rc, p] for rc in (0, 1) for p in LOGS]
          + [["unexpected_text", dict(REC, **k), "x"] for k in ({}, {"kind": "gpu-lost"}, {"signature": ""})], ends),
    calls("a growing log", [x for t in ("[rsx] frame\n" * 99, "window clo", "sed", "x", "\n[kz] quitt", "ing (")
                            for x in (["append", "a.log", t], ["closed_since", "a.log"], ["closed_since", "a.log"])]
          + [["write", "a.log", "window disabled"], ["closed_since", "a.log"], ["closed_since", "no.log"]]),
    calls("the bug form", [["issue_url", "root", e] for e in ({}, {"KZ_STARTED_BY": "setup"}, {"QUIVER": "1"})]
          + [["issue_url", "none", {}]] + [["install_kind", "root", {"KZ_STARTED_BY": k}] for k in (
              "setup", "recomplauncher", "quiver", "source", "zip", "")]
          + [["desktop", {"USERPROFILE": h}] for h in ("pc", "root", "")], summary_log, norm=lambda t: norm(re.sub(
              r"system=(Linux|Windows)[^&]*", "system=<PC>", t))),
]
if __name__ == "__main__":
    raise SystemExit("run parity.py launch")
