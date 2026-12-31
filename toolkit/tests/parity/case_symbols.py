"""symbols against tools/release/symbols.py: a PE and an ELF made here, whole and damaged."""
import os
import struct

from parity import Case

LIFTED = b"_Z13func_0037DE70P11ppu_context"
FRAMES = "".join(f"[kz-crash] #{i} KZ1HD{'.exe' if i % 2 else ''}+0x{off:x}\r\n" for i, off in enumerate(
    [0, 0xFFF, 0x1000, 0x1040, 0x1050, 0x10FF, 0x1104, 0x11FF, 0x1200, 0x5000, 1 << 63, 1 << 90])) + \
    "#3 ntdll.dll+0x1050\nmodule: kz1hd.exe+0x1040 KZ1HD+0x1\nno frame é\x0clast +0x1 KZ1HD+0x1044"


def pe(at=0x400, count=7):
    long = LIFTED + b"\0" + b"open"
    syms = [struct.pack("<8sIhHBB", b".text", 0, 1, 0, 3, 1), b"\0" * 18,
            struct.pack("<8sIhHBB", b"\0\0\0\0" + struct.pack("<I", 4), 0x40, 1, 0x20, 2, 0),
            struct.pack("<8sIhHBB", b"helper", 0x100, 1, 0x20, 3, 0),
            struct.pack("<8sIhHBB", b"eightchr", 0x180, 1, 0, 6, 0),
            struct.pack("<8sIhHBB", b"\0\0\0\0" + struct.pack("<I", 5 + len(LIFTED)), 0x1C0, 1, 0, 2, 0),
            struct.pack("<8sIhHBB", b"absval", 0x10, -1, 0, 2, 0)]
    b = bytearray(0x400)
    b[0:2] = b"MZ"
    struct.pack_into("<I", b, 0x3C, 0x40)
    b[0x40:0x44] = b"PE\0\0"
    struct.pack_into("<HHIIIHH", b, 0x44, 0x8664, 1, 0, at, count, 0, 0x22)
    struct.pack_into("<8sIIIIIIHHI", b, 0x58, b".text", 0x200, 0x1000, 0x200, 0x200, 0, 0, 0, 0, 0x60000020)
    return bytes(b) + b"".join(syms) + struct.pack("<I", 4 + len(long)) + long


def elf(symtab=2, base=0x400000):
    names = b"\0" + LIFTED + b"\0_ZN3foo3barEv\0v\xc3\xa9\0last"
    syms = [(0, 0, 0, 0, 0, 0), (1, 0x12, 0, 1, base + 0x1040, 0x20), (33, 2, 0, 1, base + 0x1100, 0),
            (47, 0x12, 0, 1, base + 0x1180, 8), (1, 1, 0, 1, base + 0x1000, 8), (51, 2, 0, 1, base + 0x11F0, 0),
            (1, 2, 0, 0, base + 0x1008, 8)]
    data = b"".join(struct.pack("<IBBHQQ", *s) for s in syms)
    b = bytearray(0x200)
    b[:6] = b"\x7fELF\x02\x01"
    struct.pack_into("<QQ", b, 0x20, 0x40, 0x100)
    struct.pack_into("<HHHH", b, 0x36, 56, 2, 64, 4)
    struct.pack_into("<IIQQ", b, 0x40, 1, 5, 0, base + 0x234)
    struct.pack_into("<IIQQ", b, 0x40 + 56, 6, 5, 0, 0x40)
    for i, s in enumerate([(0,) * 10, (0, 1, 6, base + 0x1000, 0, 0x200, 0, 0, 0, 0),
                           (0, symtab, 0, 0, 0x200, len(data), 3, 0, 8, 24),
                           (0, 3, 0, 0, 0x200 + len(data), len(names), 0, 0, 1, 0)]):
        struct.pack_into("<IIQQQQIIQQ", b, 0x100 + 64 * i, *s)
    return bytes(b) + data + names


def box(exe):
    def setup(d):
        for n, b in (("exe", exe), ("a.txt", FRAMES.encode()), ("b.txt", FRAMES.encode() + b"\xff\n")):
            with open(os.path.join(d, n), "wb") as f:
                f.write(b)
    return setup


def case(name, exe, args=("{box}/exe", "{box}/a.txt", "{box}/b.txt"), **kw):
    return Case(name, "symbols", "tools/release/symbols.py", list(args), box(exe), **kw)


def poke(b, at, v):
    return b[:at] + v + b[at + len(v):]


CASES = [
    case("pe", pe()), case("elf", elf()), case("elf at 0", elf(base=0)), case("stripped pe", pe(0, 0)),
    case("stripped elf", elf(symtab=1)), case("no executable", b"#!/bin/sh"), case("empty", b""),
    case("elf 32", poke(elf(), 4, b"\1")), case("pe, no PE", poke(pe(), 0x40, b"NE")),
    case("elf, its link", poke(elf(), 0x100 + 128 + 40, b"\x09")),
    case("elf, a size", poke(elf(), 0x100 + 128 + 32, b"\xff" * 8)),
    case("elf, an offset", poke(elf(), 0x100 + 192 + 24, b"\xff" * 8)),
    case("pe, a name", poke(pe(), 0x400 + 36 + 4, b"\xff\xff\xff\xff")),
    case("pe, a section", poke(pe(), 0x400 + 36 + 12, b"\x07\0")),
    *(case(f"pe cut at {n}", pe()[:n]) for n in (2, 0x3E, 0x42, 0x50, 0x70, 0x400, 0x410, 0x480, 0x490)),
    *(case(f"elf cut at {n}", elf()[:n]) for n in (4, 6, 0x24, 0x3E, 0x60, 0x180, 0x210, 0x2A0, 0x2B0)),
    case("no file", b"", ["{box}/none", "{box}/a.txt"]),
    case("no report", pe(), ["{box}/exe"], compare=("rc", "out", "tree")),       # the usage names another program
    case("a missing report", pe(), ["{box}/exe", "{box}/a.txt", "{box}/none"], compare=("rc", "out", "tree")),
]
if __name__ == "__main__":
    raise SystemExit("run parity.py symbols")
