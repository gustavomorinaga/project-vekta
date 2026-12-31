"""support.rs against tools/release/support.py, through a door of the debug build: both read a list of calls from stdin
and print each answer; for a package, every name and text in the zip."""
import json
import os

from case_install_record import BAD, GOOD, OPEN
from case_sessions import journal, norm, write
from case_symbols import elf, pe
from parity import Case

DRIVER = r"""
import json, os, sys, zipfile
repo = sys.argv[1]
sys.path[:0] = [repo + "/tools/release", repo + "/tools"]
import firstrun, platform, socket
import support as S
real = socket.gethostname
def call(name, *a):
    if name == "platform":
        return platform.platform()
    if name == "host":
        return real()
    if name == "event_blocks":
        return S.event_blocks(a[0], lambda b: a[1] in b)
    if name == "linux_kernel":
        files, notes = S.linux_kernel(lambda *_, **k: a[0])
        return [[list(f) for f in files.items()], notes]
    if name == "windows_events":
        files, notes = S.windows_events(lambda argv, **k: a[argv[2] == "System"])
        return [[list(f) for f in files.items()], notes]
    if name == "trim":
        t = dict(a[0])
        return [S.trim(t, a[1]), [list(x) for x in t.items()]]
    if name == "build":
        root, data, out, note, o = a
        kw = {}
        if o.get("cap"):
            kw["cap"] = o["cap"]
        socket.gethostname = (lambda: o["host"]) if o.get("host") is not None else real
        system = (lambda: o["system"]) if o.get("system") else None
        dest, skipped = S.build(root, data, out, firstrun.redactor(), "20261123-000000", note=note, system=system,
                                exe=o.get("exe"), **kw)
        files = []
        if dest:
            with zipfile.ZipFile(dest) as z:
                files = [[i.filename, i.compress_type == 8, z.read(i).decode()] for i in z.infolist()]
        return [dest, skipped, files]
    return getattr(S, name)(*a)
for c in json.load(sys.stdin):
    try:
        r = call(*c)
    except OSError as e:
        r = [type(e).__name__, str(e)]
    print(json.dumps(r))
"""


def case(name, calls, setup=lambda box: None, **kw):
    return Case(name, "x-support", "", [], setup, stdin=json.dumps(calls), norm=norm, ignore=("*.zip",),
                py=["{python}", "-c", DRIVER, "{repo}"], **kw)


NOTHING = [{}, []]
HOST = "Müller-PC"


def install(d, home="home"):
    """An install in the home folder with everything a package takes, and things it must not take."""
    h = os.path.join(d, home)
    app = f"{home}/app"
    put = lambda n, b, t=None: write(d, f"{app}/{n}", b, t)  # noqa: E731
    put("VERSION", "9.8.7\n")
    put("work/play.log", f"[kz] Project Vekta 9.8.7 (patch set 55c305b52dd2f64e, ps3recomp ae92407)\r\n[kz-sys] os: Linux 6.1 \r\n"
        "[kz-sys] gpu: AMD Radeon RX 6600\n[kz-sys] gpu: second\n[kz-sys] driver: \n[kz-sys] started-by: zip\n"
        f"[RSX vulkan] using device 0: AMD (RADV)\n[RSX vulkan] driver: Mesa 24.0 \nx [kz-sys] no: x\n[kz-sys]  no: x\n"
        f"[vfs] {h}/games\n[vfs] {h}2/x \"{h}\"\n[kz-crash] begin\n[kz-crash] signature: KZ-1A2B-3C4D\n"
        "\\\\MÜLLER-PC\\x müller-pc.local my-müller-pc müller-pc_2 (Müller-PC)\n".encode() + b"\xff\xfe\n")
    for i in range(5):
        put(f"work/logs/play-2026112{i}-000000.log", f"old {i} {h}\n")
        put(f"work/logs/firstrun-2026112{i}-000000.log", f"run {i} {h}/x\n")
    for i in range(12):
        put(f"work/crash/crash-202611{i + 10}-000000.txt",
            f"begin\n#0 KZ1HD+0x{0x1040 + i:x}\n#1 libc.so.6+0x10\nend\n", 1700000000 + (i * 7) % 12)
    put("work/crash/hang-1.txt", "#0 KZ1HD.exe+0x1104", 1700000100)
    put("work/crash/notes.txt", "KZ1HD+0x1050", 1700000101)
    put("work/crash/EBOOT.elf.txt", "x", 1700000102)
    put("work/logs/sessions.jsonl", journal(
        {"start": "a", "end": "b", "exit": -11, "exit_text": "-11", "meaning": "signal 11, SIGSEGV", "kind": "crash",
         "seconds": 72, "signature": "KZ-0000-0000"}, "x", {"start": "c", "end": None}))
    put("work/install-record.jsonl", "\n".join(GOOD + BAD + OPEN) + "\n")
    put("work/paths.env", f"KZ_GAME={h}/secret\n")
    put("work/build-stamp.json", "{\"a\": 1}\n")
    put("vekta-install.ini", "[install]\nportable=1\n")
    put("saves/kz1hd_pc.ini", "fov=90\r\n")
    put("saves/SAVE.dat", "no")
    put("work/build/KZ1HD", elf())
    put("work/build-win/KZ1HD.exe", pe())


def manifest(d):
    install(d)
    write(d, "home/app/manifest.json", json.dumps({"version": "1.2.3", "commit": "abc", "patchset": "0123456789"}))
    write(d, "home/app/work/play.log", "[kz] hello\n")


def links(d):
    install(d)
    write(d, "outside.log", "outside")
    write(d, "outside/x.txt", "outside")
    w = os.path.join(d, "home", "app", "work")
    os.remove(os.path.join(w, "play.log"))
    os.symlink(os.path.join(d, "outside.log"), os.path.join(w, "play.log"))
    os.symlink("play-20261124-000000.log", os.path.join(w, "logs", "play-20261199-000000.log"))


def bare(d):
    write(d, "home/app/work/play.log", "[kz] Project Vekta 1.0.0-rc1 (dirty)\nusing device x: no using device 1: "
          + "a" * 300 + "\n[RSX vulkan] driver:  é\n(patch set 123) (patch set " + "a" * 65 + ") (patch set " + "b" * 64 + ")\n")


def big(d):
    install(d)
    write(d, "home/app/work/play.log", "".join(f"line {i} é {'x' * (i % 70)}\n" for i in range(3000)))
    write(d, "home/app/work/logs/play-20261124-000000.log", "y" * 60000)


def build(note="", **o):
    return ["build", "home/app", "home/app/saves", "out/a", note, {"system": NOTHING, **o}]


EVENTS = ("Event[0]:\r\n  Log Name: Application\r\n  Date: 2026-11-23T10:01:10\r\n  User: N/A\r\n  Computer: X\r\n"
          "  Description: \r\nFaulting application name: KZ1HD.exe\r\n\r\nEvent[1]:\r\n  Computer : Y\r\n  User here: x\r\n"
          "Event[x]: no\r\n Event[2]: no\r\n\r\n\r\nEvent[23]:\r\n")
KERNEL = "".join(f"2026-11-23T08:00:{i:02d}-03:00 {h} {rest}\n" for i, (h, rest) in enumerate([
    ("cachyos", "kernel: amdgpu 0000:03:00.0: ring gfx timeout"), ("cachyos", "kernel: usb 1-1"),
    ("José-PC", "kernel: NVIDIA x"), ("pc", "other: i915"), ("a b", "kernel: nouveau"), ("pc", "kernel: xe 1"),
    ("pc", "kernel: exe"), ("pc", "kernel: axe-xe"), ("pc", "kernel: gpu HANG"), ("pc", "kernel: timeout ring"),
    ("pc", "kernel: RING a Timeout"), ("", "kernel: amdgpu"), ("pc", "kernel: éxe"), ("pc", "kernel: xe_x")]))
NAMES = ["EBOOT.elf.txt", "eboot.log", "PARAM.SFO", "param.sfo.txt", "x.PSARC", "a.exe", "a", "", "a/b.TXT", "x.jsonl", "x.rap",
         ".log", "x.pic.txt", "a\\b.log", "é.INI"]

CASES = [
    case("this PC", [["platform"], ["host"], *(["refused", n] for n in NAMES)]),
    case("a package", [build(f" in {{box}} I was in level 1\n", host=HOST,
                             system=[{"system/x.txt": f"{HOST} kernel\n", "x.elf": ""}, ["a note"]])], install),
    case("the PC's own logs", [["build", "home/app", "home/app/saves", "out", "x", {}]], install, systems=("linux",)),
    case("José", [["build", "José/app", "José/app/saves", "out", "", {"system": NOTHING, "host": "josé"}]],
         lambda d: install(d, "José"), env={"HOME": "{box}/José", "KZ_STARTED_BY": "x"}, systems=("linux",)),
    case("Müller, a short PC name", [["build", "Müller/app", "none", "out", "", {"system": NOTHING, "host": "app"}]],
         lambda d: install(d, "Müller"), env={"HOME": "{box}/Müller"}, systems=("linux",)),
    case("no build", [build(exe="")], install), case("stripped", [build(exe="home/app/VERSION")], install),
    case("KZ_BIN", [build()], install, env={"KZ_BIN": "{box}/home/app/work/build-win/KZ1HD.exe"}),
    case("a manifest", [build(), ["summary", "home/app"], ["manifest", "home/app"], ["last_session", "home/app"]], manifest),
    case("links", [build()], links, systems=("linux",)), case("a bare folder", [build(), ["summary", "home/app"]], bare),
    case("nothing", [build("words"), ["summary", "home/app"], ["manifest", "."]]),
    case("over the cap", [build(cap=n) for n in (120000, 60000, 20000, 9000, 8192)], big),
    case("no folder for it", [["build", "home/app", "x", "home/app/VERSION/out", "", {"system": NOTHING}]], install,
         systems=("linux",)),
    case("events", [["event_blocks", EVENTS, ""], ["event_blocks", EVENTS, "KZ1HD"], ["event_blocks", "", ""],
                    ["event_blocks", "head\n" + EVENTS, "e"], ["windows_events", EVENTS, EVENTS],
                    ["windows_events", "", None], ["windows_events", None, "x"]]),
    case("the kernel log", [["linux_kernel", KERNEL], ["linux_kernel", None], ["linux_kernel", ""],
                            ["linux_kernel", KERNEL * 60]]),
    case("trim", [["trim", [["a", "é\n" * 400], ["b", "x"], ["c", "é\n" * 400]], n] for n in range(0, 2600, 97)]
         + [["trim", [["a", "line\n" * 900], ["b", "one line" * 300]], n] for n in range(0, 7000, 331)]),
]
if __name__ == "__main__":
    raise SystemExit("run parity.py support")
