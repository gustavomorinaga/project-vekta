#!/usr/bin/env python3
"""Host test for tools/upgrade-test.py with stand-in release folders: a small script plays firstrun.py, the launcher
and the game. A good update passes (exit 0) and its throwaway folder is gone; an update that loses the player's keys,
changes a setting, runs a step again for nothing, trusts a marker whose output is gone, uses this PC's toolchain,
never shows a frame in the menu, asks a question, or closes with an error code fails (exit 1) with that check named,
and leaves no process behind. A published archive that is not the one SHA256SUMS names is refused, --dry-run writes
and locks nothing, the menu is read from the log's own lines, and docs/INSTALL.md tells the player the command the
test uses. Linux only (a pty, /proc). No game data, no network, no display."""
import contextlib
import hashlib
import importlib.util
import io
import json
import os
import pathlib
import signal
import subprocess
import sys
import tarfile
import tempfile

ROOT = pathlib.Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location("upgrade_test", ROOT / "tools" / "upgrade-test.py")
up = importlib.util.module_from_spec(spec)
spec.loader.exec_module(up)
fails = 0


def check(cond, what):
    global fails
    if not cond:
        fails += 1
        print("FAIL:", what)


# ------------------------------------------------------------------------------------------------ the pure parts
def stats(*flips, level="-"):
    return "".join(f"[kz-stats] t=1s flips={n} queued=1 gap=16ms level={level}\n" for n in flips)


movie = "[kz-sail] descriptor 2: x-cell-fs://source:menu/frontendassets/campaign.avi -> Menu/FrontendAssets/Campaign.avi\n"
check(up.reached(stats(1, 2, 3) + movie + stats(4, 5, 6)) == "menu", "the menu: its movie, then frames")
check(up.reached(stats(1, 2, 3, 4)) == "", "frames before the menu's movie (the logos) are not the menu")
check(up.reached(movie + stats(4, 5)) == "" and up.reached(movie + stats(5, 5, 5)) == "",
      "a menu that shows no new frame was not reached")
check(up.reached(stats(7, 8, 9, level="Level_1")) == "level Level_1", "a level counts too")
files = {"tools/kzbuild.py": "1", "work/ps3recomp-patched/.patchset": "1", "port/kz1hd/native/jm.c": "1",
         "tools/psarc_ls.py": "1", "port/kz1hd/main.cpp": "1"}
check(up.changed_steps(files, dict(files, **{"port/kz1hd/main.cpp": "2"})) == set(), "main.cpp: only the compile")
check(up.changed_steps(files, dict(files, **{"port/kz1hd/native/new.c": "1"})) == {"lift"}, "a new native file: the lift")
check(up.changed_steps(files, dict(files, **{"work/ps3recomp-patched/.patchset": "2"})) == {"patch", "lift"},
      "another patch set: the patch and the lift")
check("--strip-components=1" in (ROOT / "docs" / "INSTALL.md").read_text(encoding="utf-8"),
      "docs/INSTALL.md gives the update command this test runs")

# --------------------------------------------------------------------------------------- the stand-in release folder
FAKE = r'''
import json, os, subprocess, sys
sys.path.insert(0, REPO + "/tools/release")
import install_record, sessions
root = os.path.dirname(os.path.abspath(__file__))
w = os.path.join(root, "work")
MODE = open(os.path.join(root, "MODE")).read()
version = open(os.path.join(root, "VERSION")).read().strip()


def put(rel, text, mode=0o644):
    p = os.path.join(w, *rel.split("/"))
    os.makedirs(os.path.dirname(p), exist_ok=True)
    with open(p, "w") as f:
        f.write(text)
    os.chmod(p, mode)


def build(steps):
    for s in steps:
        install_record.append(w, {"run": str(os.getpid()), "event": "done", "step": s, "version": version, "secs": 1})
    install_record.append(w, {"run": str(os.getpid()), "event": "end", "ok": True, "exit": 0})
    if "lift" in steps:
        put("lift/gen/a.cpp", "lifted")
        put(".firstrun/04-lift.done", "{}")
    put("build/CMakeCache.txt", "" if MODE == "toolchain" else "CMAKE_TOOLCHAIN_FILE=port/cmake/zig-linux.cmake")
    put("build/KZ1HD", GAME.replace("STEP", "0" if MODE == "no-menu" else "100"), 0o755)
    put("build-stamp.json", json.dumps({"version": version}))


GAME = """#!/bin/sh
trap 'echo "[kz] quitting (signal)"; exit 0' TERM
echo "[kz-sail] descriptor 2: x-cell-fs://source:menu/frontendassets/campaign.avi -> Campaign.avi"
i=100
while :; do i=$((i+STEP)); echo "[kz-stats] t=1s flips=$i queued=1 level=-"; sleep 0.05; done
"""
EVERY = ["check", "dlss", "compile", "data", "stamp"]
if sys.argv[1] == "install":
    put("prep/EBOOT", sys.argv[3])
    put("paths.env", "paths")
    build(EVERY + ["venv", "patch", "lift", "vfs"])
    sys.exit(0)
assert sys.stdin.isatty() and os.environ["HOME"].startswith(os.path.dirname(root)) and "KZ_LEAK" not in os.environ
if json.load(open(os.path.join(w, "build-stamp.json")))["version"] != version:
    cut = not os.path.exists(os.path.join(w, "lift", "gen", "a.cpp"))
    build(EVERY + (["lift"] if (cut and MODE != "marker") or MODE == "lift" else []))
if MODE == "keys":
    put("vfs/kz1hd_keys.ini", "the defaults")
with open(os.path.join(w, "vfs", "kz1hd_pc.ini"), "r+") as f:   # the game adds the options the file lacks
    text = f.read().replace("fps_limit=60", "fps_limit=30") if MODE == "settings" else f.read()
    f.seek(0)
    f.write("aim=toggle\n" + text.replace("aim=toggle\n", ""))
if MODE == "asks":
    input("Make a support package now? [y/N] ")
sess = sessions.begin(w, version, "zip")
with open(os.path.join(w, "play.log"), "wb") as out:
    rc = subprocess.run([os.path.join(w, "build", "KZ1HD"), "EBOOT"], stdout=out).returncode
rc = 3 if MODE == "exit" else rc
sessions.finish(w, sess, rc, 1, "quit", [], "", {})
sys.exit(rc)
'''


def archive(path, version, mode="good"):
    d = pathlib.Path(path).parent / f"src-{version}-{mode}"
    files = {"VERSION": version + "\n", "MODE": mode, "fake.py": f"REPO = {str(ROOT)!r}\n" + FAKE,
             "project-vekta": f'#!/bin/sh\nexec "{sys.executable}" "$(dirname "$(readlink -f "$0")")/fake.py" play\n',
             "scripts/prepare.sh": f'exec "{sys.executable}" "$(dirname "$0")/../fake.py" install "$@"\n',
             "tools/kzbuild.py": "same", "port/kz1hd/main.cpp": version}
    m = [{"path": p, "sha256": hashlib.sha256(t.encode()).hexdigest()} for p, t in files.items()]
    files["manifest.json"] = json.dumps({"version": version, "files": m})
    for p, t in files.items():
        (d / p).parent.mkdir(parents=True, exist_ok=True)
        (d / p).write_text(t, encoding="utf-8")
    (d / "project-vekta").chmod(0o755)
    with tarfile.open(path, "w:xz") as t:
        t.add(d, f"project-vekta-{version}-linux")
    return str(path)


def run(*argv):
    out = io.StringIO()
    with contextlib.redirect_stdout(out), contextlib.redirect_stderr(out):
        rc = up.main([str(a) for a in argv])
    return rc, out.getvalue()


up.MIN_FREE, up.POLL, up.QUIT_WAIT = 0, 0.05, 20
os.environ.update(DISPLAY=":none", KZ_LEAK="1")
with tempfile.TemporaryDirectory() as t:
    t = pathlib.Path(os.path.realpath(t))
    copy = t / "copy.iso"
    copy.write_text("a copy")
    old = archive(t / "old.tar.xz", "1.0.0")
    base = ["--from", old, "--copy", copy, "--locks", t / "locks"]

    rc, text = run(*base, "--to", t / "new.tar.xz", "--out", t / "dry", "--dry-run")
    check(rc == 0 and "--strip-components=1" in text and not (t / "dry").exists() and not (t / "locks").exists(),
          f"--dry-run prints the plan, writes and locks nothing: {rc} {text}")
    rc, text = run(*base, "--to", t / "none.tar.xz", "--out", t / "none")
    check(rc == 2 and "not there" in text and not (t / "none").exists(), f"a missing archive is refused: {rc} {text}")

    rc, text = run(*base, "--to", archive(t / "new.tar.xz", "1.0.1"), "--out", t / "good")
    check(rc == 0 and "\nPASS: " in text and "FAIL" not in text, f"a good update passes: {rc}\n{text}")
    check(not (t / "good" / up.matrix.HOSTILE).exists() and (t / "good" / "update" / "play.log").is_file() and
          (t / "good" / "trap" / "play.log").is_file() and "PASS" in (t / "good" / "summary.txt").read_text(),
          "the install is deleted, the logs and the summary stay")
    rc, text = run(*base, "--to", old, "--out", t / "same")
    check(rc == 1 and "FAIL the version changes" in text, f"the same version twice fails: {rc}\n{text}")
    for mode, said in (("keys", "no setting changed: kz1hd_keys.ini"),
                       ("settings", "no setting changed: kz1hd_pc.ini"),
                       ("lift", "FAIL update: only the needed steps ran"),
                       ("marker", "FAIL trap: only the needed steps ran"),
                       ("toolchain", "FAIL update: built with the folder's own toolchain"),
                       ("exit", "FAIL update: the game closed cleanly"),
                       ("asks", "FAIL the launcher asked a question"),
                       ("no-menu", "FAIL the game did not reach the menu")):
        up.MENU_WAIT = 2 if mode == "no-menu" else 60
        rc, text = run(*base, "--to", archive(t / f"{mode}.tar.xz", "1.0.1", mode), "--out", t / mode)
        check(rc == 1 and said in text and "\nFAIL: " in text, f"{mode}: fails and says so: {rc}\n{text}")
    up.MENU_WAIT, rmtree = 60, up.shutil.rmtree

    def signalled(*a, **kw):
        os.kill(os.getpid(), signal.SIGTERM)
        rmtree(*a, **kw)
    up.shutil.rmtree = signalled
    try:
        rc, text = run(*base, "--to", t / "new.tar.xz", "--out", t / "signal")
    finally:
        up.shutil.rmtree = rmtree
    check(rc == 0 and not (t / "signal" / up.matrix.HOSTILE).exists(), f"a signal does not cut the cleanup short: {rc}")
    check(up.processes(str(t)) == {}, f"no process is left: {up.processes(str(t))}")

    # someone looking at the folder while the test runs (a shell in it, a log open) is not a process of the test's
    for home, ours in ((t / "home", True), (t.parent / "elsewhere", False)):
        looker = subprocess.Popen(["sleep", "60"], cwd=t, env={"PATH": os.environ["PATH"], "HOME": str(home)})
        check((looker.pid in up.processes(str(t))) == ours, f"HOME {home}: ours {ours}")
        looker.kill()
        looker.wait()

    # both locks or none: with bench.lock busy, build.lock is let go
    import fcntl
    with open(t / "locks" / "bench.lock", "a") as busy, open(t / "locks" / "build.lock", "a") as free:
        fcntl.flock(busy, fcntl.LOCK_EX)
        up.LOCK_WAIT = 1
        try:
            with up.locks(str(t / "locks"), lambda s: None):
                check(False, "a busy bench.lock is waited for")
        except up.Stop as e:
            check("not free within 1 s" in str(e), f"the wait for the locks ends: {e}")
        fcntl.flock(free, fcntl.LOCK_EX | fcntl.LOCK_NB)   # raises when the test still held it

    # the published archive against its SHA256SUMS
    name = up.release_check.files("0.9.0")[-1]
    data = {name: b"archive", "SHA256SUMS": f"{hashlib.sha256(b'archive').hexdigest()}  {name}\n".encode()}

    def opener(url):
        return contextlib.closing(io.BytesIO(data[url.rsplit("/", 1)[-1]]))
    p = up.published("0.9.0", str(t / "dl"), opener)
    check(pathlib.Path(p).read_bytes() == b"archive", "the published archive is downloaded and checked")
    data[name] = b"another"
    pathlib.Path(p).unlink()
    try:
        up.published("0.9.0", str(t / "dl"), opener)
        check(False, "an archive that SHA256SUMS does not name is refused")
    except ValueError:
        pass

p = subprocess.run([sys.executable, str(ROOT / "tools" / "upgrade-test.py"), "--help"], capture_output=True, text=True)
check(p.returncode == 0 and "--from" in p.stdout, "it runs as a program")
print("test_upgrade_test:", "ok" if not fails else f"{fails} failed")
sys.exit(1 if fails else 0)
