"""intake against tools/release/intake.py: every kind of copy and every problem code on stand-in files made here, find,
and prepare for the routes a stand-in RPCS3 (a small script) can run. No game data: the EBOOT.elf the stand-in makes is
never the tested one, so those routes end with "wrong_file" on both sides, after every step before it.

Every case but MISSING, the archives and the lone files asks rpcs3_locate (is this folder an RPCS3?); those that say so
in their name ("installed", "official", "store", ...) run rpcs3_import too. case_rpcs3_disc.py uses the makers here."""
import os
import re
import struct
import sys

from parity import REPO, Case, norm_times

sys.path.insert(0, os.path.join(REPO, "tools", "release"))
import fake_game_files  # noqa: E402

US_CID, EU_CID = "UP9000-NPUA80856_00-GKILLZONE1000001", "EP9000-NPEA00418_00-GKILLZONE1000001"
RAP = os.urandom(16)           # a stand-in licence, another one at each run
EU_PSARC = 3416897765          # the tested archive's size: a sparse file
US_PSARC = 3147174243


def write(d, rel, data=b""):
    p = os.path.join(d, *rel.split("/"))
    os.makedirs(os.path.dirname(p), exist_ok=True)
    with open(p, "wb") as f:
        f.write(data)
    return p


def sparse(d, rel, magic, size):
    write(d, rel)
    fake_game_files.stand_in(os.path.join(d, *rel.split("/")), magic, size)


def sfo(title, **more):
    f = {"APP_VER": "01.00", "CATEGORY": "HG", "TITLE_ID": title, **more}
    return fake_game_files.sfo({k: v for k, v in f.items() if v is not None})


def edat(lic, cid=""):
    return b"NPD\0" + struct.pack(">III", 3, lic, 0) + cid.encode().ljust(0x30, b"\0") + b"archive"


def pkg(cid, body=b"package body"):
    return b"\x7fPKG" + bytes(0x2C) + cid.encode().ljust(0x50, b"\0") + body


def make_iso(files, joliet=False, loop=False, split=()):
    """An ISO 9660 image of files ({"A/B.TXT": bytes}): a primary volume descriptor (upper-case names), with joliet a
    Joliet one too (the names as given). loop: the root holds a folder LOOP that is the root itself. split: the files
    with two extents (as one larger than 4 GB has)."""
    S = 2048
    img = {}
    at = [19]
    tree = {}
    for rel, data in files.items():
        *up, last = rel.split("/")
        d = tree
        for c in up:
            d = d.setdefault(c, {})
        d[last] = data

    def put(data, n=None):
        here = at[0]
        at[0] += max(1, -(-(n or len(data)) // S))
        img[here] = data
        return here

    def rec(name, extent, size, flags):
        n = 33 + len(name) + (1 - len(name) % 2)
        return (bytes([n, 0]) + struct.pack("<I", extent) + struct.pack(">I", extent) + struct.pack("<I", size)
                + struct.pack(">I", size) + bytes(7) + bytes([flags, 0, 0, 1, 0, 0, 1, len(name)]) + name
                + bytes(1 - len(name) % 2))

    def lay(d, parent, coding):
        size = S * (1 + sum(120 + 2 * len(n) for n in d) // S)
        here = put(b"", size)
        recs = [rec(b"\0", here, size, 2), rec(b"\1", parent or here, size, 2)]
        for name, v in sorted(d.items()):
            shown = name if coding != "ascii" else name.upper()
            if isinstance(v, dict):
                recs.append(rec(shown.encode(coding), *lay(v, here, coding), 2))
            elif name in split:
                half = S * (len(v) // S // 2 or 1)
                recs.append(rec((shown + ";1").encode(coding), put(v[:half]), len(v[:half]), 0x80))
                recs.append(rec((shown + ";1").encode(coding), put(v[half:]), len(v[half:]), 0))
            else:
                recs.append(rec((shown + ";1").encode(coding), put(v), len(v), 0))
        if loop and parent is None:
            recs.append(rec(b"LOOP", here, size, 2))
        body = b""
        for r in recs:   # a record never crosses a sector
            if len(body) % S + len(r) > S:
                body += bytes(-len(body) % S)
            body += r
        assert len(body) <= size
        img[here] = body
        return here, size

    def volume(kind, root):
        b = bytearray(S)
        b[:6] = bytes([kind]) + b"CD001"
        if root:
            b[156:156 + 34] = rec(b"\0", *root, 2)
        if kind == 2:
            b[88:91] = b"%/E"
        return bytes(b)
    img[16] = volume(1, lay(tree, None, "ascii"))
    img[17] = volume(2, lay(tree, None, "utf-16-be")) if joliet else volume(255, None)
    img[18] = volume(255, None)
    out = bytearray(at[0] * S)
    for k, v in img.items():
        out[k * S:k * S + len(v)] = v
    return bytes(out)


def disc_files(sfo_bytes, eboot=b"SCE\0 eboot", **extra):
    f = {"PS3_DISC.SFB": b".SFB", "PS3_GAME/PARAM.SFO": sfo_bytes, "PS3_GAME/USRDIR/EBOOT.BIN": eboot,
         "PS3_GAME/USRDIR/DATA_PS3.PSARC": b"PSAR stand-in" * 900, "PS3_GAME/TROPDIR/NPWR03819_00/TROPHY.TRP": b"t" * 5000}
    f.update({k.replace("__", "/"): v for k, v in extra.items()})
    return {k: v for k, v in f.items() if v is not None}


# A stand-in RPCS3: --installpkg TARGET installs a game folder under the redirected settings (FAKE_MODE=nothing: says so
# and installs nothing); --decrypt makes <name>.elf or <name>.edat.unedat beside its input. Each run is noted with the
# names of the licences it could see.
FAKE = r'''#!/usr/bin/python3
import json, os, struct, sys
args, cfg = sys.argv[1:], os.environ.get("XDG_CONFIG_HOME", "")
hdd0 = os.path.join(cfg, "rpcs3", "dev_hdd0")
ex = os.path.join(hdd0, "home", "00000001", "exdata")
with open(os.path.join(os.path.dirname(os.environ["HOME"]), "fake.log"), "a") as f:
    f.write(json.dumps({"args": args, "cfg": cfg, "exdata": sorted(os.listdir(ex)) if os.path.isdir(ex) else [],
                        "fuse": os.environ.get("APPIMAGE_EXTRACT_AND_RUN"), "in": sys.stdin.read()}) + "\n")
if args[:2] == ["--headless", "--installpkg"]:
    if os.environ.get("FAKE_MODE") == "nothing":
        print("Failed to install the package")
        sys.exit(3)
    t = args[2]
    p = t if os.path.isfile(t) else [os.path.join(t, n) for n in os.listdir(t) if n.lower().endswith(".pkg")][0]
    cid = open(p, "rb").read(0x80)[0x30:0x54].decode()
    game = os.path.join(hdd0, "game", cid[7:16])
    os.makedirs(os.path.join(game, "USRDIR"))
    key, val = b"TITLE_ID\0", cid[7:16].encode() + b"\0"
    head = struct.pack("<4sIIIIHHIII", b"\0PSF", 0x101, 36, 36 + len(key), 1, 0, 0x204, len(val), len(val), 0)
    open(os.path.join(game, "PARAM.SFO"), "wb").write(head + key + val)
    open(os.path.join(game, "USRDIR", "EBOOT.BIN"), "wb").write(b"SCE\0 store")
    open(os.path.join(game, "USRDIR", "data_ps3.psarc.edat"), "wb").write(
        b"NPD\0" + struct.pack(">III", 3, 2, 0) + cid.encode().ljust(0x30, b"\0"))
    open(os.path.join(cfg, "RPCS3.log"), "w").write("klic: a stand-in line\nSuccessfully installed it\n")
    print("Successfully installed the package")
    sys.exit(143)
for i, a in enumerate(args):
    if a == "--decrypt":
        out = args[i + 1] + ".unedat" if args[i + 1].endswith(".edat") else args[i + 1][:-4] + ".elf"
        open(out, "wb").write(b"plain " + os.path.basename(args[i + 1]).encode())
'''


def fake(d, rel="bin/rpcs3"):
    os.chmod(write(d, rel, FAKE.encode()), 0o755)


def installed(d, rel, title="NPUA80856", lic=3, cid="", **fields):
    write(d, rel + "/PARAM.SFO", sfo(title, **fields))
    write(d, rel + "/USRDIR/EBOOT.BIN", b"SCE\0 encrypted")
    write(d, rel + "/USRDIR/data_ps3.psarc.edat", edat(lic, cid))


def rpcs3(d, rel, hdd0="$(EmulatorDir)dev_hdd0/", games="", program=True):
    write(d, rel + "/config/vfs.yml", f"/dev_hdd0/: {hdd0}\n/dev_flash/: $(EmulatorDir)dev_flash/\n".encode())
    write(d, rel + "/config/games.yml", games.encode())
    if program:
        fake(d, rel + "/rpcs3.exe")     # the first name looked for, on both systems


def eu_disc(d, rel, eboot=b"SCE\0 disc", size=EU_PSARC, magic=b"PSAR", **fields):
    write(d, rel + "/PS3_DISC.SFB", b".SFB")
    write(d, rel + "/PS3_GAME/PARAM.SFO", sfo("BCES01743", **fields))
    write(d, rel + "/PS3_GAME/USRDIR/EBOOT.BIN", eboot)
    sparse(d, rel + "/PS3_GAME/USRDIR/data_ps3.psarc", magic, size)


def odds(d):
    """What is no game."""
    for n in ("dl/kz.zip", "dl/kz.tar.gz", "dl/KZ.RAR", "dl/notes.txt"):
        write(d, n, b"PK\3\4")
    write(d, "empty/readme.txt", b"x")
    os.makedirs(os.path.join(d, "bare"))
    write(d, "other/PARAM.SFO", sfo("BLUS00001"))
    write(d, "untitled/PARAM.SFO", sfo(None))
    write(d, "damaged/PARAM.SFO", sfo("NPUA80856")[:30])
    write(d, f"lone/{US_CID}.rap", RAP)
    write(d, "x.pkg", pkg("UP0001-BLUS00001_00-OTHERGAME0000001"))
    write(d, "nameless.pkg", pkg(""))
    write(d, "odd.pkg", b"\x7fPKG" + b"\xff\n\x01" * 60)
    write(d, "cut.pkg", pkg(US_CID)[:0x40])
    write(d, "other-disc/PS3_GAME/PARAM.SFO", sfo("BLES00001"))
    write(d, "other-disc/PS3_DISC.SFB", b"")
    write(d, "pkgs/a.pkg", pkg("UP0001-BLUS00001_00-OTHERGAME0000001"))
    write(d, "ends in a quote'/PARAM.SFO", sfo("BLUS00001"))
    write(d, "file.elf", b"\x7fELF")


def games(d):
    """Installed games, in an RPCS3 and out of one."""
    rpcs3(d, "RPCS3")
    installed(d, "RPCS3/dev_hdd0/game/NPUA80856")
    far = os.path.join(d, "far", "hdd0")
    for r, there in (("RPCS3-far", True), ("RPCS3-gone", False)):
        rpcs3(d, r, far + "/", program=there)
    installed(d, "far/hdd0/game/NPEA00418", "NPEA00418", 2, EU_CID)
    write(d, f"far/hdd0/home/00000001/exdata/{EU_CID}.rap", RAP)
    rpcs3(d, "RPCS3-empty")
    installed(d, "from ps3/NPUA80856")
    installed(d, "store/NPUA80856", lic=2, cid=US_CID)
    installed(d, "store with it/NPUA80856", lic=2, cid=US_CID)
    write(d, f"store with it/{US_CID.lower()}.RAP", RAP)
    installed(d, "store no id/NPEA00418", "NPEA00418", lic=1)
    write(d, "my licence.rap", RAP)
    installed(d, "newer/NPEA00418", "NPEA00418", APP_VER="01.05")
    installed(d, "part/NPUA80856")
    os.remove(os.path.join(d, "part", "NPUA80856", "USRDIR", "EBOOT.BIN"))
    write(d, "bare game/PARAM.SFO", sfo("NPEA00418"))
    installed(d, "one/Killzone HD", "NPEA00418")
    write(d, "one/readme.txt")
    installed(d, "two/A")
    installed(d, "two/B", "NPEA00418")


def discs(d):
    """Disc copies and packages."""
    write(d, "trilogy/PS3_GAME/PARAM.SFO", sfo("BCUS98116"))
    write(d, "trilogy/PS3_EXTRA/D0F4/DATA000.PKG", pkg(US_CID))
    write(d, "downloads/other.pkg", pkg("UP0000-OTHER0000_00-OTHERGAME0000001"))
    for i in range(5):
        write(d, f"downloads/a{i}/x/y/z/w/deep.pkg", pkg(US_CID))
    write(d, "downloads/zz/PS3_EXTRA/D0F4/DATA000.PKG", pkg(US_CID))
    write(d, "deep/a.pkg")
    write(d, "deep/1/2/3/4/5/DATA000.PKG", pkg(US_CID))
    write(d, "eu-extra/PS3_EXTRA/D0F4/DATA000.PKG", pkg(EU_CID))
    eu_disc(d, "eu", VERSION="01.00")
    eu_disc(d, "eu-raw", eboot=b"\x93 encrypted")
    eu_disc(d, "eu-raw2", magic=b"what")
    eu_disc(d, "eu-cut", size=1000)
    eu_disc(d, "eu-newer", VERSION="01.01")
    write(d, "eu-bare/PS3_GAME/PARAM.SFO", sfo("BCES01743"))
    rpcs3(d, "RPCS3-list", games=f"BCES01743: {os.path.join(d, 'eu')}/\n")
    rpcs3(d, "RPCS3-list2", games=f"BCUS98116: {os.path.join(d, 'trilogy')}/\n", program=False)
    write(d, "us-store/KillzoneHD.pkg", pkg(US_CID, b"store body"))
    write(d, f"us-store/{US_CID.lower()}.rap", RAP)
    write(d, "eu-store/kz.pkg", pkg(EU_CID))
    write(d, "elsewhere/my-licence.rap", RAP)


def decrypted(d):
    for n in ("dec", "dec2/USRDIR"):
        write(d, n + "/EBOOT.elf", b"\x7fELF stand-in")
        write(d, n + "/data_ps3.psarc", b"PSAR stand-in")
    write(d, "dec/PARAM.SFO", sfo("NPUA80856"))
    write(d, "bad dec/EBOOT.elf", b"SCE\0")
    write(d, "bad dec/data_ps3.psarc", b"PSAR")
    write(d, "dec us/EBOOT.elf", b"\x7fELF")
    sparse(d, "dec us/data_ps3.psarc", b"PSAR", US_PSARC)


def images(d):
    eu, us = disc_files(sfo("BCES01743")), disc_files(sfo("BCUS98116"), PS3_EXTRA__D0F4__DATA000__PKG=None)
    write(d, "eu.iso", make_iso(eu))
    write(d, "joliet.iso", make_iso(dict(eu, **{"PS3_GAME/USRDIR/movies/Intro.bik": b"m"}), joliet=True))
    write(d, "extents.iso", make_iso(eu, split=("DATA_PS3.PSARC",)))
    write(d, "wide.iso", make_iso(dict(eu, **{f"PS3_GAME/W/F{i:03}.BIN": b"%d" % i for i in range(150)})))
    write(d, "loop.iso", make_iso({"PS3_GAME/PARAM.SFO": sfo("BCUS98116")}, loop=True))
    write(d, "trilogy.iso", make_iso(dict(us, **{"PS3_EXTRA/D0F4/DATA000.PKG": pkg(US_CID),
                                                  "PS3_EXTRA/A.PKG": b"\x7fPKG", "PS3_EXTRA/B.PKG": b""})))
    write(d, "no extra.iso", make_iso(us))
    write(d, "encrypted.iso", make_iso(disc_files(b"\x8a\x11 scrambled", b"\1\2 scrambled")))
    write(d, "encrypted2.iso", make_iso(disc_files(sfo("BCES01743"), b"\1\2 scrambled")))
    write(d, "no eboot.iso", make_iso(disc_files(sfo("BCES01743"), None)))
    write(d, "newer.iso", make_iso(disc_files(sfo("BCES01743", VERSION="02.00"))))
    write(d, "other.iso", make_iso(disc_files(sfo("BLUS00001"))))
    write(d, "untitled.iso", make_iso(disc_files(sfo(None))))
    write(d, "no game.iso", make_iso({"A.TXT": b"a"}))
    write(d, "not iso.iso", b"just bytes" * 10)
    write(d, "empty.iso")
    write(d, "image.bin", make_iso(eu))
    write(d, "one iso/kz.iso", make_iso(eu))
    write(d, "two isos/a.iso", make_iso(eu))
    write(d, "two isos/b.iso", make_iso(eu))
    whole = make_iso(eu)
    for n in (16, 17, 18, 19, 20, 22, 24, 27):
        write(d, f"cut{n}.iso", whole[:n * 2048 - 700])
    write(d, "short.iso", make_iso(dict(eu, **{"PS3_GAME/ZZ.BIN": b"z" * 5000}))[:-3000])
    for i, (at, b) in enumerate([(16 * 2048 + 158, b"\xff\xff\xff\xff"), (16 * 2048 + 166, b"\xff\xff\xff\x7f"),
                                 (16 * 2048, b"\x02"), (16 * 2048 + 156, b"\x01"), (19 * 2048, b"\xff"),
                                 (19 * 2048 + 34 + 34 + 2, b"\xff\xff\xff\xff"), (19 * 2048 + 34 + 34 + 32, b"\xff"),
                                 (19 * 2048 + 34 + 34 + 25, b"\x82")]):
        write(d, f"bad{i}.iso", whole[:at] + b + whole[at + len(b):])


S = "tools/release/intake.py"
SHAPES = ("*data_ps3.psarc",)     # sparse files of 3 GB: not read


def norm(t):
    return norm_times(re.sub(r"after \d+ s", "after N s", t))


def ident(setup, paths, *more, **kw):
    return [Case("identify " + (p or "nothing") + " " + " ".join(more), "intake", S,
                 ["identify", "{box}/" + p if p and p[0] not in "~'" else p, *more], setup, ignore=SHAPES, **kw)
            for p in paths]


def prep(name, setup, path, *more, exe="{box}/bin/rpcs3", **kw):
    def run(d):
        setup(d)
        fake(d)
    kw.setdefault("ignore", SHAPES)
    return Case("prepare " + name, "intake", S, ["prepare", "{box}/" + path, "--work", "{box}/work", "--rpcs3-exe", exe,
                                                 *more], run, norm=norm, systems=("linux",), **kw)


CASES = [
    *ident(odds, ["", "nothing", "dl/kz.zip", "dl/kz.tar.gz", "dl/KZ.RAR", "dl/notes.txt", "dl", "empty", "bare",
                  "empty/", "other", "other/PARAM.SFO", "untitled", "damaged", f"lone/{US_CID}.rap", "lone", "x.pkg",
                  "nameless.pkg", "odd.pkg", "cut.pkg", "other-disc", "pkgs", "file.elf", "'{box}/other'", "~/nothing"]),
    *ident(games, ["RPCS3", "RPCS3/dev_hdd0/game/NPUA80856", "RPCS3/dev_hdd0/game/NPUA80856/USRDIR",
                   "RPCS3/dev_hdd0/game/NPUA80856/USRDIR/EBOOT.BIN", "RPCS3-far", "RPCS3-gone", "RPCS3-empty",
                   "from ps3/NPUA80856", "store/NPUA80856", "store with it/NPUA80856", "store no id/NPEA00418",
                   "newer/NPEA00418", "part/NPUA80856", "bare game", "one", "two"]),
    *ident(games, ["store/NPUA80856", "from ps3/NPUA80856"], "--rap", "{box}/my licence.rap"),
    *ident(games, ["store with it/NPUA80856"], "--rap", "{box}/gone.rap"),
    *ident(discs, ["trilogy", "trilogy/PS3_EXTRA", "trilogy/PS3_GAME", "trilogy/PS3_EXTRA/D0F4",
                   "trilogy/PS3_EXTRA/D0F4/DATA000.PKG", "downloads", "deep", "eu-extra", "eu", "eu/PS3_GAME",
                   "eu/PS3_DISC.SFB", "eu/PS3_GAME/USRDIR/data_ps3.psarc", "eu-raw", "eu-raw2", "eu-cut", "eu-newer",
                   "eu-bare", "RPCS3-list", "RPCS3-list2", "us-store/KillzoneHD.pkg", "us-store", "eu-store/kz.pkg",
                   "eu-store"]),
    *ident(discs, ["eu-store/kz.pkg", "eu-store"], "--rap", "{box}/elsewhere/my-licence.rap", "--work", "{box}/w"),
    *ident(discs, ["eu-store/kz.pkg"], "--rap", "{box}/gone.rap"),
    *ident(decrypted, ["dec", "dec/EBOOT.elf", "dec/data_ps3.psarc", "dec2", "dec2/USRDIR", "bad dec", "dec us"]),
    *ident(images, ["eu.iso", "joliet.iso", "extents.iso", "wide.iso", "loop.iso", "trilogy.iso", "no extra.iso",
                    "encrypted.iso", "encrypted2.iso", "no eboot.iso", "newer.iso", "other.iso", "untitled.iso",
                    "no game.iso", "not iso.iso", "empty.iso", "image.bin", "one iso", "two isos",
                    *[f"cut{n}.iso" for n in (16, 17, 18, 19, 20, 22, 24, 27)], *[f"bad{i}.iso" for i in range(8)]]),
    Case("find in an RPCS3", "intake", S, ["find", "--hint", "{box}/RPCS3"], games),
    Case("find a listed disc", "intake", S, ["find", "--hint", "{box}/RPCS3-list"], discs, ignore=SHAPES),
    Case("find nothing", "intake", S, ["find", "--hint", "{box}/bare"], odds),
    Case("find in the usual places", "intake", S, ["find"], games),
    Case("no command", "intake", S, [], compare=("rc", "out")),
    Case("a wrong command", "intake", S, ["look"], compare=("rc", "out")),
    Case("no work", "intake", S, ["prepare", "x"], compare=("rc", "out")),
    prep("a copy that cannot be used", odds, "other"),
    prep("installed, by its own RPCS3", games, "RPCS3"),
    prep("official", games, "from ps3/NPUA80856"),
    prep("official, a store copy", games, "store with it/NPUA80856"),
    prep("official, a licence in a moved dev_hdd0", games, "RPCS3-gone"),
    prep("store", discs, "us-store/KillzoneHD.pkg"),
    prep("store, the licence given", discs, "eu-store", "--rap", "{box}/elsewhere/my-licence.rap"),
    prep("store, RPCS3 installs nothing", discs, "us-store/KillzoneHD.pkg", env={"FAKE_MODE": "nothing"}),
    prep("store, no such RPCS3", discs, "us-store/KillzoneHD.pkg", exe="{box}/gone", compare=("rc", "out")),
    prep("the disc's package, not the tested one", discs, "trilogy"),
    prep("the European disc", discs, "eu"),
    prep("the European image, a small archive", images, "eu.iso", ignore=()),
    prep("the European image, two extents", images, "extents.iso", ignore=()),
    prep("the European image, Joliet names", images, "joliet.iso", ignore=()),
    prep("an image cut inside a file", images, "short.iso", ignore=(), compare=("rc", "out", "tree")),
    prep("an image cut inside a folder", images, "cut24.iso", ignore=()),
    prep("the Trilogy image", images, "trilogy.iso", ignore=()),
    prep("decrypted files", decrypted, "dec", ignore=()),
]
if __name__ == "__main__":
    sys.exit("run parity.py intake")
