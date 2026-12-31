"""precheck against tools/release/precheck.py, on this PC: space, python, sdl2 and the command line. The items path,
memory, cpu and vulkan wait for check_game_files, firstrun, kzbuild and launch (the cases that name them, and the ones
that run every item). What a healthy or a broken PC gets is a unit test, with made-up answers."""
import os
import re
import stat
import sys

from parity import Case, norm_times

S = "tools/release/precheck.py"


def norm(t):
    # the free space and memory of a PC at work change between the two runs
    t = re.sub(r"[\d.]+ GB (free|available), \d* ?", r"N GB \1, ", t)
    return norm_times(re.sub(r"at least [\d.]+ GB on", "at least N GB on", t))


def files(d):
    os.makedirs(os.path.join(d, "Vekta [1]"))
    os.makedirs(os.path.join(d, "games"))
    for name, said in (("old", "Python 3.9.18"), ("new", "Python 3.13.0")):
        p = os.path.join(d, name)
        with open(p, "w") as f:
            f.write(f"#!/bin/sh\necho {said}\n")
        os.chmod(p, os.stat(p).st_mode | stat.S_IXUSR)


def case(name, *args, only="", **kw):
    kw.setdefault("env", {})
    kw["env"] = {"KZ_PY": "{python}", **kw["env"]}
    return Case(name, "precheck", S, [*args, *(["--only", only] if only else [])], files, norm=norm, **kw)


L = {"systems": ("linux",)}
W = {"systems": ("windows",)}
CASES = [
    case("space", "--work", "{box}/work dir \u00e9", "--need-bytes", "1000", only="space"),
    case("space, no need given", "--root", "{box}", only="space"),
    case("space, too much", "--root", "{box}", "--need-bytes", "900000000000000000", only="space"),
    case("space, the game on another drive", "--game", "/proc/version", "--root", "{box}", only="space", **L),
    case("space, KZ_WORK", "--root", "{box}", only="space", env={"KZ_WORK": "{box}/w"}),
    case("python and SDL2", only="python, sdl2", **L),
    case("items of the other system", only="vcruntime unpack" if os.name != "nt" else "python sdl2", **L),
    case("the runtime and the unpacker", only="vcruntime,unpack", **W),
    case("an unknown item", only="space,nope,no"),
    case("a wrong size", "--need-bytes", "-5"),
    case("not a size", "--need-bytes", "many", compare=("rc", "out")),
    # wait for the other modules
    case("path", "--root", "{box}", only="path"),
    case("path, a bad name", "--root", "{box}/Vekta [1]", only="path"),
    case("path, a file system in memory", "--root", "/dev/shm", "--work", "{box}", only="path", **L),
    case("path, programs cannot start", "--root", "/proc", "--work", "/proc/sys", "--game", "/dev", only="path", **L),
    case("memory", only="memory"),
    case("cpu", only="cpu"),
    case("cpu, a level above this one", only="cpu", env={"KZ_MARCH": "x86-64-v4"}),
    case("cpu, no level", only="cpu", env={"KZ_MARCH": "native"}),
    case("vulkan", only="vulkan"),
    case("everything", "--work", "{box}/work", "--game", "{box}/games"),
]
if __name__ == "__main__":
    sys.exit("run parity.py precheck")
