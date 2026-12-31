"""rpcs3-locate against tools/release/rpcs3_locate.py: made-up RPCS3 folders, no game data."""
import os
import sys

from parity import REPO, Case

sys.path.insert(1, os.path.join(REPO, "tools", "release"))
from fake_game_files import sfo  # noqa: E402

T = "BCUS98234"


def put(top, files):
    for rel, body in files.items():
        p = os.path.join(top, rel)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        with open(p, "wb") as f:
            f.write(body if isinstance(body, bytes) else body.encode())


def rpcs3(games="", vfs="/dev_hdd0/: $(EmulatorDir)dev_hdd0/\n/dev_flash/: \"$(EmulatorDir)dev_flash/\"\n", at="RPCS3",
          more=None):
    def setup(box):
        put(box, {f"{at}/rpcs3.exe": "MZ", f"{at}/config/vfs.yml": vfs, f"{at}/config/games.yml": games,
                  f"{at}/dev_flash/data/font/x.ttf": "", "home/x": "", **(more or {})})
    return setup


def disc(at="RPCS3/games/disc", **f):
    return {f"{at}/PS3_GAME/PARAM.SFO": sfo({"TITLE_ID": T, **f}), f"{at}/PS3_GAME/USRDIR/EBOOT.BIN": "SCE"}


HDD = "RPCS3/dev_hdd0"
UPDATE = {f"{HDD}/game/{T}/PARAM.SFO": sfo({"APP_VER": "01.14", "CATEGORY": "GD", "TITLE_ID": T}),
          f"{HDD}/game/{T}/USRDIR/EBOOT.elf": b"\x7fELF here"}


def full(box):
    """A disc, its update, game data beside it (one folder with a damaged PARAM.SFO), two users' saves."""
    cut = sfo({"TITLE_ID": T, "APP_VER": "01.00"})[:40]
    rpcs3(f"# games\n{T}: $(EmulatorDir)games/disc/\nOTHER: C:\\x\n", more={
        **disc(VERSION="02.00", APP_VER="01.00"), **UPDATE,
        "RPCS3/games/disc/PS3_GAME/USRDIR/EBOOT.elf": b"SCE\0 a SELF saved as .elf",
        f"{HDD}/game/{T}_DATA/PARAM.SFO": sfo({"TITLE_ID": T, "CATEGORY": "HG"}), f"{HDD}/game/{T}_CUT/PARAM.SFO": cut,
        f"{HDD}/game/{T}_NOT/PARAM.SFO": "text", f"{HDD}/game/{T}_NONE/x": "", f"{HDD}/game/{T}_FILE": "",
        f"{HDD}/home/00000001/savedata/{T}-1/PARAM.SFO": sfo({"TITLE_ID": "S\u00e9"}),
        f"{HDD}/home/00000001/savedata/{T}-2/x": "", f"{HDD}/home/00000001/savedata/OTHER/x": "",
        f"{HDD}/home/00000002/savedata/{T}-1/x": "", f"{HDD}/home/00000003/x": "",
        "extra/EBOOT.elf": b"\x7fELF", "extra/USRDIR/EBOOT.elf": b"\x7fELF extra"})(box)
    for i, d in enumerate((f"00000001/savedata/{T}-1", f"00000001/savedata/{T}-2", f"00000002/savedata/{T}-1")):
        os.utime(os.path.join(box, HDD, "home", d), ns=(0, 1700000000123456789 + i * 987654321))


def home(*places):
    """RPCS3 in the usual places of a home folder."""
    def setup(box):
        for p in places:
            put(box, {f"home/{p}/vfs.yml": "", f"home/{p}/dev_hdd0/game/{T}/PARAM.SFO": sfo({"APP_VER": "01.00"})})
        put(box, {"home/x": ""})
    return setup


S = "tools/release/rpcs3_locate.py"
R = ["--rpcs3", "{box}/RPCS3"]


def case(name, setup, args, **kw):
    return Case(name, "rpcs3-locate", S, args, setup, **kw)


def t(*wants):
    return [x for w in wants or ("",) for x in ("--title", T + w)]


ONLY_DISC = rpcs3(f"{T}: $(EmulatorDir)games/disc", more=disc(VERSION="02.00", APP_VER="01.00"))
CASES = [
    case("everything", full, [*R, *t()]),
    case("everything, redacted", full, [*R, *t(), "--redacted", "--json"]),
    case("the update wanted", full, [*R, *t("=1.14")]),
    case("another update wanted", full, [*R, *t("=01.10")]),
    case("titles twice and not there", full, [*R, *t(), "--title", "BLUS00000=01.00", *t("=02.00")]),
    case("extra EBOOTs", full, [*R, "--title", "NONE", "--eboot", "{box}/extra/EBOOT.elf", "--eboot", "{box}/extra",
                                "--eboot", "{box}/nowhere", "--eboot", "{box}/extra"]),
    *(case(f"disc version {w}", ONLY_DISC, [*R, *t(f"=disc:{w}")])
      for w in ("01.00", "2.0", "03.00", "VERSION=02.00", "app_ver=02.00", "OTHER=02.00", "")),
    case("no update", ONLY_DISC, [*R, *t("=01.14")]),
    case("a disc without versions", rpcs3(f"{T}: $(EmulatorDir)games/disc", more=disc()), [*R, *t("=disc:01.00")]),
    case("a disc without PARAM.SFO", rpcs3(f"{T}: $(EmulatorDir)d", more={"RPCS3/d/PS3_GAME/x": ""}),
         [*R, *t("=disc:APP_VER=01.00")]),
    case("a PSN game in games.yml", rpcs3(f"{T}: $(EmulatorDir)d", more={
        "RPCS3/d/USRDIR/x": "", "RPCS3/d/PARAM.SFO": sfo({"TITLE_ID": T, "VERSION": "01.00"})}), [*R, *t()]),
    case("game data only", rpcs3(more={f"{HDD}/game/{T}/PARAM.SFO": sfo({"TITLE_ID": T, "CATEGORY": "HG"})}),
         [*R, *t("=01.00")]),
    case("a damaged update", rpcs3(more={f"{HDD}/game/{T}/PARAM.SFO": b"\0PSF" + b"\xff" * 40}), [*R, *t("=01.00")]),
    case("PARAM.SFO is a folder", rpcs3(more={f"{HDD}/game/{T}/PARAM.SFO/x": ""}), [*R, *t("=01.00")]),
    case("an ISO", rpcs3(f"{T}: '$(EmulatorDir)a.ISO'", more={"RPCS3/a.ISO": "iso"}), [*R, *t("=disc:01.00")]),
    case("no ISO", rpcs3(f"{T}: $(EmulatorDir)a.bin", more={"RPCS3/a.bin": "x"}), [*R, *t()]),
    case("a disc that is gone", rpcs3(f"{T}: $(EmulatorDir)gone//"), [*R, *t()]),
    case("dev_hdd0 elsewhere", rpcs3(vfs="/dev_hdd0/: $(EmulatorDir)../other/./hdd0//\n", more={
        f"other/hdd0/game/{T}/PARAM.SFO": sfo({"APP_VER": "1"})}), [*R, *t(), "--redacted"]),
    case("no config folder", lambda b: put(b, {"RPCS3/games.yml": f"{T}: x"}), [*R, *t()]),
    case("the program given", full, ["--rpcs3", "{box}/RPCS3/rpcs3.exe", *t()]),
    case("its config folder given", full, ["--rpcs3", "{box}/RPCS3//config/", *t()]),
    case("not RPCS3", lambda b: put(b, {"RPCS3/x": "", "home/.config/rpcs3/vfs.yml": ""}), [*R, *t()]),
    case("not there", home(), [*R, *t()]),
    case("nothing anywhere", home(), t(), systems=("linux",)),
    case("the home folder's", home(".config/rpcs3", ".var/app/net.rpcs3.RPCS3/config/rpcs3"), [*t(), "--redacted"],
         systems=("linux",)),
    case("XDG_CONFIG_HOME's", home(".config/rpcs3", "xdg/rpcs3"), t(), env={"XDG_CONFIG_HOME": "{box}/home/xdg"},
         systems=("linux",)),
    # an unzipped RPCS3 in the home folder's usual places
    case("Windows places", home("Documents/rpcs3-v0.0.34", "Games/RPCS3", "Emulators/no"), t(), systems=("windows",),
         env={"LOCALAPPDATA": "{box}\\home\\L", "APPDATA": "{box}\\home\\R"}),
    case("no title", home(), [], compare=("rc", "out")),
    case("a wrong option", home(), ["--titel", "x"], compare=("rc", "out")),
]
if __name__ == "__main__":
    sys.exit("run parity.py rpcs3_locate")
