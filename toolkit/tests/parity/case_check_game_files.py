"""check-game-files against tools/check-game-files.py: the place, the CPU and each file's lines, with made-up files.
The files the port was tested with are nobody's to make up, so no case ends with every line "ok"."""
import os
import shutil

from case_kzbuild import put, sfo
from parity import REPO, Case

S = "tools/check-game-files.py"
G = "{box}/Game/NPUA80856"
ENV = {"KZ_GAME": G, "KZ_EBOOT": "{box}/Game/EBOOT.elf", "KZ_PSARC": "{box}/Game/data_ps3.psarc", "KZ_WORK": "{box}/work"}


def files(**kw):
    """The four files, each with something a player may have; name=None leaves one out, bytes or "/" (a folder) set it."""
    names = {"sfo": "Game/NPUA80856/PARAM.SFO", "trp": "Game/NPUA80856/TROPDIR/NPWR03819_00/TROPHY.TRP",
             "eboot": "Game/EBOOT.elf", "psarc": "Game/data_ps3.psarc", "edat": "Game/NPUA80856/USRDIR/data_ps3.psarc.edat"}
    have = dict({"sfo": sfo("NPUA80856"), "trp": b"trp", "eboot": b"\x7fELF", "psarc": b"PSAR", "edat": None}, **kw)

    def setup(box):
        for k, v in have.items():
            if v == "/":
                os.makedirs(f"{box}/{names[k]}")
            elif v is not None:
                put(f"{box}/{names[k]}", v)
    return setup


def big(name, size, head):
    """A sparse file of the tested file's size."""
    def setup(box):
        files()(box)
        with open(f"{box}/Game/{name}", "wb") as f:
            f.write(head)
            f.truncate(size)
    return setup


def sizes(ed):
    import sys
    sys.path.insert(0, os.path.join(REPO, "tools"))
    import edition_map
    return edition_map.EDITIONS[ed]


def installed(box):
    files(eboot="/", psarc="/")(box)
    put(f"{box}/Game/EBOOT.elf/EBOOT.BIN", b"SCE\0")
    put(f"{box}/Game/data_ps3.psarc/USRDIR/data_ps3.psarc.edat", b"NPD\0")


def old_clock(box):
    files()(box)
    put(f"{box}/root/VERSION", "1")
    os.utime(f"{box}/root/VERSION", (4000000000, 4000000000))


def case(name, setup=None, args=(), env=None, **kw):
    return Case(name, "check-game-files", S, list(args), setup or files(), dict(ENV, **(env or {})), **kw)


def moved(box):
    files()(box)
    shutil.rmtree(f"{box}/Game")


ROOT = ("--root", "{box}/root", "--work", "{box}/work")
CASES = [
    case("small files"),
    case("nothing there", lambda box: None),
    case("folders for files", files(sfo="/", trp="/", eboot="/", psarc="/")),
    case("the installed game's folder for files", installed),
    case("still encrypted", files(eboot=b"SCE\0rest", psarc=b"NPD\0rest", sfo=b"NPD\0", trp=b"")),
    case("other bytes", files(eboot=b"\x00\xff\x10\x20", psarc=b"PK", sfo=b"")),
    case("a Store .edat, no archive", files(psarc=None, edat=b"NPD\0\0\0\0\x04\0\0\0\x02")),
    case("a short .edat, no archive", files(psarc=None, edat=b"NPD\0")),
    case("the EU edition", files(sfo=sfo("NPEA00418"))),
    case("the EU disc", files(sfo=sfo("BCES01743"))),
    case("a title nobody knows", files(sfo=sfo("NPUA00000"))),
    case("an EBOOT of the tested size", big("EBOOT.elf", sizes("US")["eboot"][0], b"\x7fELF"), timeout=120),
    case("the archive's size, --quick", big("data_ps3.psarc", sizes("US")["psarc"][0], b"PSAR"), ["--quick"],
         ignore=("Game/data_ps3.psarc",)),
    case("moved: a path in another copy", moved, ROOT),
    case("the place: brackets", args=("--root", "{box}/a;[b]", "--work", "{box}/w [1]")),
    case("the place: OneDrive", args=("--root", "{box}/od/x/../port", "--work", "{box}/od2/w"), env={"OneDrive": "{box}/od"}),
    case("the place: OneDrive itself", args=("--root", "{box}/od"), env={"OneDriveConsumer": "{box}/od/", "OneDrive": ""}),
    case("the clock", old_clock, ROOT),
    case("the CPU, v2", args=ROOT, env={"KZ_MARCH": "x86-64-v2"}),
    case("the CPU, v4", args=ROOT, env={"KZ_MARCH": "x86-64-v4"}),
    case("the CPU, native", args=ROOT, env={"KZ_MARCH": "native"}),
    case("--root last", args=("--quick", "--root")),
    case("no KZ_ variables", env={k: "" for k in ENV}),
    Case("a new clone", "check-game-files", S, []),
]
