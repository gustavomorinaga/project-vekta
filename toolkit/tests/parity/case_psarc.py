"""psarc-ls against tools/psarc_ls.py, on a small archive made here (no game data)."""
import os
import struct
import sys
import zlib

from parity import Case


def psarc(path, files, block=65536):
    names = "\n".join(n for n, _ in files).encode()
    data, ents, blocks = b"", [], []
    for body in [names] + [b for _, b in files]:
        ents.append((len(blocks), len(body), len(data)))
        for i in range(0, len(body), block):
            raw = body[i:i + block]
            z = zlib.compress(raw)
            if len(z) >= len(raw):
                z = raw
            blocks.append(len(z) % block)
            data += z
    toc = 32 + 30 * len(ents) + 2 * len(blocks)
    b = struct.pack(">4sI4sIIIII", b"PSAR", 0x10004, b"zlib", toc, 30, len(ents), block, 0)
    for i, n, off in ents:
        b += bytes(16) + struct.pack(">I", i) + n.to_bytes(5, "big") + (off + toc).to_bytes(5, "big")
    with open(path, "wb") as f:
        f.write(b + b"".join(struct.pack(">H", x) for x in blocks) + data)


def box(d):
    # incompressible and exactly one block long: a block of size 0 in the table, stored as it is
    noise = bytes((i * i * 31 + i // 7) & 255 for i in range(65536))
    noise = b"".join(zlib.compress(noise[i:i + 9], 9) for i in range(0, 65536, 9))[:65536]
    psarc(os.path.join(d, "a.psarc"), [("/a/one.txt", b"one" * 50000), ("/Movies/Two.bik", noise + b"x"), ("/empty", b"")])


def cut(d):
    box(d)
    os.truncate(os.path.join(d, "a.psarc"), 700)


S = "tools/psarc_ls.py"
CASES = [
    Case("list", "psarc-ls", S, ["{box}/a.psarc"], box),
    Case("extract", "psarc-ls", S, ["{box}/a.psarc", "{box}/out", "MOVIES", ".txt"], box, compare=("rc", "out", "tree")),
    Case("cut short", "psarc-ls", S, ["{box}/a.psarc", "{box}/out", "Two"], cut, compare=("rc",)),
]
if __name__ == "__main__":
    sys.exit("run parity.py psarc")
