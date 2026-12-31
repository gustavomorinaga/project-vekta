#!/usr/bin/env python3
"""The update over the previous version, as a Linux player does it: the previous release installed from a player's copy
in a throwaway folder, the new release unpacked over it as docs/INSTALL.md says, and the new release's own launcher
left to rebuild and to start the game, up to the menu. Needs a copy of the game, a GPU and a display.

    tools/upgrade-test.py --to NEW-linux.tar.xz --copy PATH [--rap FILE] [--from VERSION|OLD-linux.tar.xz]
                          [--out DIR] [--locks DIR] [--keep] [--dry-run]

--from: a published version (default: the last one, PREVIOUS below), whose Linux folder is downloaded from the
project's GitHub release and checked against its SHA256SUMS, or an archive on this PC. --to: the new version's
archive (tools/release/assemble_payload.py --platform linux --tar, from a tree whose VERSION is another one).

What it does, in OUT/<folder with a space and an accent>, with a HOME and XDG folders of its own:
  1. install  the previous archive unpacked; its scripts/prepare.sh --copy PATH builds it (no window). Then a small
              stand-in save, a settings file and a key map are put where the game keeps them.
  2. update   the new archive unpacked over it; ./project-vekta started with no arguments in a terminal of its own (a
              pty). It has to see the old build, make the new one and start the game by itself: this test never starts
              the game. When play.log shows the menu (or a level) with frames being shown, the game gets SIGTERM (it
              quits as when its window is closed) and the launcher's exit code is read.
  3. trap     a marker left from an earlier run that is no longer true: the lift's marker stays, one lifted source is
              deleted and the build's stamp says the previous version again. The launcher has to translate the code
              again, not trust the marker, and reach the menu.
After 2 and 3: the version changed; the save, the keys and the saved file paths are the same byte for byte, and every
line of the settings file is still there (the game writes the options a file lacks into it at start, pcoptions.cpp);
the prepared copy of the game was not made again; only the steps whose inputs differ between the two archives ran
(STEP_INPUTS); the build used the folder's own toolchain; the session ended as a quit, exit 0.

It holds work/build.lock and work/bench.lock of the main checkout (or of --locks DIR) while the previous version
installs (its last step starts the game with no window) and while the launcher runs, waits for them at most LOCK_WAIT
each time, and gives every other wait a limit too. The logs of each part go to OUT/<part>/; the install folder is
deleted at the end, unless --keep. A copy that is a disc image or a package makes the previous version download the
official RPCS3, as it does for a player. No sound (SDL_AUDIODRIVER=dummy, unless set). --dry-run prints the plan and
runs, downloads and locks nothing.
Exit 0 = PASS, 1 = FAIL, 2 = bad arguments or not started (space, archives). Standard library only; Linux only.
"""
import argparse
import contextlib
import datetime
import hashlib
import importlib.util
import json
import os
import pty
import re
import shlex
import shutil
import signal
import subprocess
import sys
import tarfile
import threading
import time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(ROOT, "tools", "release"))
import fetch_toolchain  # noqa: E402
import install_record  # noqa: E402
import release_check  # noqa: E402
import sessions  # noqa: E402

_spec = importlib.util.spec_from_file_location("install_matrix", os.path.join(ROOT, "tools", "install-matrix.py"))
matrix = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(matrix)   # its folder name (HOSTILE), its lock and its signal handling

PREVIOUS = "0.9.0"
RELEASES = "https://github.com/gustavomorinaga/project-vekta/releases/download"
JOBS = 4
MIN_FREE = 25 << 30         # bytes free before it starts: a disc image's install asks for about 10 GB (docs/INSTALL.md)
LOCK_WAIT = 4 * 3600        # seconds, for each lock
BUILD_WAIT = 3600           # the previous version's install; the launcher's rebuild up to the game's start
MENU_WAIT = 300             # the game's start to the menu
QUIT_WAIT = 60              # SIGTERM to the launcher's end
POLL = 1.0
# Where the game keeps the player's files (launch.py PLAYER_FILES), under work/vfs. Stand-ins in the game's own form:
# the save is in a folder of its own, which the game never opens.
PLAYER = {
    "gamedata/dev_hdd0/home/00000001/savedata/UPGRADE-TEST/SAVE.DAT": bytes(range(256)) * 64,
    "gamedata/dev_hdd0/home/00000001/savedata/UPGRADE-TEST/PARAM.TXT": b"stand-in save of tools/upgrade-test.py\n",
    "translations/upgrade-test/pack.ini": b"name = Upgrade test\n",
    "translations/upgrade-test/text.tsv": b"$PauseMenu.Resume\tStand-in\n",
    "kz1hd_pc.ini": b"display=window\nfps_limit=60\nintro=off\noverlay=off\nresolution=1280x720\nsprint=toggle\n",
    "kz1hd_keys.ini": b"# key map of tools/upgrade-test.py\nLS_UP = W\nLS_DOWN = S\nLS_LEFT = A\nLS_RIGHT = D\n"
                      b"CROSS = F, Return\nCIRCLE = Backspace\nSTART = Escape\nR1 = MouseLeft\n"
                      b"WEAPON1 = 1\nWEAPON2 = 2\nWEAPON3 = 3\n",
}
# firstrun.py's steps with a marker, and the files of the archive each reads (Ctx.part): such a step runs again when,
# and only when, one of them differs between the two archives.
PATCH = ("tools/kzbuild.py", "work/ps3recomp-patched/.patchset")
STEP_INPUTS = {
    "venv": (),
    "patch": PATCH,
    "lift": PATCH + ("tools/extract_spu_modules.py", "re/function_seeds.txt", "re/eu/", "tools/edition_map.py",
                     "port/kz1hd/native/", "port/kz1hd/native_ppu/"),
    "vfs": ("tools/kzbuild.py", "tools/psarc_ls.py"),
}
EVERY_RUN = {"check", "dlss", "compile", "data", "stamp"}
# The Trilogy disc's archive is made by the first install's last step, after the vfs step's marker was written, so the
# next run makes the folder of links once more (seconds): not a fault of the update.
MAY_RUN = {"vfs"}
MENU = re.compile(r"\[kz-sail\] .*menu/frontendassets/", re.I)   # the main menu's background movie
STATS = re.compile(r"\[kz-stats\] .*\bflips=(\d+) .*\blevel=(\S+)")
ASKED = re.compile(r"\[[yY]/[nN]\]\s*$")


class Stop(Exception):
    """The test cannot go on: the message is the failed check."""


def reached(log):
    """"menu", "level NAME" or "" from play.log's text: the last three [kz-stats] lines (2 s apart), after the menu's
    movie was opened or in one level, each with more frames shown than the one before."""
    m = MENU.search(log)
    stats = [(x.start(), int(x.group(1)), x.group(2)) for x in STATS.finditer(log)][-3:]
    if len(stats) < 3 or not stats[0][1] < stats[1][1] < stats[2][1]:
        return ""
    if stats[0][2] != "-" and len({s[2] for s in stats}) == 1:
        return f"level {stats[0][2]}"
    return "menu" if m and m.start() < stats[0][0] else ""


def manifest(root):
    with open(os.path.join(root, "manifest.json"), encoding="utf-8") as f:
        m = json.load(f)
    return m["version"], {e["path"]: e["sha256"] for e in m["files"]}


def changed_steps(old, new):
    """The marked steps whose inputs differ between two manifests' files."""
    def part(files, want):
        return {p: h for p, h in files.items() if any(p == w or (w.endswith("/") and p.startswith(w)) for w in want)}
    return {s for s, want in STEP_INPUTS.items() if part(old, want) != part(new, want)}


def digest(path):
    try:
        with open(path, "rb") as f:
            return hashlib.sha256(f.read()).hexdigest()
    except OSError:
        return None


def prepared(root):
    """{file: (inode, size, mtime)} of the prepared copy of the game (work/prep): the same when it was left alone."""
    out = {}
    for d, _, files in os.walk(os.path.join(root, "work", "prep")):
        for f in files:
            st = os.lstat(os.path.join(d, f))
            out[os.path.relpath(os.path.join(d, f), root)] = (st.st_ino, st.st_size, st.st_mtime_ns)
    return out


def processes(folder):
    """{pid: argv} of the processes this test started: those whose HOME is in the throwaway folder (Test.env). Someone
    reading a log there, or a shell in it, is not one."""
    out = {}
    for pid in filter(str.isdigit, os.listdir("/proc")):
        try:
            with open(f"/proc/{pid}/cmdline", "rb") as f:
                argv = [os.fsdecode(a) for a in f.read().split(b"\0")]
            with open(f"/proc/{pid}/environ", "rb") as f:
                env = f.read().split(b"\0")
        except OSError:
            continue
        if any(v.startswith(b"HOME=" + os.fsencode(folder) + b"/") for v in env):
            out[int(pid)] = argv
    return out


@contextlib.contextmanager
def locks(folder, say):
    """work/build.lock and work/bench.lock, both or none: while one is busy the other is let go, so nobody waits for
    a lock this test holds idle. Stop when they were not free within LOCK_WAIT."""
    import fcntl

    def late(_sig, _frame):
        raise Stop(f"the locks in {folder} were not free within {LOCK_WAIT} s")
    before = signal.signal(signal.SIGALRM, late)
    first, second = held = [open(os.path.join(folder, n), "a") for n in ("build.lock", "bench.lock")]
    try:
        say("waiting for build.lock and bench.lock")
        signal.alarm(LOCK_WAIT)
        while True:
            fcntl.flock(first, fcntl.LOCK_EX)
            try:
                fcntl.flock(second, fcntl.LOCK_EX | fcntl.LOCK_NB)
                break
            except BlockingIOError:
                fcntl.flock(first, fcntl.LOCK_UN)
                first, second = second, first
        signal.alarm(0)
        say("locks held")
        yield
    finally:
        signal.alarm(0)
        signal.signal(signal.SIGALRM, before)
        for f in held:
            f.close()


def lost_files(vfs):
    """The PLAYER files that did not survive: changed at all, or, for the settings, with a line of the player's gone."""
    lost = []
    for rel, data in PLAYER.items():
        try:
            with open(os.path.join(vfs, *rel.split("/")), "rb") as f:
                now = f.read()
        except OSError:
            now = b""
        if not (set(data.splitlines()) <= set(now.splitlines()) if rel == "kz1hd_pc.ini" else now == data):
            lost.append(rel)
    return lost


class Test:
    def __init__(self, a, say=print):
        self.a, self.say, self.rows = a, say, []
        self.top = os.path.join(a.out, matrix.HOSTILE)   # the throwaway folder: the install and its HOME
        self.root = ""

    def check(self, ok, what, detail=""):
        self.rows.append((bool(ok), what))
        self.say(f"{'ok  ' if ok else 'FAIL'} {what}" + (f": {detail}" if detail and not ok else ""))
        return bool(ok)

    def env(self):
        """A player's environment: nothing of this shell's but the display, and folders of its own."""
        home = os.path.join(self.top, "home")
        e = {k: os.environ[k] for k in ("DISPLAY", "WAYLAND_DISPLAY", "XAUTHORITY", "XDG_RUNTIME_DIR", "LANG")
             if k in os.environ}
        e.update(PATH="/usr/bin:/bin", HOME=home, TERM="xterm", KZ_JOBS=str(JOBS),
                 SDL_AUDIODRIVER=os.environ.get("SDL_AUDIODRIVER", "dummy"))
        for var, rel in (("DATA", ".local/share"), ("CONFIG", ".config"), ("CACHE", ".cache"), ("STATE", ".local/state")):
            e[f"XDG_{var}_HOME"] = os.path.join(home, rel)
            os.makedirs(e[f"XDG_{var}_HOME"], exist_ok=True)
        return e

    def untar(self, archive, *more):
        r = subprocess.run(["tar", "-xf", archive, *more], capture_output=True, text=True, timeout=BUILD_WAIT)
        if r.returncode:
            raise Stop(f"tar could not unpack {os.path.basename(archive)}: {r.stderr.strip()[-300:]}")

    def stop_all(self):
        for _ in range(20):
            left = processes(self.top)
            if not left:
                return
            for pid in left:
                with contextlib.suppress(OSError):
                    os.kill(pid, signal.SIGKILL)
            time.sleep(0.25)

    def keep_logs(self, part):
        """The part's logs, out of the throwaway folder: OUT/<part>/."""
        dst, w = os.path.join(self.a.out, part), os.path.join(self.root, "work")
        os.makedirs(dst, exist_ok=True)
        for rel in ("play.log", "install-record.jsonl", "build-stamp.json", "logs", "crash"):
            src = os.path.join(w, rel)
            if os.path.isdir(src):
                shutil.copytree(src, os.path.join(dst, rel), dirs_exist_ok=True)
            elif os.path.isfile(src):
                shutil.copy2(src, dst)

    # ------------------------------------------------------------------------------------------------- the parts
    def install(self, old):
        os.makedirs(self.top)
        self.untar(old, "-C", self.top)
        self.root = os.path.join(self.top, next(n for n in os.listdir(self.top) if n != "home"))
        argv = ["sh", os.path.join(self.root, "scripts", "prepare.sh"), "--copy", self.a.copy]
        argv += ["--rap", self.a.rap] if self.a.rap else []
        self.say("$ " + shlex.join(argv))
        with open(os.path.join(self.a.out, "install.out"), "wb") as out:
            try:
                rc = subprocess.run(argv, cwd=self.root, env=self.env(), stdin=subprocess.DEVNULL, stdout=out,
                                    stderr=subprocess.STDOUT, timeout=BUILD_WAIT).returncode
            except subprocess.TimeoutExpired:
                raise Stop(f"the previous version was not installed within {BUILD_WAIT} s") from None
        version, _ = manifest(self.root)
        if not self.check(rc == 0 and self.stamp().get("version") == version, f"the previous version ({version}) installs",
                          f"exit {rc}, see install.out"):
            raise Stop("nothing to update")
        for rel, data in PLAYER.items():
            p = os.path.join(self.root, "work", "vfs", *rel.split("/"))
            os.makedirs(os.path.dirname(p), exist_ok=True)
            with open(p, "wb") as f:
                f.write(data)

    def stamp(self):
        try:
            with open(os.path.join(self.root, "work", "build-stamp.json"), encoding="utf-8") as f:
                return json.load(f)
        except (OSError, ValueError):
            return {}

    def launcher(self, part):
        """./project-vekta in a terminal of its own, up to the menu and the game's quit: its exit code."""
        game = os.path.join(self.root, "work", "build", "KZ1HD")
        log = os.path.join(self.root, "work", "play.log")
        self.say("$ ./project-vekta")
        master, slave = pty.openpty()
        tail = bytearray()
        p = subprocess.Popen(["./project-vekta"], cwd=self.root, env=self.env(), stdin=slave, stdout=slave, stderr=slave,
                             start_new_session=True)
        os.close(slave)

        def drain():
            with open(os.path.join(self.a.out, f"{part}.out"), "wb") as out, contextlib.suppress(OSError):
                while data := os.read(master, 4096):   # EIO when the launcher's end closed the terminal
                    out.write(data)
                    out.flush()
                    tail.extend(data)
                    del tail[:-200]
        reader = threading.Thread(target=drain, daemon=True)
        reader.start()
        try:
            t0, started, where = time.monotonic(), None, ""
            while not where:
                if p.poll() is not None:
                    raise Stop(f"the launcher ended (exit {p.returncode}) before the menu, see {part}.out")
                now = time.monotonic()
                pids = [pid for pid, argv in processes(self.top).items() if game in argv[:2]]
                if pids:
                    started = started or now
                    with contextlib.suppress(OSError), open(log, encoding="utf-8", errors="replace") as f:
                        where = reached(f.read())
                if ASKED.search(tail.decode("utf-8", "replace")):
                    raise Stop(f"the launcher asked a question instead of starting the game, see {part}.out")
                if started and now - started > MENU_WAIT:
                    raise Stop(f"the game did not reach the menu within {MENU_WAIT} s, see {part}/play.log")
                if not started and now - t0 > BUILD_WAIT:
                    raise Stop(f"the launcher did not start the game within {BUILD_WAIT} s, see {part}.out")
                time.sleep(POLL)
            self.check(True, f"{part}: the launcher built and started the game, which reached the {where} "
                             f"({int(started - t0)} s to the start, {int(time.monotonic() - started)} s more)")
            for pid in pids:
                os.kill(pid, signal.SIGTERM)
            try:
                return p.wait(QUIT_WAIT)
            except subprocess.TimeoutExpired:
                raise Stop(f"the launcher did not end within {QUIT_WAIT} s of the game's SIGTERM") from None
        finally:
            self.stop_all()
            p.wait(QUIT_WAIT)
            reader.join(5)
            os.close(master)
            self.keep_logs(part)

    def started(self, part, need, prep, paths, old_program):
        """The launcher's run and every check after it. need: the marked steps that have to run."""
        version, _ = manifest(self.root)
        rc = self.launcher(part)
        w = os.path.join(self.root, "work")
        last = (sessions.read_journal(w) or [{}])[-1]
        self.check(rc == 0 and last.get("exit") == 0 and last.get("kind") == "quit" and last.get("version") == version,
                   f"{part}: the game closed cleanly, exit 0", f"launcher exit {rc}, session {last}")
        run = (install_record.runs(install_record.read(w)) or [{"steps": [], "ok": False}])[-1]
        ran = {n for n, _ in run["steps"]}
        self.check(self.stamp().get("version") == version and run["ok"] and run.get("version") == version,
                   f"{part}: the build is version {version}", f"stamp {self.stamp().get('version')}, record {run}")
        self.check(need | EVERY_RUN <= ran <= need | EVERY_RUN | MAY_RUN,
                   f"{part}: only the needed steps ran ({', '.join(sorted(need)) or 'none'} beside those of every run)",
                   f"ran {sorted(ran)}")
        self.check(prepared(self.root) == prep, f"{part}: the prepared copy of the game was not made again")
        cache = ""
        with contextlib.suppress(OSError), open(os.path.join(w, "build", "CMakeCache.txt"), encoding="utf-8") as f:
            cache = f.read()
        self.check("zig-linux.cmake" in cache and not os.path.exists(os.path.join(w, "venv")),
                   f"{part}: built with the folder's own toolchain, not this PC's")
        self.check(self.program() not in (None, old_program), f"{part}: the program is a new one")
        lost = lost_files(os.path.join(w, "vfs"))
        self.check(not lost, f"{part}: the save and the keys are the same byte for byte, and no setting changed",
                   ", ".join(lost))
        self.check(digest(os.path.join(w, "paths.env")) == paths, f"{part}: the saved file paths are the same")

    def program(self):
        with contextlib.suppress(OSError):
            return os.stat(os.path.join(self.root, "work", "build", "KZ1HD")).st_mtime_ns
        return None

    def update(self, new):
        old_version, old_files = manifest(self.root)
        prep, paths, program = prepared(self.root), digest(os.path.join(self.root, "work", "paths.env")), self.program()
        self.untar(new, "-C", self.root, "--strip-components=1")   # as docs/INSTALL.md says
        version, files = manifest(self.root)
        if not self.check(version != old_version, f"the version changes: {old_version} to {version}"):
            raise Stop("both archives are the same version: the launcher has nothing to rebuild")
        self.started("update", changed_steps(old_files, files), prep, paths, program)
        return old_version

    def trap(self, old_version):
        gen = os.path.join(self.root, "work", "lift", "gen")
        cut = next((n for n in sorted(os.listdir(gen)) if n.endswith(".cpp")), None)
        marks = os.path.join(self.root, "work", ".firstrun")
        if not cut or not any(n.endswith("-lift.done") for n in os.listdir(marks)):
            raise Stop("trap: no lifted source or no marker of the lift to set it with")
        os.remove(os.path.join(gen, cut))
        stamp = dict(self.stamp(), version=old_version)
        with open(os.path.join(self.root, "work", "build-stamp.json"), "w", encoding="utf-8") as f:
            json.dump(stamp, f)
        self.say(f"trap: {cut} deleted under a marker that says the lift is done; the stamp says {old_version}")
        self.started("trap", {"lift"}, prepared(self.root), digest(os.path.join(self.root, "work", "paths.env")),
                     self.program())
        self.check(os.path.isfile(os.path.join(gen, cut)), "trap: the deleted source is there again")

    def run(self, old, new):
        try:
            with locks(self.a.locks, self.say):
                self.install(old)
            with locks(self.a.locks, self.say):
                old_version = self.update(new)
            with locks(self.a.locks, self.say):
                self.trap(old_version)
        except Stop as e:
            self.check(False, str(e))
        except (OSError, ValueError, KeyError, subprocess.SubprocessError) as e:
            self.check(False, f"stopped on an error: {type(e).__name__}: {e}")
        except KeyboardInterrupt:
            self.check(False, "stopped before the end")
        finally:
            for sig in (signal.SIGTERM, signal.SIGHUP):   # a second one must not cut the cleanup short
                signal.signal(sig, signal.SIG_IGN)
            self.stop_all()
            if self.root:
                self.keep_logs("last")
            if not self.a.keep:
                shutil.rmtree(self.top, ignore_errors=True)
        bad = sum(not ok for ok, _ in self.rows)
        text = "\n".join(f"{'ok  ' if ok else 'FAIL'} {what}" for ok, what in self.rows)
        text += f"\n{'FAIL' if bad else 'PASS'}: {len(self.rows) - bad} of {len(self.rows)} checks passed\n"
        with open(os.path.join(self.a.out, "summary.txt"), "w", encoding="utf-8") as f:
            f.write(text)
        self.say("\n" + text + f"logs: {self.a.out}" + (f"; the install: {self.root}" if self.a.keep else ""))
        return 1 if bad else 0


def published(version, folder, opener=fetch_toolchain.open_url):
    """The published Linux folder of a version, checked against its release's SHA256SUMS; ValueError when it differs."""
    name = release_check.files(version)[-1]
    os.makedirs(folder, exist_ok=True)
    sums, path = os.path.join(folder, f"SHA256SUMS-{version}"), os.path.join(folder, name)
    fetch_toolchain.download(f"{RELEASES}/v{version}/SHA256SUMS", sums, opener)
    want = release_check.parse_sums(sums).get(name)
    if not os.path.isfile(path) or release_check.sha256_file(path) != want:
        fetch_toolchain.download(f"{RELEASES}/v{version}/{name}", path, opener)
    if release_check.sha256_file(path) != want:
        raise ValueError(f"{name} is not the file its release's SHA256SUMS names")
    return path


def archive_version(path):
    """The version a Linux folder's archive carries (its VERSION file)."""
    with tarfile.open(path) as t:
        for m in t:
            if m.name.count("/") == 1 and m.name.endswith("/VERSION"):
                return t.extractfile(m).read().decode().strip()
    raise ValueError(f"{path} is not a Linux release folder (no VERSION)")


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--from", dest="old", default=PREVIOUS, metavar="VERSION|FILE",
                    help=f"the previous version: a published one (downloaded) or an archive (default {PREVIOUS})")
    ap.add_argument("--to", required=True, metavar="FILE", help="the new version's Linux archive")
    ap.add_argument("--copy", required=True, metavar="PATH", help="a player's copy of the game (only read)")
    ap.add_argument("--rap", metavar="FILE", help="with --copy: the .rap of a PlayStation Store package")
    ap.add_argument("--out", metavar="DIR", help="a new folder for the install and the logs (default "
                                                 "work/upgrade-test/<time>)")
    ap.add_argument("--locks", metavar="DIR", default=os.path.dirname(matrix.default_lock()),
                    help="the folder of build.lock and bench.lock (default: the main checkout's work)")
    ap.add_argument("--keep", action="store_true", help="keep the install folder")
    ap.add_argument("--dry-run", action="store_true", help="print the plan; run, download and lock nothing")
    a = ap.parse_args(argv)
    a.out = os.path.realpath(a.out or os.path.join(ROOT, "work", "upgrade-test",
                                                  datetime.datetime.now().strftime("%Y%m%d-%H%M%S")))
    a.to, a.copy, a.rap = os.path.abspath(a.to), os.path.abspath(a.copy), a.rap and os.path.abspath(a.rap)
    fetch = re.fullmatch(r"\d+\.\d+\.\d+", a.old)
    if a.dry_run:
        source = f"{RELEASES}/v{a.old}/{release_check.files(a.old)[-1]} (and SHA256SUMS)" if fetch else a.old
        print("\n".join([
            "upgrade test (dry run)",
            f"previous: {source}",
            f"new:      {a.to}",
            f"copy:     {a.copy}" + (f", licence {a.rap}" if a.rap else ""),
            f"folder:   {os.path.join(a.out, matrix.HOSTILE)}, HOME in it, KZ_JOBS={JOBS}",
            f"locks:    {os.path.join(a.locks, 'build.lock')} and bench.lock, for each part, {LOCK_WAIT} s at most",
            f"1. install: tar -xf PREVIOUS; scripts/prepare.sh --copy COPY (at most {BUILD_WAIT} s); a save, "
            "settings and keys",
            "2. update:  tar -xf NEW -C FOLDER --strip-components=1; ./project-vekta builds and starts the game "
            f"(at most {BUILD_WAIT} s, then {MENU_WAIT} s to the menu); SIGTERM to the game ({QUIT_WAIT} s)",
            "3. trap:    a lifted source deleted under the lift's marker, the stamp of the previous version; "
            "./project-vekta again"]))
        return 0
    try:
        for p in filter(None, (a.to, a.copy, a.rap, None if fetch else a.old)):
            if not os.path.exists(p):
                raise ValueError(f"not there: {p}")
        if os.path.exists(a.out):
            raise ValueError(f"--out {a.out} is there already: give a new folder")
        if not (os.environ.get("DISPLAY") or os.environ.get("WAYLAND_DISPLAY")):
            raise ValueError("no display: the launcher opens the game's window")
        os.makedirs(a.out)
        os.makedirs(a.locks, exist_ok=True)
        free = shutil.disk_usage(a.out).free
        if free < MIN_FREE:
            raise ValueError(f"{free >> 30} GB free in {a.out}, {MIN_FREE >> 30} needed")
        old = published(a.old, os.path.join(ROOT, "work", "upgrade-test", "downloads")) if fetch else \
            os.path.abspath(a.old)
        print(f"upgrade test: {archive_version(old)} to {archive_version(a.to)}, in {a.out}", flush=True)
    except (OSError, ValueError, tarfile.TarError) as e:
        print(f"upgrade-test: {e}", file=sys.stderr)
        return 2
    matrix.on_signals()
    return Test(a, say=lambda s: print(s, flush=True)).run(old, a.to)


if __name__ == "__main__":
    sys.exit(main())
