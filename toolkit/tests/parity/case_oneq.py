"""oneq against tools/release/oneq.py: the setup's find and check on many kinds of copies; then, through a door of the
debug build and a small driver here (both read the same list of calls), the question's flow in a console (answers on
stdin) and in zenity's and kdialog's windows. Those are stand-ins on PATH that note how they were called and answer from
a list, as are qdbus and notify-send. The Windows windows (winform.rs) have no counterpart to compare with.

The PC's cores, free memory and free space change between two runs: norm takes them out."""
import json
import os
import re
import sys

import case_intake as copies
from case_intake import SHAPES, sfo, write
from parity import Case

S = "tools/release/oneq.py"
DRIVER = r"""
import json, os, sys, time
sys.path.insert(0, sys.argv[1] + "/tools/release")
import oneq as Q
box, calls = sys.argv[2], json.loads(sys.argv[3].replace("$B", sys.argv[2].replace("\\", "\\\\")))
work = os.path.join(box, "work")
console, window = Q.ConsoleUi(), Q.pick_ui(work, False)

def progress(ui, steps):
    p = ui.progress()
    if p:
        for s in steps:
            if isinstance(s, str):
                for _ in range(1000):
                    if os.path.exists(s):
                        break
                    time.sleep(0.01)
            else:
                p[0](*s)
        p[1]()
    return p is not None

def choose(ui, hint, saved, dlss, extra, port="port"):
    got = Q.choose(ui, os.path.join(box, port), work, hint, saved, (lambda: dlss if ui.yes_no("DLSS?") else None)
                   if dlss else None, extra)
    return got and [got.kind, got.ident["kind"], got.args, got.paths]

def pick(tty):
    ui = Q.pick_ui(work, tty)
    return ui if ui == "console" else "none" if ui is None else getattr(ui, "tool", "window")

def confirmation(ident, download, space, machine, checks, extra):
    return Q.confirmation(ident, download=download, space=space, machine_=machine, extra=extra,
                          checks=[dict(zip(("item", "status", "fix"), c)) for c in checks])

plain = {"pick": pick, "message": Q.linux_message, "ask": Q.linux_ask, "help": Q.help_text, "estimate": Q.estimate,
         "terminal": lambda argv, done=None: Q.terminal_argv(argv, done=done), "confirmation": confirmation,
         "sevenzr": lambda win, build, have: Q.sevenzr_download(work, win, build, ["7z"] if have else []),
         "nvidia": lambda win, root: Q.nvidia_present(win, {"SystemRoot": root}),
         "found": lambda found: [Q.found_note(found), [Q.label(f) for f in found]]}
uis = {"choose": choose, "progress": progress, "question": lambda ui, *a: ui.question(*a),
       "info": lambda ui, *a: ui.info(*a), "confirm": lambda ui, t: ui.confirm(t),
       "yes_no": lambda ui, t: ui.yes_no(t), "options": lambda ui, *a: ui.choose(*a),
       "folder": lambda ui, t: ui.pick_folder(t), "file": lambda ui, *a: ui.pick_file(*a)}
for name, *a in calls:
    if name in plain:
        print(json.dumps(plain[name](*a)))
        continue
    ui = console if a[0] == "console" else window
    if ui is None:
        print("no window")
        continue
    ended = False
    try:
        said = uis[name](ui, *a[1:])
    except EOFError:
        said, ended = None, True
    print(json.dumps([said, ended if ui is console else [ui.failed]]))
"""
# A stand-in dialog program: each call is a line in LOG (its name, arguments and what Steam's runtime may have left),
# answered with the next [exit code, text] of BOX/answers (else Cancel). A window that stays open (a progress bar,
# kdialog's box about the install) has a file of its own: its arguments, what it was fed, and how it ended.
FAKE = r'''#!/usr/bin/python3
import json, os, signal, sys, time
box, name, a = os.path.dirname(os.path.dirname(os.path.abspath(__file__))), os.path.basename(__file__), sys.argv[1:]
stopped = []
signal.signal(signal.SIGTERM, lambda *_: stopped.append(1))
stays = "bar" if a[-1:] == ["--text=Installing..."] else "pulse" if "--pulsate" in a else \
    "box" if a[-1:] and a[-1].startswith("Installing Project") else ""
if stays:
    with open(os.path.join(box, stays + ".tmp"), "w") as f:
        f.write(json.dumps([name, a]) + "\n")
    os.replace(f.name, os.path.join(box, stays))
    with open(os.path.join(box, stays), "a") as f:
        if stays != "box":
            f.writelines(sys.stdin)
        for _ in range(200 if stays == "box" else 40):
            if stopped:
                f.write("ended by the port")
                break
            time.sleep(0.02)
    sys.exit(0)
env = {k: os.environ[k] for k in ("LD_LIBRARY_PATH", "SYSTEM_LD_LIBRARY_PATH", "LD_PRELOAD") if k in os.environ}
with open(os.path.join(box, "log"), "a") as f:
    f.write(json.dumps([name, a, env]) + "\n")
p = os.path.join(box, "answers")
answers = json.load(open(p))
rc, text = answers.pop(0) if answers else (1, "")
json.dump(answers, open(p, "w"))
print(text)
sys.exit(rc)
'''


def pc(d):
    """A PC with copies of many kinds, and an RPCS3 that has the game in the home folder's usual place."""
    copies.odds(d)
    copies.games(d)
    copies.discs(d)
    copies.decrypted(d)
    write(d, "home/.config/rpcs3/vfs.yml")
    copies.installed(d, "home/.config/rpcs3/dev_hdd0/game/NPUA80856")
    copies.installed(d, "spaces  in  it/NPUA80856")
    write(d, "a <b>name</b> & 'more' x/PARAM.SFO", sfo("BLUS00001"))
    write(d, "7zr/work/toolchain-cache/7zr/26.00/7zr.exe", b"MZ")
    write(d, "System32/nvapi64.dll", b"MZ")


def windows_of(*tools, answers=()):
    """pc() with these dialog programs on PATH."""
    def setup(d):
        pc(d)
        os.makedirs(os.path.join(d, "bin"), exist_ok=True)
        os.symlink("/usr/bin/python3", os.path.join(d, "bin", "python3"))
        for t in tools:
            os.chmod(write(d, "bin/" + t, FAKE.encode()), 0o755)
        write(d, "answers", json.dumps(answers).replace("$B", d).encode())
    return setup


def norm(t):
    t = re.sub(r"(Space:.*?needed, )[\d.]+ GB free", r"\1N GB free", t)
    t = re.sub(r"about \d+ to \d+ minutes", "about N to M minutes", t)
    t = re.sub(r"\(\d+ cores, \d+ GB of free memory\)", "(this PC)", t)
    # little memory or space left on this PC, for one run and not the other
    t = re.sub(r'(\\n)?(line=)?(Warning|Problem): [^\\\n"]*(GB|memory)[^\\\n"]*(\\n(?=")|\n)?', "", t)
    return re.sub(r"parity-\w+", "parity-N", t)


def door(name, calls, setup=pc, stdin="", **kw):
    kw.setdefault("ignore", (*SHAPES, "answers"))
    return Case(name, "x-oneq", "", ["{box}", json.dumps(calls)], setup, stdin=stdin, norm=norm,
                py=["{python}", "-c", DRIVER, "{repo}"], **kw)


def console(name, answers, hint="$B/bare", saved=None, dlss="", extra=(), port="port", **kw):
    """The whole flow in a console: the answers are lines of stdin, which then ends."""
    return door("console: " + name, [["choose", "console", hint, saved, dlss, list(extra), port]],
                stdin="".join(a + "\n" for a in answers), **kw)


def window(name, tool, calls, answers=(), env=None, tools=(), **kw):
    e = {"PATH": "{box}/bin", "DISPLAY": ":0", **({"XDG_CURRENT_DESKTOP": "KDE"} if tool == "kdialog" else {}), **(env or {})}
    return door(f"{tool}: {name}", calls, windows_of(tool, *tools, answers=answers), env=e, systems=("linux",), **kw)


def check(name, path, *more, **kw):
    return Case("check " + name, "oneq", S, ["check", "{box}/" + path if path else "", *more], pc, norm=norm,
                ignore=SHAPES, **{"env": {"KZ_WORK": "{box}/work"}, **kw})


FILES = {"game": "$B/dec", "eboot": "$B/dec/EBOOT.elf", "psarc": "$B/dec/data_ps3.psarc"}
FOUND = [{"kind": "installed", "edition": "us", "title": "NPUA80856", "path": "/g/<b>A & B</b>"},
         {"kind": "saved", "path": "/g/last \\ time"}, {"kind": "disc-eu", "edition": "eu", "path": "/g/disc"}]
NASTY = "No game in /g/<b>it's</b> & \"co\" > x.\nPick another."     # no backslash: see the deliberate differences
FLOW = [["choose", "window", "$B/bare", None, "", []]]
CASES = [
    # ---- the setup's command line
    Case("find", "oneq", S, ["find"], pc, norm=norm, ignore=SHAPES),
    Case("find in an RPCS3", "oneq", S, ["find", "--hint", "{box}/RPCS3"], pc, norm=norm, ignore=SHAPES),
    Case("find a listed disc, to a file", "oneq", S, ["find", "--hint", "{box}/RPCS3-list", "--out", "{box}/a.txt"], pc,
         norm=norm, ignore=SHAPES),
    Case("find nothing", "oneq", S, ["find", "--hint", "{box}/bare"], pc, norm=norm, ignore=SHAPES),
    Case("no command", "oneq", S, [], compare=("rc", "out")),
    Case("a wrong command", "oneq", S, ["look"], compare=("rc", "out")),
    Case("check nothing", "oneq", S, ["check"], compare=("rc", "out")),
    Case("a file that cannot be written", "oneq", S, ["find", "--hint", "{box}", "--out", "{box}/no/a.txt"], compare=("rc",)),
    *[check(p, p) for p in (
        "nothing", "dl/kz.zip", "empty", "other", "x.pkg", "RPCS3", "RPCS3-far", "RPCS3-gone", "RPCS3-empty",
        "RPCS3-list", "from ps3/NPUA80856", "store/NPUA80856", "store with it/NPUA80856", "newer/NPEA00418",
        "spaces  in  it/NPUA80856", "trilogy", "trilogy/PS3_EXTRA/D0F4/DATA000.PKG", "eu", "eu-raw", "eu-cut",
        "us-store/KillzoneHD.pkg", "eu-store/kz.pkg", "dec", "dec us")],
    check("markup in a name", "a <b>name</b> & 'more' x", systems=("linux",)),
    check("a licence given, to a file", "eu-store/kz.pkg", "--rap", "{box}/elsewhere/my-licence.rap", "--out", "{box}/a.txt"),
    Case("check an iso", "oneq", S, ["check", "{box}/eu.iso"], copies.images, norm=norm, env={"KZ_WORK": "{box}/work"}),
    check("decrypted files", "dec", "--decrypted"),
    check("another root", "eu", "--root", "{box}/7zr", env={}),
    check("a root the build cannot use", "eu", "--root", "{box}/po[rt]", env={}),
    # ---- the texts and the small answers
    door("words", [["help", True], ["help", False], *[["estimate", n] for n in (0, 1, 2, 3, 4, 7, 8, 16)],
                   ["found", []], ["found", FOUND[:1]], ["found", FOUND[1:2]], ["found", FOUND],
                   ["found", [{"path": "x"}]], ["nvidia", True, "$B"], ["nvidia", True, "$B/gone"],
                   ["nvidia", False, ""], ["sevenzr", True, 19045, False], ["sevenzr", True, 22000, False],
                   ["sevenzr", True, 19045, True], ["sevenzr", False, 0, False], ["pick", True]]),
    door("confirmations", [["confirmation", *c] for c in (
        [{"kind": "disc-us", "edition": "trilogy-us", "need_rpcs3": 1}, 83306630, [9234179686, 107374182400],
         [4, 12884901888, 4], [], []],
        [{"kind": "installed", "edition": "us", "need_rpcs3": "0"}, 0, [3221225472, None], [8, None, 4], [], ["One."]],
        [{"kind": "installed", "edition": "us", "need_rpcs3": " True "}, 1, None, [1, 0, 1], [], []],
        [{"kind": "pkg", "edition": "eu"}, 37334950, [1610612736, 0], None,
         [["space", "fail", "Free some."], ["cpu", "ok", "x"], ["sdl2", "warn", "Install it."], ["path", "fail", ""]], []],
        [{"kind": "new", "edition": "jp"}, 0, None, [2, 2684354560, 2], [], ["", "Two."]])]),
    # ---- the console
    console("one copy found, Enter twice", ["", ""], hint="$B/RPCS3"),
    console("the usual place's copy", ["", "y"], hint=None),
    console("the copy by its number, a path", ["2", "$B/x", "9", "1", "no", "Q"], hint="$B/RPCS3-list", saved=FILES),
    console("last time's files", ["", ""], saved=FILES),
    console("last time's files are gone", ["", "", "quit"], saved=dict(FILES, psarc="$B/gone")),
    console("last time's files with a relative path", ["from ps3/NPUA80856", "N", "./dec/EBOOT.elf", " yes "], saved=FILES),
    console("help, no game, a store package and its licence",
            ["?", "h", "help", "HELP", "dl/notes.txt", "", "\"eu-store/kz.pkg\"", "", " 'eu-store/kz.pkg' ",
             "'elsewhere/my-licence.rap'", ""], ),
    console("a licence that is none", ["store/NPUA80856", "dl/notes.txt", "store/NPUA80856", "gone.rap", "q"]),
    console("Advanced: another RPCS3", ["a", "", "Advanced", "3", "a", "1", "", "a", "1", "bare", "A", "1", "RPCS3", "", ""]),
    console("Advanced: an RPCS3 with a listed disc", ["a", "1", "RPCS3-list", "", ""]),
    console("Advanced: decrypted files", ["a", "2", "", "a", "2", "dec", "", "a", "2", "dec", "dec/EBOOT.elf", "", "a", "2",
                                          "dec", "~/EBOOT.elf", "'dec/data_ps3.psarc'", ""]),
    console("DLSS asked once", ["eu", "y", "n", "eu", ""], dlss="NVIDIA DLSS: downloaded.", extra=["Download: tools."]),
    console("no DLSS", ["eu", "", ""], dlss="NVIDIA DLSS: downloaded.", extra=["Download: tools."]),
    console("a problem of the PC", ["eu", "q"], port="po[rt]"),
    console("the input ends at the question", []),
    console("the input ends at the confirmation", ["eu"]),
    console("the input ends in Advanced", ["a"]),
    console("the input ends in help", ["?"]),
    door("console: the small questions", [["options", "console", "Pick", ["a", "b"]], ["options", "console", "Pick", ["a"]],
                                          ["yes_no", "console", "Sure?"], ["yes_no", "console", "Sure?"],
                                          ["confirm", "console", "So?"], ["folder", "console", "A folder"],
                                          ["file", "console", "A file", ["rap"]], ["info", "console", "Told", True],
                                          ["question", "console", [], ""], ["question", "console", FOUND, "/x"]],
         stdin="02\n0\nYES\nsure\nNO\n~\n\"a b\"\n\nx  y\n3\n", systems=("linux",)),
    # ---- zenity, kdialog
    *[c for tool in ("zenity", "kdialog") for c in (
        window("a found copy", tool, [["choose", "window", "$B/RPCS3-list", None, "", []]], [[0, "0"], [0, ""]]),
        window("the whole flow", tool, [["choose", "window", "$B/bare", FILES, "NVIDIA DLSS: downloaded.", []]],
               [[0, "3|3"], [0, ""], [0, "4"], [0, "0"], [1, ""], [0, "4"], [0, "0"], [0, "$B/bare"], [0, ""], [0, "1"],
                [1, ""], [0, "2"], [0, "$B/dl/notes.txt"], [0, ""], [0, "2"], [0, "$B/eu-store/kz.pkg"], [0, ""], [1, ""],
                [0, "1"], [0, "$B/eu-store"], [0, ""], [0, "$B/elsewhere/my-licence.rap"], [0, ""], [1, ""],
                [0, "0"], [0, ""]]),
        window("Advanced's files", tool, FLOW, [[0, "3"], [0, "1"], [0, "$B/dec"], [0, "$B/dec/EBOOT.elf"],
                                                [0, "$B/dec/data_ps3.psarc"], [0, ""]]),
        window("a problem of the PC", tool, [["choose", "window", "$B/bare", None, "", [], "po[rt]"]],
               [[0, "0"], [0, "$B/eu"], [0, ""], [1, ""]]),
        window("Next with no row", tool, FLOW, [[0, ""]] * 7),
        window("a row that is not there", tool, FLOW, [[0, "7"]]),
        window("no number", tool, FLOW, [[0, "-1"]]),
        window("Next with no row, then one", tool, FLOW, [[0, ""], [0, "|"], [0, "2"], [0, ""], [1, ""]]),
        window("it fails", tool, FLOW + [["yes_no", "window", "?"]], [[255, ""]]),
        window("it fails at the confirmation", tool, FLOW, [[0, "0"], [0, "$B/eu"], [5, ""], [0, "0"], [1, ""]]),
        window("under Steam", tool, [["info", "window", "x"], ["yes_no", "window", "y"]], [[0, ""], [0, ""]],
               env={"SteamAppId": "1", "LD_LIBRARY_PATH": "/steam/rt", "SYSTEM_LD_LIBRARY_PATH": "/usr/lib/none",
                    "LD_PRELOAD": ""}),
        window("not under Steam", tool, [["confirm", "window", "x"]], [[1, ""]], env={"LD_LIBRARY_PATH": "/opt/none"}),
        window("many rows", tool, [["question", "window", FOUND * 5, "/g/disc"], ["question", "window", FOUND, ""],
                                   ["options", "window", "T & <t>", ["a", "b & c"]], ["options", "window", "T", ["a"]],
                                   ["options", "window", "T", ["a"] * 30]],
               [[0, "13"], [0, "1"], [0, "1"], [0, "1"], [1, "0"]]),
        window("messages", tool, [["message", "Done.\nPlay.", True], ["message", "x", False], ["ask", "Rebuild?"], ["ask", "?"],
                                  ["ask", "?"], ["pick", False], ["pick", True],
                                  ["file", "window", "Its licence", ["rap", "x"]], ["folder", "window", "F"]],
               [[0, ""], [3, ""], [0, ""], [1, ""], [9, ""], [0, " $B/a b.rap "], [0, " "]]),
    )],
    window("markup", "zenity", [["info", "window", NASTY, True], ["confirm", "window", NASTY], ["yes_no", "window", NASTY],
                                ["message", NASTY + "\\r", True], ["info", "window", "C:\\run"]]),
    window("the bar", "zenity", [["progress", "window", [
        "$B/pulse", [0, "Getting your game ready (Tom & Jerry <1>)"], [0, "a\\b\n  c"], [12, "Compiling"],
        "$B/bar", [40, "x"], [0, "again"], [99, "Linking"]]]]),
    window("only the moving bar", "zenity", [["progress", "window", ["$B/pulse", [0, "Ready"]]]]),
    window("no zenity's bar", "zenity", [["progress", "window", ["$B/pulse", [0, "Ready"]]]], env={"XDG_CURRENT_DESKTOP": "x:KDE"}),
    *[window(f"the bar with {q}", "kdialog", [["progress", "window", [[0, "Ready"], [42, "Compiling (a & b)"]]]],
             [[0, "org.kde.kdialog-1 /ProgressDialog"]] + [[0, ""]] * 5, tools=(q, "zenity"))
      for q in ("qdbus", "qdbus6", "qdbus-qt6", "qdbus-qt5")],
    window("a bar that does not open", "kdialog", [["progress", "window", [[0, "Ready"]]]], [[0, "odd"]], tools=("qdbus",)),
    window("no qdbus: zenity's bar", "kdialog", [["progress", "window", ["$B/pulse", [5, "Ready"], "$B/bar"]]],
           tools=("zenity",)),
    window("alone: a box", "kdialog", [["progress", "window", ["$B/box", [5, "Ready"]]]]),
    window("both on KDE", "kdialog", [["pick", False], ["ask", "x"]], tools=("zenity",)),
    window("both elsewhere", "zenity", [["pick", False], ["ask", "x"]], tools=("kdialog",), env={"WAYLAND_DISPLAY": "w"}),
    window("no display", "zenity", [["pick", False], ["ask", "x"], ["message", "x"], *FLOW, ["terminal", ["sh"]]],
           env={"DISPLAY": ""}, tools=("notify-send", "xterm")),
    window("only it", "notify-send", [["pick", False], ["ask", "x"], ["message", "Tom & Jerry's\ngame"], ["message", "x"]],
           [[0, ""], [1, ""]]),
    window("nothing", "none", [["message", "x"], ["ask", "x"], ["terminal", ["sh"]]]),
    *[window("a new terminal", t, [["terminal", ["sh", "a b", "$B/<x>"]], ["terminal", ["sh", "-"], "$B/it's done"]])
      for t in ("x-terminal-emulator", "konsole", "gnome-terminal", "xfce4-terminal", "kgx", "xterm")],
]
if __name__ == "__main__":
    sys.exit("run parity.py oneq")
