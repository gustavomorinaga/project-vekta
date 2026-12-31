"""rpcs3-disc against tools/release/rpcs3_disc.py: the package or the European disc found, every refusal of --find and
--prepare, and the European disc's route with the stand-in RPCS3 of case_intake.py (its EBOOT.elf is not the tested one:
"wrong_file" on both sides). The install itself needs the 3 GB package: it is a unit test, with small stand-ins.
--find runs without the other modules; --prepare needs rpcs3_import and rpcs3_locate."""
import os
import sys

from case_intake import EU_CID, EU_PSARC, SHAPES, US_CID, discs, eu_disc, fake, installed, norm, pkg, sfo, write
from parity import Case

S = "tools/release/rpcs3_disc.py"


def more(d):
    discs(d)
    write(d, "a.iso", b"iso")
    write(d, "bad.pkg", b"nothing")
    write(d, "links/PS3_GAME/x.txt")
    os.symlink(os.path.join(d, "trilogy"), os.path.join(d, "links", "disc"))
    write(d, "order/A/first.PKG", pkg(US_CID))
    write(d, "order/ps3_extra/second.pkg", pkg(US_CID))
    write(d, "mixed/a.pkg", pkg(EU_CID))
    write(d, "mixed/b.pkg", pkg(US_CID))
    eu_disc(d, "hdd0/game/BCES01743")
    game = os.path.join(d, "hdd0", "game", "BCES01743")
    for n in os.listdir(os.path.join(game, "PS3_GAME")):    # the disc's game kept as an installed folder
        os.rename(os.path.join(game, "PS3_GAME", n), os.path.join(game, n))
    installed(d, "NPUA80856")
    fake(d)


def find(path, *args, **kw):
    return Case(" ".join(["find", path, *args]), "rpcs3-disc", S, ["--find", "--disc", "{box}/" + path, *args], more,
                ignore=SHAPES, **kw)


def prep(path, *args, **kw):
    return Case("prepare " + path, "rpcs3-disc", S,
                ["--prepare", "--disc", "{box}/" + path, "--work", "{box}/work", "--rpcs3-exe", "{box}/bin/rpcs3", *args],
                more, ignore=SHAPES, norm=norm, systems=("linux",), **kw)


CASES = [
    *[find(p) for p in ("trilogy", "trilogy/PS3_EXTRA/D0F4/DATA000.PKG", "trilogy/PS3_GAME", "nothing", "a.iso",
                        "bad.pkg", "cut", "downloads", "deep", "order", "mixed", "eu-extra", "eu-store/kz.pkg",
                        "eu", "eu/PS3_GAME", "eu/PS3_GAME/USRDIR", "hdd0/game/BCES01743", "NPUA80856")],
    find("links", systems=("linux",)),
    find("trilogy", "--out", "{box}/result file.txt"),
    find("nothing", "--out", "{box}/no/such/folder.txt", compare=("rc", "out")),
    *[prep(p) for p in ("trilogy", "nothing", "a.iso", "eu-store/kz.pkg", "eu", "hdd0/game/BCES01743", "eu-raw",
                        "eu-cut")],
    prep("eu/PS3_GAME", "--out", "{box}/result.txt"),
    Case("no mode", "rpcs3-disc", S, ["--disc", "x"], compare=("rc", "out")),
    Case("two modes", "rpcs3-disc", S, ["--find", "--prepare", "--disc", "x"], compare=("rc", "out")),
    Case("no disc", "rpcs3-disc", S, ["--find"], compare=("rc", "out")),
    Case("no work", "rpcs3-disc", S, ["--prepare", "--disc", "x"], compare=("rc", "out")),
]
if __name__ == "__main__":
    sys.exit("run parity.py rpcs3_disc")
