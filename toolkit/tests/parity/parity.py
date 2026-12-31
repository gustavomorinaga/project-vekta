#!/usr/bin/env python3
"""Runs the Python tool and the Rust one on the same files and compares what each says, returns and leaves behind.

    toolkit/tests/parity/parity.py [-j N] [--wine] [-k TEXT] [case file names...]

Each case_*.py beside this file has CASES, a list of Case. For each one a fresh folder is made (always the same path,
so that texts holding paths can be compared), setup(box) fills it, the tool runs; then the same again with the other
tool. Compared: the exit code, stdout, stderr and the folder's tree (names, bytes, execute bits, link targets).
norm(text) takes out what must differ (times, durations, process ids).

VEKTA_BIN: the program (default toolkit/target/debug/vekta). With --wine both sides are Windows programs: VEKTA_BIN a
vekta.exe, WIN_PYTHON a python.exe, WINEPREFIX a prefix.
"""
import argparse
import concurrent.futures
import dataclasses
import difflib
import glob
import hashlib
import importlib.util
import os
import re
import shutil
import subprocess
import sys
import tempfile
import typing

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(os.path.dirname(os.path.dirname(HERE)))
WINE = "/usr/lib/wine/wine64"
TIMES = [(r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ?", "<time>"), (r"\d{8}-\d{6}", "<stamp>"), (r"\d{4}-\d\d-\d\d", "<day>")]


def norm_times(text):
    for rx, to in TIMES:
        text = re.sub(rx, to, text)
    return text


@dataclasses.dataclass
class Case:
    name: str
    tool: str                        # the vekta sub-command
    script: str                      # the Python tool, from the repository's root
    args: list                       # "{box}" is the case's folder, "{repo}" the repository
    setup: typing.Callable = lambda box: None
    env: dict = dataclasses.field(default_factory=dict)      # added to a small clean environment ("{box}" as in args)
    stdin: str = ""
    norm: typing.Callable = norm_times
    compare: tuple = ("rc", "out", "err", "tree")
    ignore: tuple = ()               # glob patterns of files in the tree not to compare
    systems: tuple = ("linux", "windows")
    py: list = dataclasses.field(default_factory=list)       # instead of [python, script]: an argv ("{python}", ...)
    timeout: float = 60


@dataclasses.dataclass
class Got:
    rc: int = 0
    out: str = ""
    err: str = ""
    tree: dict = dataclasses.field(default_factory=dict)


def tree_of(box, case):
    out = {}
    for d, dirs, files in os.walk(box):
        for n in sorted(dirs + files):
            p = os.path.join(d, n)
            rel = os.path.relpath(p, box)
            if any(glob.fnmatch.fnmatch(rel, g) for g in case.ignore) or "__pycache__" in rel:
                continue
            rel = case.norm(rel)
            if os.path.islink(p):
                out[rel] = "-> " + os.readlink(p)
            elif os.path.isdir(p):
                out[rel] = "folder"
            else:
                with open(p, "rb") as f:
                    b = f.read()
                x = "x " if os.access(p, os.X_OK) else ""
                try:
                    out[rel] = x + case.norm(b.decode("utf-8")) if len(b) < 1 << 20 else x + hashlib.sha256(b).hexdigest()
                except UnicodeDecodeError:
                    out[rel] = x + hashlib.sha256(b).hexdigest()
    return out


def run_one(case, rust, wine, top):
    box = os.path.join(top, "box")
    shutil.rmtree(box, ignore_errors=True)
    os.makedirs(box)
    case.setup(box)
    win = (lambda p: "Z:" + p.replace("/", "\\")) if wine else (lambda p: p)
    py = os.environ.get("WIN_PYTHON", "/home/user/winpy/python.exe") if wine else sys.executable
    vekta = os.environ.get("VEKTA_BIN") or os.path.join(REPO, "toolkit", "target", "debug", "vekta")
    fill = lambda s: s.replace("{box}", win(box)).replace("{repo}", win(REPO)).replace("{python}", win(py)) \
        .replace("{vekta}", win(vekta))  # noqa: E731
    if rust:
        argv = [win(vekta), case.tool]
    elif case.py:
        argv = [fill(a) for a in case.py]
    else:
        argv = [win(py), win(os.path.join(REPO, case.script))]
    argv += [fill(a) for a in case.args]
    home = os.path.join(box, "home")
    env = {"PATH": "/usr/bin:/bin", "HOME": home, "LANG": "C.UTF-8", "TZ": "UTC-3", "PYTHONDONTWRITEBYTECODE": "1",
           "VEKTA_ROOT": win(REPO), "TMPDIR": os.path.join(top, "tmp")}
    if wine:
        # Wine 9 aborts at start when TMPDIR is set; the menu builder would write into HOME (the box)
        tmp = env.pop("TMPDIR")
        env.update(TEMP=win(tmp), TMP=win(tmp), HOME=os.path.expanduser("~"),
                   WINEDLLOVERRIDES="winemenubuilder.exe=d", WINEPREFIX=os.environ.get("WINEPREFIX", "/home/user/wine64"), WINEDEBUG="-all", PYTHONUTF8="1",
                   USERPROFILE=win(home))
        argv = [WINE] + argv
    os.makedirs(os.path.join(top, "tmp"), exist_ok=True)
    env.update({k: fill(v) for k, v in case.env.items()})
    r = subprocess.run(argv, cwd=box, env=env, input=case.stdin.encode(), capture_output=True, timeout=case.timeout)
    text = lambda b: case.norm(b.decode("utf-8", "replace").replace("\r\n", "\n"))  # noqa: E731
    return Got(r.returncode, text(r.stdout), text(r.stderr), tree_of(box, case))


def check(case, wine):
    with tempfile.TemporaryDirectory(prefix="parity-") as top:
        try:
            a, b = run_one(case, False, wine, top), run_one(case, True, wine, top)
        except subprocess.TimeoutExpired as e:
            return [f"timeout: {e.cmd}"]
    # two programs that never ran are the same too: a signal, or Wine's own failure, is no result
    for g, who in ((a, "python"), (b, "rust")):
        if g.rc < 0 or g.rc == 134 or "free(): invalid" in g.err or "could not load kernel32" in g.err:
            return [f"{who} did not run: exit {g.rc}: {g.err[:200]}"]
        if "not yet implemented" in g.err or "panicked at" in g.err:
            return [f"{who} panicked: {g.err[:300]}"]
    bad = []
    for what in case.compare:
        x, y = getattr(a, what), getattr(b, what)
        if x == y:
            continue
        if what == "tree":
            x = "".join(f"{k}: {v}\n" for k, v in sorted(x.items()))
            y = "".join(f"{k}: {v}\n" for k, v in sorted(y.items()))
        d = difflib.unified_diff(str(x).splitlines(), str(y).splitlines(), f"python {what}", f"rust {what}", lineterm="", n=1)
        bad += list(d)[:40]
    return bad


def load(path):
    spec = importlib.util.spec_from_file_location(os.path.basename(path)[:-3], path)
    m = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = m
    spec.loader.exec_module(m)
    return m.CASES


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("-j", type=int, default=4)
    ap.add_argument("-k", default="", help="only cases whose name holds this")
    ap.add_argument("--wine", action="store_true")
    ap.add_argument("files", nargs="*")
    a = ap.parse_args()
    sys.path.insert(0, HERE)
    files = [os.path.join(HERE, f if f.endswith(".py") else f"case_{f}.py") for f in a.files] or \
        sorted(glob.glob(os.path.join(HERE, "case_*.py")))
    system = "windows" if a.wine else "linux"
    cases = [(os.path.basename(f)[5:-3], c) for f in files for c in load(f) if system in c.systems and a.k in c.name]
    bad = 0
    with concurrent.futures.ThreadPoolExecutor(a.j) as ex:
        for (f, c), r in zip(cases, ex.map(lambda x: check(x[1], a.wine), cases)):
            if r:
                bad += 1
                print(f"DIFFERENT {f}: {c.name}\n    " + "\n    ".join(r))
    print(f"parity ({system}): {len(cases) - bad} of {len(cases)} the same")
    return 1 if bad or not cases else 0


if __name__ == "__main__":
    sys.exit(main())
