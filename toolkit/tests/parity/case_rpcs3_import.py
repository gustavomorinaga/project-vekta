"""rpcs3-import against tools/release/rpcs3_import.py: a made-up RPCS3 folder and a stand-in RPCS3 that acts on
--decrypt. No game data, no licence, no key. The stand-in cannot make the tested files, so the runs that end well are in
the unit tests; so is the key's way to RPCS3, which no command line reaches."""
import os
import sys

from parity import REPO, Case

sys.path.insert(1, os.path.join(REPO, "tools", "release"))
from case_rpcs3_locate import put  # noqa: E402
from fake_game_files import eboot_elf, sfo  # noqa: E402

US, EU, DISC = "NPUA80856", "NPEA00418", "BCES01743"
# What it was given goes to its output (kept in rpcs3-decrypt.log; the licences without ".rap", which would be taken for
# RPCS3's question for one); then it does as FAKE_MODE says.
FAKE = r"""#!/bin/sh
echo "args: $*"
echo "$XDG_CONFIG_HOME|$XDG_CACHE_HOME|$QT_QPA_PLATFORM|$QT_COMMAND_LINE_PARSER_NO_GUI_MESSAGE_BOXES|$PWD"
echo "stdin: $(cat)" >&2
ls "$XDG_CONFIG_HOME/rpcs3/dev_hdd0/home/00000001/exdata" 2>/dev/null | sed 's/[.].*//'
case $2 in *.edat) out=$2.unedat;; *) out=${2%.BIN}.elf;; esac
case $FAKE_MODE in
  norap) echo "RPCS3: SELF: Failed to locate the game license file: x"; exit 0;;
  none) exit 0;;
  dllcheck) mkdir -p "$XDG_CACHE_HOME/rpcs3"
    printf '%s\n' "E SYS: Found incorrectly installed module: 'm.dll' ($FAKE_PATH, windows='C:\\Windows')" \
      >"$XDG_CACHE_HOME/rpcs3/RPCS3.log"; exit 0;;
  crash) kill -9 $$;;
esac
printf 'plain %s' "${2##*/}" >"$out"
exit 3
"""
FLATPAK = r"""#!/bin/sh
if [ "$1" = info ]; then exit ${FAKE_INFO:-0}; fi
echo "flatpak $*"
while [ $# -gt 0 ] && [ "$1" != env ]; do [ "$1" = net.rpcs3.RPCS3 ] && break; shift; done
shift
PATH=${0%/*}/app:$PATH   # the sandbox's own rpcs3
exec env "$@"
"""


def script(p, body):
    os.makedirs(os.path.dirname(p), exist_ok=True)
    with open(p, "w") as f:
        f.write(body)
    os.chmod(p, 0o755)


def edat(licence):
    return b"NPD\0" + (4).to_bytes(4, "big") + licence.to_bytes(4, "big") + b" made up"


def game(d, title, licence=2, **more):
    param = sfo({"APP_VER": "01.00", "CATEGORY": "HG", "TITLE_ID": title})
    return {f"{d}/{title}/PARAM.SFO": param, f"{d}/{title}/USRDIR/EBOOT.BIN": b"SCE\0 made up",
            f"{d}/{title}/USRDIR/data_ps3.psarc.edat": edat(licence)}


def rpcs3(files=None, at="RPCS3", games="", exe="rpcs3"):
    """An RPCS3 folder with files under dev_hdd0 and its program."""
    def setup(box):
        put(box, {f"{at}/config/vfs.yml": "/dev_hdd0/: $(EmulatorDir)dev_hdd0/\n", f"{at}/config/games.yml": games,
                  "home/x": "", **{f"{at}/dev_hdd0/{k}": v for k, v in (files or {}).items()}})
        if exe:
            script(os.path.join(box, at, exe), FAKE)
    return setup


def also(setup, more):
    def both(box):
        setup(box)
        more(box)
    return both


RAPS = {f"home/00000001/exdata/{n}.{x}": "made up" for n, x in (
    ("UP9000-NPUA80856_00-MADEUP", "rap"), ("ep9000-npea00418_00-madeup", "RAP"), ("UP9000-TEST00000_00-OTHER", "rap"),
    ("UP9000-NPUA80856_00-MADEUP", "txt"))}
STORE = rpcs3({**game("game", US), **RAPS})
STORE_NO_RAP = rpcs3(game("game", US))
DISC_PACKAGE = rpcs3(game("game", US, 3))
EU_FOLDER = {f"game/{DISC}/PARAM.SFO": sfo({"CATEGORY": "HG", "TITLE_ID": DISC}), f"game/{DISC}/USRDIR/EBOOT.BIN": "SCE",
             f"game/{DISC}/USRDIR/data_ps3.psarc": "PSAR"}
NO_EXE = rpcs3(game("game", US), exe=None)


def without(files, *names):
    return {k: v for k, v in files.items() if not k.endswith(names)}


def apps(box):
    """Two AppImages, the second the newer one, and names that are none."""
    NO_EXE(box)
    for i, n in enumerate(("Downloads/rpcs3-v0.0.33.AppImage", "Applications/My-RPCS3-new.AppImage", "bin/other.AppImage",
                           "Games/rpcs3.appimage", "Games/.rpcs3.AppImage", "Downloads/rpcs3.AppImage.part")):
        script(os.path.join(box, "home", n), FAKE)
        os.utime(os.path.join(box, "home", n), (1000 + i, 1000 + (i if i < 2 else 100 + i)))


def path_tools(*names):
    return lambda box: [script(os.path.join(box, "bin", n), FLATPAK if n == "flatpak" else FAKE) for n in names]


FLAT = also(rpcs3({**game("game", US, 3), **RAPS}, exe=None), path_tools("flatpak", "app/rpcs3"))
S = "tools/release/rpcs3_import.py"
R = ["--rpcs3", "{box}/RPCS3"]
WORK = ["--work", "{box}/work"]
BIN = {"PATH": "{box}/bin:/usr/bin:/bin"}
LINUX = {"systems": ("linux",)}


def case(name, setup, args, **kw):
    return Case(name, "rpcs3-import", S, args, setup, **kw)


def prepare(name, setup, mode="", args=(), env=None, **kw):
    return case("prepare: " + name, setup, ["--prepare", *R, *WORK, *args], env={"FAKE_MODE": mode, **(env or {})},
                systems=("linux",), **kw)


def resolve(name, setup, args=("--rpcs3", "{box}/RPCS3"), **kw):
    return case("resolve: " + name, setup, ["--resolve", *args], **kw)


CASES = [
    case("detect", STORE, ["--detect", *R]),
    case("detect: a file in the game folder", STORE, ["--detect", "--rpcs3", f"{{box}}/RPCS3/dev_hdd0/game/{US}/PARAM.SFO"]),
    case("detect: not there", STORE, ["--detect", "--rpcs3", "{box}/nowhere"]),
    case("detect: nothing", lambda b: put(b, {"home/x": ""}), ["--detect"], **LINUX),
    case("detect: the usual place", rpcs3(at="home/.config/rpcs3"), ["--detect"], **LINUX),
    case("detect: --out", STORE, ["--detect", *R, "--out", "{box}/out.txt"]),
    resolve("ok", STORE),
    resolve("ok, --out", STORE, [*R, "--out={box}/out.txt"]),
    resolve("the game folder given", STORE, ["--rpcs3", f"{{box}}/RPCS3/dev_hdd0/game/{US}"]),
    resolve("from the home folder", rpcs3(game("game", US), at="home/.config/rpcs3"), ["--rpcs3", "~/.config/rpcs3/dev_hdd0"], **LINUX),
    resolve("both editions", rpcs3({**game("game", US), **game("game", EU)})),
    resolve("the EU edition", rpcs3(game("game", EU))),
    resolve("no game", rpcs3()),
    resolve("another title's name only", rpcs3({f"game/{US}DATA/x": ""})),
    resolve("the EU disc listed", rpcs3(games=f"{DISC}: $(EmulatorDir)d", files={"../d/PS3_GAME/x": ""})),
    resolve("the EU disc's ISO listed", rpcs3(games=f"{DISC}: $(EmulatorDir)d d.iso", files={"../d d.iso": ""})),
    resolve("the EU disc as an installed folder", rpcs3(EU_FOLDER)),
    resolve("the same, from its folder", rpcs3(EU_FOLDER), ["--rpcs3", f"{{box}}/RPCS3/dev_hdd0/game/{DISC}"]),
    resolve("the same without its files", rpcs3(without(EU_FOLDER, "EBOOT.BIN", ".psarc"))),
    resolve("a folder of that name with another title", rpcs3({f"game/{DISC}/PARAM.SFO": sfo({"TITLE_ID": "X"})})),
    resolve("no .edat", rpcs3(without(game("game", US), ".edat"))),
    resolve("an empty game folder", rpcs3({f"game/{US}/x": ""})),
    resolve("a damaged PARAM.SFO", rpcs3({**game("game", US), f"game/{US}/PARAM.SFO": b"\0PSF\xff\xff"})),
    resolve("no program", NO_EXE, env={"PATH": "{box}/bin"}),
    resolve("no program and no game", rpcs3(exe=None), env={"PATH": "{box}/bin"}),
    resolve("a program given", NO_EXE, [*R, "--exe", "{box}/RPCS3/config/vfs.yml"]),
    resolve("a program given that is not there", STORE, [*R, "--exe", "{box}/nothing"]),
    resolve("a folder that is not RPCS3", lambda b: put(b, {"RPCS3/x": "", "home/.config/rpcs3/vfs.yml": ""})),
    resolve("a game folder in no RPCS3", lambda b: put(b, {**game("RPCS3", US), "home/x": ""}), ["--rpcs3", f"{{box}}/RPCS3/{US}"],
            env={"PATH": "{box}/bin"}),
    resolve("the newest AppImage", apps, env={"PATH": "{box}/bin"}, **LINUX),
    resolve("the rpcs3 command", also(NO_EXE, path_tools("rpcs3", "flatpak")), env=BIN, **LINUX),
    resolve("the Flatpak", also(NO_EXE, path_tools("flatpak")), env=BIN, **LINUX),
    resolve("Flatpak without RPCS3", also(NO_EXE, path_tools("flatpak")), env={**BIN, "FAKE_INFO": "1"}, **LINUX),
    prepare("wrong files", STORE),
    prepare("wrong files, --out", STORE, args=("--out", "{box}/out.txt")),
    prepare("the EU edition", rpcs3({**game("game", EU, 1), **RAPS})),
    prepare("the EU disc as an installed folder", rpcs3(EU_FOLDER)),
    prepare("nothing made", STORE, "none"),
    prepare("no .rap said", STORE, "norap"),
    prepare("a Store copy with no .rap", STORE_NO_RAP, "none"),
    prepare("no .rap, but its files made", STORE_NO_RAP),
    prepare("an .rap that is a folder", rpcs3({**game("game", US), "home/00000001/exdata/NPUA80856.rap/x": ""}), "none"),
    prepare("the DLL check", STORE, "dllcheck", env={"FAKE_PATH": "path='/home/jane/bin/m.dll'"}),
    prepare("the DLL check with no path", DISC_PACKAGE, "dllcheck", env={"FAKE_PATH": "x"}),
    prepare("RPCS3 crashes", DISC_PACKAGE, "crash"),
    prepare("the disc's package waits for its key", DISC_PACKAGE, "none"),
    prepare("an archive left by a last run", also(DISC_PACKAGE, lambda b: put(b, {"work/prep/data_ps3.psarc": "old"})), "none"),
    prepare("files left by a last run", also(STORE, lambda b: put(b, {
        "work/prep/in/old": "x", "work/prep/rpcs3/old": "x", "work/prep/EBOOT.elf": eboot_elf(0x00330001)}))),
    prepare("the Flatpak", FLAT, env=BIN),
    prepare("the Flatpak makes nothing", FLAT, "none", env=BIN),
    prepare("not RPCS3", lambda b: put(b, {"RPCS3/x": ""})),
    # Python ends with a traceback, this program with one line
    prepare("a program that cannot run", STORE, args=("--exe", "{box}/RPCS3/config/vfs.yml"), compare=("rc", "out", "tree")),
    case("prepare without --work", STORE, ["--prepare", *R], compare=("rc", "out", "tree")),
    case("no action", STORE, R, compare=("rc", "out")),
    case("two actions", STORE, ["--detect", "--resolve"], compare=("rc", "out")),
]
if __name__ == "__main__":
    sys.exit("run parity.py rpcs3_import")
