"""firstrun against tools/release/firstrun.py: the plan, the saved paths, the menu entry, and whole runs in a small tree
whose tools are stand-ins (VEKTA_TEST_TREE_TOOLS, a door of the debug build, makes the Rust program run them too: no
made-up file passes the real check). A run with "real steps" has only the check as a stand-in and kzbuild as it is on each
side, with the stand-in lifters, CMake and Ninja of case_kzbuild.py. Every file of work/ is compared: the markers with
their fingerprints, the stamp, paths.env, the log, the status file and the install record."""
import json
import os
import re
import shutil
import subprocess
import sys

import case_intake
import case_kzbuild
from case_kzbuild import PATH, put, sfo
from parity import REPO, WINE, Case, norm_times

ON_WINE = "--wine" in sys.argv
S = "tools/release/firstrun.py"
LINUX = ("linux",)
OLD = 1700000000   # the files' date: a fingerprint holds it
TREE = {"PATH": PATH, "KZ_PY": "{python}", "VEKTA_TEST_TREE_TOOLS": "kzbuild,check-game-files,fetch-toolchain",
        "KZ_STARTED_BY": "zip"}
RUN = ["--root", "{box}/root", "--game", "{box}/my files/game", "--eboot", "{box}/my files/EBOOT.elf",
       "--psarc", "{box}/my files/data_ps3.psarc", "--jobs", "3"]


def norm(t):
    t = re.sub(r"\S*python(3[.\d]*)?(\.exe)? \S*[/\\]root[/\\]tools[/\\](release[/\\])?([a-z_-]+)\.py",
               lambda m: "<tool> " + m[4].replace("_", "-"), t)
    t = re.sub(r"\S*vekta(\.exe)? (kzbuild|check-game-files|fetch-toolchain)\b", r"<tool> \2", t)
    t = re.sub(r'(elapsed=|after |done in |"seconds": |"secs":)[\d.]+', r"\1N", t)
    t = re.sub(r'"run":"[0-9a-f]{8}"', '"run":"N"', t)
    return norm_times(t)


# A stand-in for tools/kzbuild.py: what it was given goes to work/calls, then it makes each step's outputs. FAIL_STEP:
# the step that breaks; STOP_STEP: the step the player stops in, by STOP_BY (the stop file or Ctrl+C).
KZBUILD = r"""import json, os, signal, sys, time
cmd, w = sys.argv[1], os.environ["KZ_WORK"]
out = lambda *p: os.path.join(w, *p)
def write(text, *p):
    os.makedirs(os.path.dirname(out(*p)), exist_ok=True)
    open(out(*p), "w").write(text)
keys = ("KZ_GAME", "KZ_EBOOT", "KZ_PSARC", "KZ_WORK", "KZ_DLSS_SDK", "KZ_JOBS", "PYTHONUNBUFFERED", "KZ_PY")
nice = os.nice(0) if hasattr(os, "nice") else ""
open(out("calls"), "a").write(json.dumps([sys.argv[1:], os.getcwd(), nice, {k: os.environ.get(k) for k in keys}]) + "\n")
if os.environ.get("STOP_STEP") == cmd:
    print("before the stop", flush=True)
    time.sleep(0.5)
    if os.environ["STOP_BY"] == "ctrl-c":
        os.kill(os.getppid(), signal.SIGINT)
    else:
        open(os.environ["STOP_BY"], "w").close()
    time.sleep(60)
if os.environ.get("FAIL_STEP") == cmd:
    print(os.environ.get("FAIL_TEXT", "error: " + cmd + " broke\nand a line after it").replace("|", "\n"))
    sys.stderr.write("on stderr\n")
    sys.exit(int(os.environ.get("FAIL_RC", "3")))
if cmd == "lift":
    write("id\n", "lift", "gen", "eboot_id.h")
    write("ppu\n", "lift", "gen", "ppu_recomp_000.cpp")
    write("a log\n", "lift", "gen", "lift.log")
    write("spu\n", "lift", "spu", "spu_workloads.c")
if cmd == "patch":
    write("set\n", "ps3recomp-patched", ".patchset")
    write("patched\n", "ps3recomp-patched", "libs", "a", "a.c")
if cmd == "vfs":
    write("elf", "vfs", "PS3_GAME", "USRDIR", "EBOOT.elf")
if cmd == "build":
    sys.stdout.write("a bar\rthat redraws\r\n[1/2] cc \u00e9\n[x/2] no\n\n")
    sys.stdout.buffer.write(b"bad \xff byte\n[2/2] link KZ1HD")
if cmd == "data" and os.environ.get("MAKE_ARCHIVE"):
    open(os.environ["KZ_PSARC"], "w").write("PSAR")
    os.utime(os.environ["KZ_PSARC"], (1700000000, 1700000000))
"""
CHECK = r"""import os, sys
open(os.path.join(os.environ["KZ_WORK"], "calls"), "a").write("check %s\n" % sys.argv[1:])
if os.environ.get("FAIL_STEP") == "check":
    print(os.environ["FAIL_TEXT"].replace("|", "\n"))
    sys.exit(1)
print("ok       EBOOT.elf")
"""
FETCH = r"""import os, sys
print("fetch-toolchain", sys.argv[1:], os.environ.get("KZ_DLSS_SDK"))
if "--license-only" in sys.argv:
    print("dlss-sdk /the licence.txt")
"""
PIP = '#!/bin/sh\necho "pip $*" >> "$KZ_WORK/calls"\n[ "$FAIL_STEP" != pip ] || { echo "ERROR: no network"; exit 1; }\n'


def tree(box):
    root = f"{box}/root"
    for rel in ("port/patches/series", "port/patches/0001-a.patch", "re/function_seeds.txt", "re/eu/map.tsv",
                "third_party/ps3recomp/requirements.txt", "tools/extract_spu_modules.py", "tools/psarc_ls.py",
                "tools/edition_map.py", "port/kz1hd/native/a.c", "port/kz1hd/native/deeper/b.c",
                "port/kz1hd/native-2.txt", "tools/release/toolchain.json"):
        put(f"{root}/{rel}", rel + "\n")
    put(f"{root}/third_party/ps3recomp.pin", "4e8f3ca\n")
    put(f"{root}/VERSION", "0.9.1\n")
    put(f"{root}/tools/kzbuild.py", KZBUILD)
    put(f"{root}/tools/check-game-files.py", CHECK)
    put(f"{root}/tools/release/fetch_toolchain.py", FETCH)
    put(f"{root}/work/venv/bin/python", "#!/bin/sh\n", 0o755)
    put(f"{root}/work/venv/bin/pip", PIP, 0o755)
    game = f"{box}/my files"
    put(f"{game}/game/PARAM.SFO", sfo("NPEA00418"))
    put(f"{game}/EBOOT.elf", "elf")
    put(f"{game}/data_ps3.psarc", "psarc")
    dated(game)


def dated(*tops):
    for top in tops:
        for d, _, files in os.walk(top):
            for f in files:
                os.utime(os.path.join(d, f), (OLD, OLD))


def also(*setups):
    return lambda box: [s(box) for s in setups]


def native(path):
    return "Z:" + path.replace("/", "\\") if ON_WINE else path


PYTHON = native(os.environ.get("WIN_PYTHON", "/home/user/winpy/python.exe")) if ON_WINE else sys.executable


def fill(box, items):
    return [str(i).replace("{box}", native(box)).replace("{python}", PYTHON).replace("{repo}", native(REPO)) for i in items]


def ran(who, *args, env=None):
    """This tree after a first run by the Python tool or by the Rust one."""
    def setup(box):
        tree(box)
        vekta = os.environ.get("VEKTA_BIN") or os.path.join(REPO, "toolkit", "target", "debug", "vekta")
        argv = [PYTHON, native(os.path.join(REPO, S))] if who == "python" else [native(vekta), "firstrun"]
        e = dict(TREE, **(env or {}))
        e = {"HOME": f"{box}/home", "VEKTA_ROOT": REPO, "PYTHONDONTWRITEBYTECODE": "1", "LANG": "C.UTF-8", "TZ": "UTC-3",
             **dict(zip(e, fill(box, e.values())))}
        if ON_WINE:   # as in parity.run_one
            argv = [WINE, *argv]
            e.update(HOME=os.path.expanduser("~"), USERPROFILE=native(f"{box}/home"), WINEDEBUG="-all", PYTHONUTF8="1",
                     WINEDLLOVERRIDES="winemenubuilder.exe=d", VEKTA_ROOT=native(REPO), TEMP=native("/tmp"),
                     TMP=native("/tmp"), WINEPREFIX=os.environ.get("WINEPREFIX", "/home/user/wine64"))
        r = subprocess.run(argv + fill(box, args or RUN), env=e, cwd=box, capture_output=True, text=True)
        assert r.returncode == 0, f"the first run by {who}: {r.stdout[-600:]} {r.stderr[-600:]}"
        for f in ("calls", "install-record.jsonl"):
            os.remove(f"{box}/root/work/{f}")
        shutil.rmtree(f"{box}/root/work/logs")
    return setup


def skips(*names):
    """norm, and the log says that exactly these steps were done earlier."""
    def check(t):
        if t.startswith("# started "):
            got = re.findall(r"^## step \d/9 (\w+): done earlier, skipped$", t, re.M)
            assert got == list(names), f"skipped {got}, not {list(names)}"
        return norm(t)
    return check


ALL = ("venv", "patch", "lift", "vfs")


def edited(base, changes):
    def setup(box):
        base(box)
        for rel, text in changes.items():
            p = f"{box}/{rel}"
            if text is None:
                shutil.rmtree(p) if os.path.isdir(p) and not os.path.islink(p) else os.remove(p)
            else:
                put(p, text.replace("{box}", native(box).replace("\\", "/")) if isinstance(text, str) else text)
                dated(os.path.dirname(p)) if "my files" in rel else None
    return setup


def case(name, args=RUN, setup=tree, env=None, **kw):
    kw.setdefault("norm", norm)
    kw.setdefault("systems", LINUX)
    kw.setdefault("timeout", 120)
    return Case(name, "firstrun", S, list(args), setup, dict(TREE, **(env or {})), **kw)


# ------------------------------------------------------------------------------------------- without a run of the steps
def saved(text, *files):
    def setup(box):
        put(f"{box}/root/work/paths.env", text.replace("{box}", box))
        put(f"{box}/root/VERSION", "0.9.1")
        for f in files:
            put(f"{box}/{f}")
    return setup


ODD = ('# mine\n# root: {box}/old  \n: "${KZ_EBOOT:=/x/my \\"files\\" \\$x \\`id\\` \\\\\\\\ y}"\n  : "${KZ_GAME:=/g}"  \n'
       ': "${KZ_VFS:=/v}"\n: "${KZ_PSARC:=/p\n: "${KZ_GAME:=/g2}"\n')
PLAN = ["--dry-run", "--root", "{box}/root", "--jobs", "2"]
SAVE = ["--save-paths", "--root", "{box}/root"]
DESKTOP = 'a "b" $c `d` \\e é'
plans = [
    case("plan: nothing there", PLAN, lambda box: None, systems=("linux", "windows")),
    case("plan: a small tree", [*PLAN, *RUN[2:]]),
    case("plan: this repository", ["--dry-run", "--jobs", "2"], lambda box: None, {"KZ_WORK": "{box}/work"}),
    case("plan: pinned", PLAN, env={"KZ_LINUX_TOOLCHAIN": "pinned"}),
    case("plan: no venv yet", PLAN, edited(tree, {"root/work/venv": None})),
    case("plan: DLSS accepted", [*PLAN, "--dlss", "accept"]),
    case("plan: DLSS accepted, pinned", [*PLAN, "--dlss", "accept"], env={"KZ_LINUX_TOOLCHAIN": "pinned"}),
    case("plan: DLSS accepted earlier", PLAN, edited(tree, {"root/work/dlss-choice": " accept \n"})),
    case("plan: DLSS, an odd answer", PLAN, edited(tree, {"root/work/dlss-choice": "maybe\n"})),
    case("plan: the saved paths, odd", PLAN, saved(ODD)),
    case("plan: the environment", PLAN, saved(ODD), {"KZ_EBOOT": "~/e.elf", "KZ_GAME": "", "KZ_WORK": "{box}/w"}),
    case("plan: options before the environment", [*PLAN, "--eboot", "x/../mine.elf", "--game", "~"], saved(ODD),
         {"KZ_EBOOT": "/e", "KZ_JOBS": "7"}),
    case("plan: KZ_JOBS", ["--dry-run", "--root", "{box}/root"], env={"KZ_JOBS": " 07 "}),
    case("plan: a release folder", PLAN, edited(tree, {"root/work/ps3recomp-patched/.patchset": "abc-4e8f3ca\n",
                                                       "root/third_party": None}), {"KZ_LINUX_TOOLCHAIN": "pinned"}),
    *[case(f"plan: after a run by {who}", [*PLAN[:-2], *RUN[2:]], ran(who)) for who in ("python", "rust")],
    case("plan: a changed lift input", [*PLAN[:-2], *RUN[2:]], edited(ran("rust"), {"root/re/eu/map.tsv": "new"})),
    case("save: no path", SAVE, systems=("linux", "windows")),
    case("save: one", [*SAVE, "--game", "~/g/../x y"], systems=("linux", "windows")),
    case("save: over others", [*SAVE, "--eboot", DESKTOP], saved(ODD)),
    case("save: with DLSS", [*SAVE, "--game", "/g", "--dlss", "accept"], systems=("linux", "windows")),
    case("save: KZ_WORK", [*SAVE, "--psarc=/p"], env={"KZ_WORK": "{box}/other place"}),
    case("DLSS in the Linux release folder", [*SAVE, "--game", "/g", "--dlss", "accept"],
         env={"KZ_LINUX_TOOLCHAIN": "pinned"}),
    case("no menu entry to remove", ["--remove-desktop"], env={"XDG_DATA_HOME": "{box}/data"}),
    case("the menu entry removed", ["--remove-desktop"],
         lambda box: put(f"{box}/home/.local/share/applications/project-vekta.desktop", "x")),
    *[case(f"a wrong line: {' '.join(a)}", a, compare=("rc",), systems=("linux", "windows")) for a in (
        ["--dlss", "maybe"], ["--jobs", "x"], ["--jobs", "0"], ["--copy"], ["--what"], ["x"])],
    case("--rap alone", ["--rap", "x"], systems=("linux", "windows")),
    case("--jobs 0", ["--jobs", "0"], systems=("linux", "windows")),
]

# ------------------------------------------------------------------------------------------------------- whole runs
STATUS = ["--status-file", "{box}/status.txt"]
STOP = ["--stop-file", "{box}/stop"]
CHECK_SAYS = ("MISSING  EBOOT.elf (required): nothing at /x|ok       PARAM.SFO|WRONG    data_ps3.psarc: /y:  too   short|"
              "FAIL|MISSINGNO x")
CPU = "FAIL     CPU: this build of Project Vekta needs a CPU with x86-64-v3 (AVX2), and this one has x86-64-v2."


def cmake_cache(home, more=()):
    return dict({"root/work/build/CMakeCache.txt": f"X:PATH=/old\nCMAKE_HOME_DIRECTORY:INTERNAL={home}\n",
                 "root/work/build/deep/a.o": "old"}, **dict(more))


HERE_CACHE = cmake_cache("{box}/root/port/kz1hd")


def fails(step, name="", text=None, rc="3", **kw):
    env = {"FAIL_STEP": step, "FAIL_RC": rc, **({"FAIL_TEXT": text} if text is not None else {})}
    return case(f"{step} fails{name}", [*RUN, *STATUS], env=env, **kw)


def moved(cache=True, root_line=True, back=False):
    """A folder that was built in {box}/before and then moved to {box}/root, the game's files inside it."""
    def setup(box):
        tree(box)
        for n in ("EBOOT.elf", "data_ps3.psarc"):
            put(f"{box}/root/work/prep/{n}", n)
        os.rename(f"{box}/my files/game", f"{box}/root/Killzone")
        old = native(f"{box}/before").replace("\\", "/")
        lines = ["# root: " + old] if root_line else []
        lines += [f': "${{KZ_{k}:={old}/{v}}}"' for k, v in (
            ("GAME", "Killzone"), ("EBOOT", "work/prep/EBOOT.elf"), ("PSARC", "work/prep/data_ps3.psarc"))]
        put(f"{box}/root/work/paths.env", "\n".join(lines) + "\n")
        if cache:
            put(f"{box}/root/work/build/CMakeCache.txt", f"CMAKE_HOME_DIRECTORY:INTERNAL={old}/port/kz1hd\n")
        dated(f"{box}/root/work/prep", f"{box}/root/Killzone")
    return setup


SMALL = ["--root", "{box}/root", "--jobs", "3"]
runs = [
    case("a run", [*RUN, *STATUS]),
    case("a run, --bar", [*RUN, *STATUS, "--bar"]),
    case("a run, KZ_WORK elsewhere", RUN, env={"KZ_WORK": "{box}/w o"}, setup=also(tree, lambda b: shutil.copytree(
        f"{b}/root/work", f"{b}/w o"))),
    case("a run, pinned", RUN, env={"KZ_LINUX_TOOLCHAIN": "pinned"}),
    case("a run, DLSS", [*RUN, "--dlss", "accept"]),
    case("a run, DLSS declined again", [*RUN, "--dlss", "decline"], edited(tree, {"root/work/dlss-choice": "accept\n"})),
    case("a run, no archive yet", RUN, edited(tree, {"my files/data_ps3.psarc": None}), {"MAKE_ARCHIVE": "1"}),
    case("a run, --cleanup and --desktop", [*RUN, "--cleanup", "--desktop"], edited(tree, {
        "root/work/toolchain-cache/downloads/a/b.bin": "x" * 6000000, "root/work/win-deps-build/c": "x",
        "root/work/toolchain-cache/zig/zig": "z"})),
    case("a run, --no-desktop", [*RUN, "--no-desktop", "--bar"], env={"XDG_DATA_HOME": "{box}/data"}),
    case("a run, the release folder's launcher in the menu", [*RUN, "--desktop"],
         edited(tree, {"root/project-vekta": "x"}), {"XDG_DATA_HOME": "{box}/data"}),
    case("a run, the old logs", RUN, edited(tree, {f"root/work/logs/{n}": n for n in (
        *[f"firstrun-2020010{i}-000000.log" for i in range(7)], "firstrun-crash.log", "play.log")})),
    case("a run, the pin from git", RUN, edited(tree, {"root/third_party/ps3recomp.pin": None,
                                                       "root/third_party/ps3recomp/.git": "gitdir: nowhere\n"})),
    fails("check", " on files", CHECK_SAYS), fails("check", " on the CPU", CPU),
    fails("check", " with no reason", ""), fails("check", " with a last line", "Traceback|  deep|X: no way|ok|"),
    fails("pip"), fails("patch"), fails("lift", rc="250"), fails("vfs", " for no reason", " | "),
    fails("build", " in a long line", "a.c: error: " + "long " * 400 + "|errors|terrors|note"),
    fails("build", " with a word in it", "it says no|there is nowhere|an ERROR-ish end|tail"),
    fails("data"),
    case("a failed step, --bar", [*RUN, *STATUS, "--bar"], env={"FAIL_STEP": "lift"}),
    case("a tool that cannot start", [*RUN, *STATUS], edited(tree, {"root/work/venv/bin/pip": None})),
    case("stopped by the stop file", [*RUN, *STATUS, *STOP], env={"STOP_STEP": "lift", "STOP_BY": "{box}/stop"}),
    case("stopped by Ctrl+C", [*RUN, *STATUS], env={"STOP_STEP": "build", "STOP_BY": "ctrl-c"}),
    case("stopped, --bar", [*RUN, *STATUS, *STOP, "--bar"], env={"STOP_STEP": "vfs", "STOP_BY": "{box}/stop"}),
    # an install goes on with either tool, from a run of either
    *[c for who in ("python", "rust") for c in (
        case(f"after {who}: every step is done", RUN, ran(who), norm=skips(*ALL)),
        case(f"after {who}: with DLSS and another door", [*RUN, "--dlss", "accept"], ran(who, *RUN, "--dlss", "decline"),
             norm=skips(*ALL)),
        # the data step made it, after the game folder's marker was written; the lift does not look at it
        case(f"after {who}: the archive came later", RUN, ran(who, env={"MAKE_ARCHIVE": "1"}),
             norm=skips("venv", "patch", "lift")),
        case(f"after {who}: another game folder", RUN, edited(ran(who), {"my files/game/PARAM.SFO": b"longer" * 99}),
             norm=skips("venv", "patch")),
        case(f"after {who}: a file beside the game", RUN, edited(ran(who), {"my files/game/extra.bin": "x"}),
             norm=skips(*ALL)),
        case(f"after {who}: a changed tool", RUN, edited(ran(who), {"root/tools/psarc_ls.py": "new"}),
             norm=skips("venv", "patch", "lift")),
        case(f"after {who}: a changed patch", RUN, edited(ran(who), {"root/port/patches/0002.patch": "new"}),
             norm=skips("venv", "vfs")),
        case(f"after {who}: another pin", RUN, edited(ran(who), {"root/third_party/ps3recomp.pin": "f00\n"}),
             norm=skips("venv", "vfs")),
        case(f"after {who}: a lift cut short", RUN, edited(ran(who), {"root/work/lift/gen/ppu_recomp_000.cpp": ""}),
             norm=skips("venv", "patch", "vfs")),
        case(f"after {who}: a lift half gone", RUN, edited(ran(who), {"root/work/lift/spu": None}),
             norm=skips("venv", "patch", "vfs")),
        case(f"after {who}: a log in the lift", RUN, edited(ran(who), {"root/work/lift/gen/new.log": "x"}),
             norm=skips(*ALL)),
        case(f"after {who}: no game folder", RUN, edited(ran(who), {"root/work/vfs": None}),
             norm=skips("venv", "patch", "lift")),
        case(f"after {who}: a build folder of this build", RUN, edited(ran(who), HERE_CACHE), norm=skips(*ALL)),
        case(f"after {who}: a new version", RUN, edited(ran(who), {**HERE_CACHE, "root/VERSION": "0.9.2\n"}),
             norm=skips(*ALL)),
        case(f"after {who}: no stamp", RUN, edited(ran(who), {**HERE_CACHE, "root/work/build-stamp.json": None}),
             norm=skips(*ALL)),
    )],
    case("a marker of before 0.8.2", RUN, also(ran("python"), lambda box: old_marker(box)), norm=skips(*ALL)),
    case("markers that are none", RUN, edited(ran("python"), {
        "root/work/.firstrun/02-venv.done": "", "root/work/.firstrun/03-patch.done": "[1]",
        "root/work/.firstrun/04-lift.done": "{", "root/work/.firstrun/05-vfs.done": '{"inputs": null}'}), norm=skips()),
    case("a stamp of another version", RUN, edited(tree, {**HERE_CACHE, "root/work/build-stamp.json":
         '{"version": "0.8.0", "patchset": "it\'s old"}'})),
    case("KZ_BUILD keeps its objects", RUN, edited(tree, {"own/CMakeCache.txt": "x", "own/a.o": "x"}),
         {"KZ_BUILD": "{box}/own"}),
    case("a cache made elsewhere", RUN, edited(tree, cmake_cache("/other/place"))),
    case("moved: the CMake cache tells", [*SMALL, *STATUS], moved()),
    case("moved: paths.env tells", [*SMALL, *STATUS], moved(cache=False)),
    case("moved: only the paths tell", SMALL, moved(False, False)),
    case("moved: an option stays", [*SMALL, "--eboot", "{box}/before/work/prep/EBOOT.elf"], moved()),
    case("moved: the plan does not touch it", ["--dry-run", *SMALL], moved()),
    case("an archive of 0.8 that is not the tested one", RUN, edited(tree, {
        "my files/data_ps3.psarc": None, "root/work/edat-cache/a.dec": "PSAR",
        "root/work/edat-cache/data_ps3.psarc.ok": "{box}/root/work/edat-cache/a.dec\n"})),
    # Python ends with a traceback, this program with one line
    case("an error before the steps", [*RUN, *STATUS], edited(tree, {"root/work/logs": "a file"}),
         compare=("rc", "out"), norm=lambda t: norm(t)),
    case("an unreadable input", [*RUN, *STATUS], also(tree, lambda b: os.symlink("gone", f"{b}/root/re/eu/x")),
         compare=("rc", "out")),
]


def old_marker(box):
    p = f"{box}/root/work/.firstrun/04-lift.done"
    with open(p) as f:
        m = json.load(f)
    del m["outputs"]
    put(p, json.dumps(m))


# ------------------------------------------------------------------------------------------ kzbuild's own steps, whole
def real(box):
    """The tools of this repository in a small tree, all but the check; the lifters, CMake and Ninja are stand-ins."""
    case_kzbuild.whole_root("NPUA80856")(box)
    case_kzbuild.game()(box)
    case_kzbuild.build()(box)
    root = f"{box}/root"
    for f in ("tools/psarc_ls.py", "tools/release", "port/cmake"):
        src, dst = os.path.join(REPO, f), f"{root}/{f}"
        shutil.copytree(src, dst, dirs_exist_ok=True) if os.path.isdir(src) else shutil.copy(src, dst)
    put(f"{root}/tools/check-game-files.py", CHECK)
    shutil.rmtree(f"{box}/work/lift")
    put(f"{box}/ps3recomp/tools/ppu_lifter.py", case_kzbuild.STUB + "open(opt('--output') + 'ppu_recomp.h', 'w')\n")
    shutil.copytree(f"{box}/ps3recomp", f"{box}/work/ps3recomp-patched", dirs_exist_ok=True)
    put(f"{box}/work/ps3recomp-patched/.patchset", "abc-4e8f3ca\n")
    put(f"{box}/work/ps3recomp-patched/libs/a.c", "int a;\n")
    put(f"{root}/third_party/ps3recomp/requirements.txt", "x\n")
    put(f"{box}/work/venv/bin/python", "#!/bin/sh\nexec {python} \"$@\"\n".replace("{python}", sys.executable), 0o755)
    put(f"{box}/work/venv/bin/pip", PIP, 0o755)
    dated(f"{box}/files")


REAL = {"KZ_WORK": "{box}/work", "PATH": "{box}/bin:" + PATH, "KZ_LINUX_TOOLCHAIN": "pinned",
        "VEKTA_TEST_TREE_TOOLS": "check-game-files"}
REAL_ARGS = ["--root", "{box}/root", "--game", "{box}/files/game", "--eboot", "{box}/files/EBOOT.elf", "--psarc",
             "{box}/files/data_ps3.psarc", "--jobs", "3", *STATUS]


def real_norm(t):
    return case_kzbuild.norm(norm(t))


def built(t):
    """real_norm, and the run ends well."""
    assert "\nRESULT ok=0 " not in t or t.startswith("#!"), t[-900:]
    return real_norm(t)


steps = [
    case("real steps", REAL_ARGS, real, REAL, norm=built),
    case("real steps, the system's compilers", REAL_ARGS, real, {**REAL, "KZ_LINUX_TOOLCHAIN": ""}, norm=built),
    case("real steps, --bar", [*REAL_ARGS, "--bar"], real, REAL, norm=built),
    case("real steps, the lift fails", REAL_ARGS, real, {**REAL, "FAIL_IN": "ppu_lifter.py"}, norm=real_norm),
    case("real steps, Ninja fails", REAL_ARGS, real, {**REAL, "NINJA_RC": "2"}, norm=real_norm),
    case("real steps, no archive", REAL_ARGS, edited(real, {"files/data_ps3.psarc": None}), REAL, norm=real_norm),
]


# --------------------------------------------------------------------- a copy made ready first (these ask the PC check)
def with_copy(maker):
    def setup(box):
        tree(box)
        shutil.rmtree(f"{box}/my files")
        maker(box)
        case_intake.fake(box)
        # an install that resumes: a full disk only warns
        put(f"{box}/root/work/paths.env", "")
        dated(*[os.path.join(box, n) for n in os.listdir(box) if n != "root"])
    return setup


def copy_norm(t):
    t = re.sub(r"[\d.]+ GB free|\d+ GB of free memory|about \d+ to \d+ minutes", "<so much>", t)
    # the warnings of the PC check hold this PC's free memory and space, which change between the two runs
    t = re.sub(r"^precheck: (memory|space): .*$", r"precheck: \1", t, flags=re.M)
    return norm(case_intake.norm(t))


def copied(name, maker, *args, **kw):
    kw.setdefault("ignore", ("*data_ps3.psarc",))
    return case(name, [*SMALL, *STATUS, *args], with_copy(maker), {"PATH": "{box}/bin:" + PATH}, norm=copy_norm, **kw)


copies = [
    copied("--copy: decrypted files", case_intake.decrypted, "--copy", "{box}/dec"),
    copied("--copy: decrypted files, --bar", case_intake.decrypted, "--copy", "{box}/dec", "--bar"),
    copied("--copy: no game", case_intake.odds, "--copy", "{box}/other"),
    copied("--copy: nothing", case_intake.odds, "--copy", "{box}/none", "--bar"),
    copied("--copy: a store package, its licence not there", case_intake.discs, "--copy", "{box}/eu-store/kz.pkg",
           "--rap", "{box}/gone.rap"),
    copied("--copy: an RPCS3", case_intake.games, "--copy", "{box}/RPCS3"),
    copied("--disc: not the tested package", case_intake.discs, "--disc", "{box}/trilogy"),
    copied("--disc: no package", case_intake.discs, "--disc", "{box}/trilogy/PS3_GAME"),
    copied("--rpcs3: its files are not the tested ones", case_intake.games, "--rpcs3", "{box}/RPCS3"),
    copied("--rpcs3: no game", case_intake.games, "--rpcs3", "{box}/RPCS3-empty"),
    copied("--rpcs3: nothing in the usual places", case_intake.odds, "--rpcs3"),
    copied("--rpcs3 and --game: the game box", case_intake.games, "--rpcs3", "{box}/from ps3/NPUA80856", "--game",
           "{box}/from ps3/NPUA80856"),
    copied("--rpcs3 and --game: two games inside", case_intake.games, "--rpcs3", "{box}/two", "--game", "{box}/two/"),
    copied("--rpcs3 and --game: no game", case_intake.odds, "--rpcs3", "{box}/empty", "--game", "{box}/empty"),
    copied("--rpcs3 and --game: a licence", case_intake.odds, "--rpcs3", "{box}/lone", "--game", "{box}/lone"),
    copied("--rpcs3 and --game: one game inside", case_intake.games, "--rpcs3", "{box}/one", "--game", "{box}/one"),
]


# ------------------------------------------------------------------------------------------ the question (needs oneq.rs)
def asked(name, maker, answers, *args, env=None, **kw):
    return case("--interactive: " + name, [*SMALL, "--interactive", "--no-desktop", *args], with_copy(maker),
                {"PATH": "{box}/bin:" + PATH, **(env or {})}, stdin="".join(a + "\n" for a in answers), norm=copy_norm,
                ignore=("*data_ps3.psarc",), **kw)


# stdin is the same text for every folder: the copy is found by its place in the list, or by a path under the home folder
questions = [
    asked("quit", case_intake.odds, ["q"]),
    asked("no answer", case_intake.odds, []),
    asked("help, then quit", case_intake.odds, ["?", "q"]),
    asked("a folder that is no game, then quit", case_intake.odds, ["~/../other", "q"]),
    asked("decrypted files", case_intake.decrypted, ["~/../dec", "n", "y", ""]),
    asked("decrypted files, DLSS", case_intake.decrypted, ["~/../dec", "yes", ""], "--cleanup"),
    asked("decrypted files, DLSS answered earlier", case_intake.decrypted, ["~/../dec", ""], "--dlss", "decline"),
    asked("no answer to the DLSS question", case_intake.decrypted, ["~/../dec"]),
    asked("no answer to Install", case_intake.decrypted, ["~/../dec", "n"]),
    asked("not confirmed", case_intake.decrypted, ["~/../dec", "n", "n", "q"]),
    asked("a copy that cannot be made ready", case_intake.discs, ["~/../trilogy", "n", "", "q"]),
    asked("the check refuses it", case_intake.decrypted, ["~/../dec", "n", "", "q"],
          env={"FAIL_STEP": "check", "FAIL_TEXT": CHECK_SAYS}),
    asked("a CPU too old", case_intake.decrypted, ["~/../dec", "n", ""], env={"FAIL_STEP": "check", "FAIL_TEXT": CPU}),
    asked("a step fails", case_intake.decrypted, ["~/../dec", "n", ""], env={"FAIL_STEP": "build"}),
    asked("stopped by the stop file", case_intake.decrypted, ["~/../dec", "n", ""], *STOP,
          env={"STOP_STEP": "lift", "STOP_BY": "{box}/stop"}),
    asked("the menu entry", case_intake.decrypted, ["~/../dec", "n", ""], "--desktop"),
]


CASES = plans + runs + steps
# whole runs on Windows too: enough of them, each starts some twenty programs
WINDOWS = {"plan: a small tree", "a run", "a run, --bar", "a run, DLSS", "a run, no archive yet", "check fails on files",
           "check fails on the CPU", "lift fails", "build fails with a word in it", "stopped by the stop file",
           "stopped, --bar", "a stamp of another version", "a cache made elsewhere", "moved: the CMake cache tells",
           "moved: paths.env tells", "moved: only the paths tell",
           *[f"after {w}: {n}" for w in ("python", "rust") for n in (
               "every step is done", "another game folder", "a changed tool", "a new version", "a lift cut short")]}
assert WINDOWS <= {c.name for c in CASES}
for c in CASES:
    if c.name in WINDOWS:
        c.systems = ("linux", "windows")
# the PC check looks for Vulkan with launch.rs, the question is oneq.rs: until they are written these end in todo!()
if case_kzbuild.written("launch.rs"):
    CASES += copies
if case_kzbuild.written("launch.rs", "oneq.rs"):
    CASES += questions
if __name__ == "__main__":
    sys.exit("run parity.py firstrun")
