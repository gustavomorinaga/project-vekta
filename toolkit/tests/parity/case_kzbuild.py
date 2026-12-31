"""kzbuild against tools/kzbuild.py: the paths, the lift with stand-ins for ps3recomp's lifters, the run folder, and the
exact command lines and environment CMake and Ninja (stand-ins that log them) get on every build path. No game data."""
import json
import os
import re
import shutil
import struct
import subprocess
import sys

from case_psarc import psarc
from parity import REPO, Case, norm_times

S = "tools/kzbuild.py"
# this Python first on PATH: kzbuild.py names its own Python in its command lines, the Rust one looks for python3
PATH = os.path.dirname(sys.executable) + ":/usr/bin:/bin"
BASE = {"KZ_WORK": "{box}/work", "KZ_JOBS": "3", "PATH": "{box}/bin:" + PATH}
LINUX = ("linux",)
KEYS = set()   # the data step's keys, made at run time: none may be in what a run says or leaves


def norm(text):
    low = text.lower()
    assert not any(k in low for k in KEYS), "a key of the data step is in the output or in a file"
    # a failed child is named by its script there, by this program's tool here
    text = re.sub(r"(python3(\.\d+)?|vekta)(\.exe)? (fetch|build)([-_][a-z_-]+?)(\.py)? failed",
                  lambda m: f"<tool> {m[4]}{m[5].replace('-', '_')} failed", text)
    return norm_times(text)


def put(path, data="", mode=None):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "wb") as f:
        f.write(data if isinstance(data, bytes) else data.encode())
    if mode:
        os.chmod(path, mode)


def sfo(title):
    items = [("APP_VER", "01.00"), ("TITLE_ID", title), ("VERSION", "01.00")]
    keys, data, idx = b"", b"", b""
    for k, v in items:
        v = v.encode() + b"\0"
        idx += struct.pack("<HHIII", len(keys), 0x0204, len(v), len(v), len(data))
        keys, data = keys + k.encode() + b"\0", data + v
    head = 20 + len(idx)
    return b"\0PSF" + struct.pack("<IIII", 0x101, head, head + len(keys), len(items)) + idx + keys + data


# ------------------------------------------------------------------------------------------------------- the paths
def odd_paths(box):
    put(f"{box}/work/paths.env", '# a comment\n: "${KZ_EBOOT:=/x/my \\"files\\" \\$x \\\\ y}"\n  : "${KZ_VFS:=/v}"  \n'
        ': "${KZ_JOBS:=9}\n: "${PS3RECOMP_DIR:=}"\n')


def venv(box):
    put(f"{box}/work/venv/bin/python", "#!/bin/sh\n", 0o755)


PATCHES = {
    "0001-one.patch": "--- a/libs/a.c\n+++ b/libs/a.c\n@@ -1 +1 @@\n-int a;\n+int b;\n",
    "0002-two.patch": "--- a/libs/a.c\n+++ b/libs/a.c\n@@ -1 +1 @@\n-int b;\n+int c;\n"}


def patched(run=True, **more):
    """A small source tree, patched once by the Python tool. more: files of port/patches written after that."""
    def setup(box):
        root = f"{box}/root"
        for f in ("tools/kzbuild.py", "tools/edition_map.py"):
            os.makedirs(f"{root}/tools", exist_ok=True)
            shutil.copy(os.path.join(REPO, f), f"{root}/{f}")
        sub = f"{root}/third_party/ps3recomp"
        put(f"{sub}/CMakeLists.txt", "# made up\n")
        put(f"{sub}/libs/a.c", "int a;\n")
        put(f"{sub}.pin", "0123456789abcdef\nfedcba9876543210\n")
        for n, text in PATCHES.items():
            put(f"{root}/port/patches/{n}", text)
        put(f"{root}/port/patches/series", "# the order\n" + "\n".join(PATCHES) + "\n")
        if run:
            subprocess.run([sys.executable, f"{root}/tools/kzbuild.py", "patch"], check=True, capture_output=True,
                           env={"PATH": "/usr/bin:/bin", "KZ_WORK": f"{box}/work"})
        for n, text in more.items():
            put(f"{root}/port/patches/{n.replace('_patch', '.patch')}", text)
    return setup


def patch_case(name, setup, **kw):
    return Case(name, "kzbuild", S, ["patch"], setup, dict(BASE, VEKTA_ROOT="{box}/root"),
                py=["{python}", "{box}/root/tools/kzbuild.py"], systems=LINUX, **kw)


# -------------------------------------------------------------------------------------------------------- the lift
STUB = r"""import json, os, sys
name, a = os.path.basename(sys.argv[0]), sys.argv[1:]
with open(os.path.join(os.environ["KZ_WORK"], "argv.log"), "a") as f:
    f.write(json.dumps([name, a, {k: os.environ.get(k) for k in ("PPU_LIFT_NATIVE", "SPU_LIFT_NATIVE", "PYTHONUTF8")}])
            + "\n")
if os.environ.get("FAIL_IN") == name:
    print("this went wrong", file=sys.stderr)
    sys.exit(7)
opt = lambda n: a[a.index(n) + 1]
if name == "find_functions.py":
    seeds = json.load(open(a[a.index("--seed-json", 3) + 1]))
    json.dump([{"start": s} for s in seeds], open(opt("--output"), "w"))
if name == "ppu_lifter.py":
    os.makedirs(opt("--output"), exist_ok=True)
    open(opt("--output") + "ppu_recomp_000.cpp", "w").write("int new;\n")
if name == "build_spu_workloads.py":
    open(opt("--out"), "w").write("int new;\n")
for i in range(3):
    print(name + " line " + str(i))
"""


def lift(title=None, old=True):
    def setup(box):
        for t in ("ppu_loader", "find_functions", "ppu_lifter", "ppu_regcache", "extract_spu_images", "lift_jobmods",
                  "build_spu_workloads"):
            put(f"{box}/ps3recomp/tools/{t}.py", STUB)
        put(f"{box}/files/EBOOT.elf", b"\x7fELF made up")
        os.makedirs(f"{box}/work")
        if title:
            put(f"{box}/files/game/PARAM.SFO", sfo(title))
        if old:   # what earlier lifts left
            put(f"{box}/work/lift/gen/old_recomp_099.cpp", "int stale;\n")
            put(f"{box}/work/lift/spu/flashmp3/x.c", "int stale;\n")
            put(f"{box}/work/lift/gen.new/half.cpp", "int half;\n")
            put(f"{box}/work/fw/gen/x.cpp", "int stale;\n")
    return setup


LIFT = dict(BASE, PS3RECOMP_DIR="{box}/ps3recomp", KZ_EBOOT="{box}/files/EBOOT.elf", KZ_GAME="{box}/files/game",
            KZ_PY="{python}")


def lift_case(name, env=None, title=None, setup=None, **kw):
    # the real extract_spu_modules.py reads the made-up EBOOT and fails, so a stand-in repository would be needed for
    # what comes after it: see whole_lift
    return Case(name, "kzbuild", S, ["lift"], setup or lift(title), dict(LIFT, **(env or {})), norm=norm, **kw)


def whole_root(title):
    """A small tree with the real tools and stand-ins for the lifters, so that the lift goes through to its end."""
    def setup(box):
        lift(title)(box)
        root = f"{box}/root"
        for f in ("VERSION", "tools/kzbuild.py", "tools/edition_map.py", "re/eu/address_map.tsv", "re/function_seeds.txt",
                  "tools/release/toolchain.json"):
            os.makedirs(os.path.dirname(f"{root}/{f}"), exist_ok=True)
            shutil.copy(os.path.join(REPO, f), f"{root}/{f}")
        put(f"{root}/tools/extract_spu_modules.py", STUB)
        put(f"{root}/port/kz1hd/native_ppu/b.cpp", "void func_00AB(ppu_context* ctx)\r\n{\n}\nvoid func_00CD(int)\n")
        put(f"{root}/port/kz1hd/native_ppu/a.cpp", "void func_0012(ppu_context* ctx)\n")
        put(f"{root}/port/kz1hd/native/x.c", "void ab05_spu_func_01F0(spu_context* ctx)\nstatic void y(void)\n")
    return setup


def whole_lift(name, title, env=None, **kw):
    e = dict(LIFT, VEKTA_ROOT="{box}/root", **(env or {}))
    return Case(name, "kzbuild", S, ["lift"], whole_root(title), e, py=["{python}", "{box}/root/tools/kzbuild.py"],
                norm=norm, **kw)


# --------------------------------------------------------------------------------------------------- the run folder
def game(kind="", archive=True, trophies=True):
    def setup(box):
        put(f"{box}/files/EBOOT.elf", b"\x7fELF made up")
        put(f"{box}/files/game/PARAM.SFO", sfo("NPUA80856"))
        if trophies:
            put(f"{box}/files/game/TROPDIR/NPWR00001_00/TROPHY.TRP", "trp")
        if archive:
            psarc(f"{box}/files/data_ps3.psarc", [("/Movies/intro.avi", b"AVI1" * 100), ("/Menu/menu.avi", b"AVI2"),
                                                 ("/levels/l1.core", b"core")])
        if archive == "bad":
            put(f"{box}/files/data_ps3.psarc", b"PSAR" + bytes(60))
        u = f"{box}/work/vfs/PS3_GAME/USRDIR"
        put(f"{u}/save.dat", "mine")
        if kind:
            put(f"{box}/files/game/USRDIR/data_ps3.psarc.edat",
                b"NPD\0" + (4).to_bytes(4, "big") + int(kind).to_bytes(4, "big") + b"x" * 60)
            put(f"{u}/data_ps3.psarc", "stale")
        else:
            put(f"{u}/data_ps3.psarc.edat", b"NPD\0")   # placed by an install up to 0.8
    return setup


VFS = dict(BASE, KZ_GAME="{box}/files/game", KZ_EBOOT="{box}/files/EBOOT.elf", KZ_PSARC="{box}/files/data_ps3.psarc")


def step(name, cmd, setup, env=None, **kw):
    return Case(name, "kzbuild", S, [cmd], setup, dict(VFS, **(env or {})), norm=norm, **kw)


# ------------------------------------------------------------------------------------------------------- the builds
LOG = r"""#!/bin/sh
{ printf '%s' "${0##*/}"; printf ' [%s]' "$@"; echo; echo "  KZ_ZIG=$KZ_ZIG PATH=$PATH"; } >> "$KZ_WORK/build.log"
"""
CMAKE = LOG + r"""
echo "cmake says something"
case "$1" in
  -G) prev=; for a in "$@"; do
        [ "$prev" = -B ] && mkdir -p "$a" && b=$a
        case "$a" in -DCMAKE_INSTALL_PREFIX=*) echo "${a#*=}" > "$b/prefix";; esac
        prev=$a
      done;;
  --install) p=$(cat "$2/prefix"); mkdir -p "$p/lib" "$p/bin"
      case "$2" in
        */zlib) for f in lib/libz.so.1 lib/libz.a lib/libzlib.dll.a lib/libzlibstatic.a bin/libzlib.dll; do
                  echo "$f" > "$p/$f"; done;;
      esac;;
esac
[ -z "$CMAKE_FAILS" ] || [ "$1$CMAKE_FAILS" != -Gyes ] || { echo "no compiler" >&2; exit 1; }
"""
NINJA = LOG + r"""
case "$*" in
  *"-t targets all"*) cat "$KZ_WORK/targets.txt";;
  *"-t query"*) cat "$KZ_WORK/query.txt";;
  *) echo "[1/1] made"; echo "a warning" >&2; exit ${NINJA_RC:-0};;
esac
"""
QUERY = """KZ1HD:
  input: C_EXECUTABLE_LINKER__KZ1HD
    CMakeFiles/KZ1HD.dir/a.c.o
    | ps3recomp/libps3recomp_runtime.a
    | /usr/lib/x.so
    || order/only.a
    CMakeFiles/KZ1HD.dir/a.c.o
  outputs:
    all.o
"""


def build(ed="US", program="KZ1HD"):
    def setup(box):
        for d in ("bin", "work/toolchain-cache/cmake-linux/bin"):
            put(f"{box}/{d}/cmake", CMAKE, 0o755)
        for d in ("bin", "work/toolchain-cache/ninja-linux"):
            put(f"{box}/{d}/ninja", NINJA, 0o755)
        w = f"{box}/work"
        put(f"{w}/lift/gen/ppu_recomp.h")
        put(f"{w}/lift/gen/eboot_id.h", "#define KZ_EBOOT_EDITION_EU 1\n" if ed == "EU" else "")
        put(f"{w}/targets.txt", f"all: phony\n{program}: LINK\nx/a.c.o: C\nx/b.lib: AR\nx/c.txt: Z\n")
        put(f"{w}/query.txt", QUERY)
        # every pin unpacked already: fetch_toolchain has nothing to do
        c = f"{w}/toolchain-cache"
        with open(os.path.join(REPO, "tools", "release", "toolchain.json"), encoding="utf-8") as f:
            pins = {e["name"]: e["sha256"] for e in json.load(f)["components"]}
        put(f"{c}/fetched.json", json.dumps(pins))
        for n in pins:
            os.makedirs(f"{c}/{n}", exist_ok=True)
        os.makedirs(f"{c}/llvm-mingw-linux/bin")
        put(f"{c}/zig/zig", "#!/bin/sh\n", 0o644)
        for n in ("vulkan/vulkan.h", "vk_video/a.h"):
            put(f"{c}/vulkan-headers/include/{n}", n)
        for n in ("libSDL2.a", "libSDL2.la", "libSDL2_test.a", "libSDL2_test.la", "libSDL2.dll.a"):
            put(f"{c}/sdl2/x86_64-w64-mingw32/lib/{n}", n)
        put(f"{c}/sdl2/x86_64-w64-mingw32/bin/SDL2.dll", "dll")
        for f in ("ffmpeg", "ffmpeg-linux"):
            put(f"{c}/{f}/include/libavcodec/avcodec.h", "h")
        for n in ("avcodec-63", "avfilter-1", "avutil-61"):
            put(f"{c}/ffmpeg/bin/{n}.dll", n)
        for n in ("libavcodec.so.63.1.102", "libavfilter.so.1.2.3", "libavutil.so.61.0.1"):
            put(f"{c}/ffmpeg-linux/lib/{n}", n)
        os.symlink("libavcodec.so.63.1.102", f"{c}/ffmpeg-linux/lib/libavcodec.so.63")
        # an earlier build with DLSS, declined since
        for d in ("build", "build-win"):
            for n in ("libnvidia-ngx-dlss.so.310.1.0", "nvngx_dlss.dll", "NVNGX_DLSS.DLL"):
                put(f"{w}/{d}/{n}", "old")
        sdk = f"{box}/sdk/lib"
        put(f"{sdk}/Linux_x86_64/libnvsdk_ngx.a")
        put(f"{sdk}/Linux_x86_64/rel/libnvidia-ngx-dlss.so.310.9.16", "new")
        put(f"{sdk}/Linux_x86_64/rel/other.txt")
        put(f"{sdk}/Windows_x86_64/x64/nvsdk_ngx_s.lib")
        put(f"{sdk}/Windows_x86_64/rel/nvngx_dlss.dll", "new")
    return setup


def built(name, args=(), env=None, setup=None, **kw):
    return Case(name, "kzbuild", S, ["build", *args], setup or build(), dict(BASE, **(env or {})), norm=norm,
                systems=LINUX, **kw)


def but(*gone, base=None):
    """build(), without these paths."""
    def setup(box):
        (base or build())(box)
        for g in gone:
            p = f"{box}/{g}"
            shutil.rmtree(p) if os.path.isdir(p) else os.remove(p)
    return setup


def twice(box):
    """A prefix that is current: the deps step has nothing to do."""
    build()(box)
    sys.path.insert(0, os.path.join(REPO, "tools", "release"))
    import build_linux_deps
    import fetch_toolchain
    put(f"{box}/work/linux-deps/stamp.json", json.dumps(build_linux_deps.stamp_of(fetch_toolchain.load())))
    os.makedirs(f"{box}/work/linux-deps/ffmpeg")
    os.symlink("libavcodec.so.63", f"{box}/work/linux-deps/ffmpeg/libavcodec.so")


PINNED = {"KZ_LINUX_TOOLCHAIN": "pinned"}
NO_LINK = {"KZ_NO_LINK": "1"}
SDK = {"KZ_DLSS_SDK": "{box}/sdk"}
OFFLINE = {"HTTPS_PROXY": "http://127.0.0.1:9", "https_proxy": "http://127.0.0.1:9"}


# ---------------------------------------------------------------------------------------------------- the data step
FAKE_GAME = r"""#!{python}
import os, sys, time
fd = int(os.environ["KZ_KLIC_PIPE"])
def is_open(n):
    try:
        os.fstat(n)
        return True
    except OSError:
        return False
print("open:", [n for n in range(3, 256) if n != fd and is_open(n)])
print("switches:", sorted(k for k in os.environ if k in ("KZ_PTRACER", "PS3_TRACE_X", "RSX_DUMP", "LD_RECORD")))
print("env:", {k: os.environ.get(k) for k in ("PS3RECOMP_VK_WINDOW", "KZ_LOG", "PS3_VFS_ROOT")}, sys.argv[1:], os.getcwd())
sys.stdout.flush()
mode, key = os.environ["FAKE_GAME"], bytes.fromhex(open(os.path.join(os.path.dirname(sys.argv[0]), "key")).read())
if mode == "hang":
    time.sleep(60)
os.write(fd, {"ok": b"KZK1" + key, "short": (b"KZK1" + key)[:19], "long": b"KZK1" + key + b"!", "tag": b"KZK2" + key,
              "zero": b"KZK1" + bytes(16), "none": b"", "stays": b"KZK1" + key}[mode])
if mode == "stays":
    os.close(fd)
    time.sleep(60)
sys.exit(0 if mode == "ok" else 79)
"""
FAKE_RPCS3 = r"""#!{python}
import os, sys
print("Enter KLIC of data_ps3.psarc.edat", flush=True)
tok = sys.stdin.readline().strip()
print("read " + tok, flush=True)
print("right" if tok == open(os.path.join(os.path.dirname(sys.argv[0]), "key")).read().upper() else "wrong", flush=True)
open(sys.argv[-1] + ".unedat", "w").write("not the archive")
"""


def data(box):
    game("3", archive=False)(box)
    os.remove(f"{box}/work/vfs/PS3_GAME/USRDIR/data_ps3.psarc")
    key = os.urandom(16).hex()
    KEYS.add(key)
    put(f"{box}/side/key", key)
    put(f"{box}/side/KZ1HD", FAKE_GAME.replace("{python}", sys.executable), 0o755)
    put(f"{box}/side/rpcs3", FAKE_RPCS3.replace("{python}", sys.executable), 0o755)


def data_case(mode, **kw):
    env = {"FAKE_GAME": mode, "KZ_BIN": "{box}/side/KZ1HD", "KZ_DATA_TIMEOUT": "3", "KZ_PTRACER": "1", "PS3_TRACE_X": "1",
           "RSX_DUMP": "1", "PATH": "{box}/side:" + PATH, "KZ_PSARC": "{box}/files/none.psarc"}
    return step(f"data: the game sends {mode}", "data", data, env, systems=LINUX, ignore=("side/key",), **kw)


CASES = [
    Case("env", "kzbuild", S, ["env"], env=BASE, systems=LINUX),   # there KZ_PY is the Python that runs kzbuild.py
    Case("env, odd paths.env", "kzbuild", S, ["env"], odd_paths, dict(BASE, KZ_PY="{box}/py")),
    Case("env, the environment wins", "kzbuild", S, ["env"], odd_paths, dict(BASE, KZ_EBOOT="/mine", KZ_GAME="",
                                                                             KZ_PY="py")),
    Case("env, a venv", "kzbuild", S, ["env"], venv, BASE, systems=LINUX),
    Case("no step", "kzbuild", S, [], compare=("rc",)),
    Case("a wrong option", "kzbuild", S, ["lift", "--win"], compare=("rc",)),
    # only where the submodule is not checked out: with it the Python patches the whole of ps3recomp
    Case("patch, no submodule", "kzbuild", S, ["patch"], env=BASE,
         systems=() if os.path.isdir(os.path.join(REPO, "third_party", "ps3recomp", "tools")) else ("linux", "windows")),
    patch_case("patch, nothing to do", patched()),
    patch_case("patch, a patch outside the series", patched(new_patch="x")),
    lift_case("lift, no lifters", {"PS3RECOMP_DIR": "{box}/none"}),
    lift_case("lift, no EBOOT", {"KZ_EBOOT": "{box}/none"}),
    lift_case("lift, a title that is no edition", title="NPUA00000"),
    lift_case("lift, KZ_EDITION wrong", {"KZ_EDITION": "JP"}),
    lift_case("lift, the PPU half fails", {"FAIL_IN": "ppu_regcache.py"}),
    lift_case("lift, no such Python", {"KZ_PY": "{box}/none/python"}, systems=LINUX),
    whole_lift("lift, US", "NPUA80856"),
    whole_lift("lift, no PARAM.SFO", None, {"KZ_LEAN_DRAIN": "0"}),
    whole_lift("lift, EU", "NPEA00418"),
    whole_lift("lift, EU by KZ_EDITION", None, {"KZ_EDITION": "EU"}),
    whole_lift("lift, the SPU half fails", "BCES01743", {"FAIL_IN": "build_spu_workloads.py"}),
    # Wine 9 has no CopyFile2, which Windows' Python 3.12 and later copy the trophies with
    step("vfs", "vfs", game(), systems=LINUX),
    step("vfs, no trophies", "vfs", game(trophies=False)),
    step("vfs, the disc's .edat", "vfs", game("3", archive=False), systems=LINUX),
    step("vfs, the disc's .edat, no trophies", "vfs", game("3", archive=False, trophies=False)),
    step("vfs, a Store .edat", "vfs", game("2", archive=False)),
    step("vfs, no archive", "vfs", game(archive=False)),
    step("vfs, no EBOOT", "vfs", game(), {"KZ_EBOOT": "{box}/none"}),
    # the Python names its child (psarc_ls.py), the Rust one says what is wrong with the file
    step("vfs, a bad archive", "vfs", game(archive="bad", trophies=False), compare=("rc", "out", "tree")),
    step("data, nothing to do", "data", game()),
    step("data, a Store .edat", "data", game("2", archive=False)),
    built("build, no lift", setup=but("work/lift/gen/ppu_recomp.h")),
    built("build, system"),
    built("build, system, EU, KZ_BUILD, KZ_MARCH", env={"KZ_BUILD": "{box}/b [1]", "KZ_MARCH": "x86-64-v2"},
          setup=build("EU")),
    built("build, system, DLSS", env=SDK),
    built("build, not the DLSS SDK", env={"KZ_DLSS_SDK": "{box}/bin"}),
    built("build, system, no link", env=NO_LINK),
    built("build, system, no link, no program", env=NO_LINK, setup=build(program="other")),
    built("build, CMake fails", env={"CMAKE_FAILS": "yes"}),
    built("build, Ninja fails", env={"NINJA_RC": "3"}),
    built("build, no CMake", env={"PATH": "{box}/none"}, setup=build()),
    built("build, pinned", env=PINNED),
    built("build, pinned, EU, DLSS", env=dict(PINNED, **SDK), setup=build("EU")),
    built("build, pinned, no link", env=dict(PINNED, **NO_LINK)),
    built("build, pinned, the libraries current", env=PINNED, setup=twice),
    built("build, pinned, a pin not fetched", env=dict(PINNED, **OFFLINE), setup=but("work/toolchain-cache/zig")),
    built("build --win", ["--win"]),
    built("build --win, EU, DLSS", ["--win"], SDK, build("EU")),
    built("build --win, no link", ["--win"], NO_LINK, build(program="KZ1HD.exe")),
    built("build --win, no FFmpeg", ["--win"], OFFLINE, but("work/toolchain-cache/ffmpeg")),
    built("build --win, no FFmpeg, headers there", ["--win"], OFFLINE, lambda box: (
        but("work/toolchain-cache/ffmpeg")(box), put(f"{box}/work/win-headers/libavcodec/avcodec.h", "h"))),
]


def written(*names):
    """The modules the data step calls are in (toolkit/PORTING.md: until then they are todo!())."""
    return not any("todo!()" in open(os.path.join(REPO, "toolkit", "src", n), encoding="utf-8").read() for n in names)


if written("launch.rs", "rpcs3_import.rs", "rpcs3_disc.rs"):
    CASES += [data_case(m) for m in ("ok", "none", "short", "long", "tag", "zero", "hang")]
    CASES += [data_case("stays", timeout=90)]
    CASES += [step("data, no RPCS3", "data", game("3", archive=False), {"KZ_PSARC": "{box}/files/none.psarc"},
                   systems=LINUX)]
if __name__ == "__main__":
    sys.exit("run parity.py kzbuild")
