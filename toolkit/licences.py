#!/usr/bin/env python3
"""The licence texts of what is compiled into toolkit/'s program, in one file the package carries with it:

    python3 toolkit/licences.py            write licenses/Rust-crates-LICENSES.txt
    python3 toolkit/licences.py --check    1 when that file is not what this makes, or NOTICE.md lacks one of the crates

Run it after a change to Cargo.toml or Cargo.lock, with the two release targets installed (rustup target add) and the
crates fetched (a build fetches them). The crates are `cargo tree -e normal,no-proc-macro` of both targets: what the
compiler only runs is not in the program. Of a crate offered under several licences the MIT text is taken (else ISC,
MIT-0, or its one LICENSE). Beside the crates: Rust's standard library, musl (Linux) and the MinGW-w64 runtime
(Windows), linked in statically; their texts come from the Rust toolchain and the pinned llvm-mingw (--mingw).
A crate whose licence is not in OK refuses the file. Exit 0 = ok, 1 = refused, 2 = usage. Standard library only.
"""
import argparse
import glob
import html
import os
import re
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
OUT = os.path.join(ROOT, "licenses", "Rust-crates-LICENSES.txt")
TARGETS = ("x86_64-unknown-linux-musl", "x86_64-pc-windows-gnullvm")
# Licences whose terms a program under the MIT licence can meet by carrying their text. CDLA-Permissive-2.0 is a data
# licence (webpki-roots, Mozilla's list of certificate authorities): its text goes with the data, nothing more.
OK = {"MIT", "MIT-0", "Apache-2.0", "ISC", "BSD-2-Clause", "BSD-3-Clause", "Zlib", "CC0-1.0", "Unlicense",
      "CDLA-Permissive-2.0"}
TAKE = ("LICENSE-MIT", "LICENSE-MIT.txt", "license-mit", "LICENSE-ISC", "LICENSE-MIT0", "LICENSE", "LICENSE.txt",
        "LICENSE.md")
# The crates Rust's own standard library is built from and links into every program (its COPYRIGHT-library.html)
STD = ("cfg-if", "gimli", "hashbrown", "libc", "memchr", "rustc-demangle")
MUSL = "Copyright (c) 2005-2020 Rich Felker, et al.\n\n"


def run(*argv):
    return subprocess.run(argv, cwd=HERE, check=True, capture_output=True, text=True, encoding="utf-8").stdout


def crates():
    """{(name, version): licence expression} of both targets."""
    out = {}
    for t in TARGETS:
        for ln in run("cargo", "tree", "--locked", "-e", "normal,no-proc-macro", "--target", t, "--prefix", "none",
                      "--format", "{p}|{l}").splitlines():
            p, _, lic = ln.partition("|")
            name, version = p.split()[:2]
            if name != "vekta":
                out[name, version[1:]] = lic.replace(" (*)", "").strip()
    return dict(sorted(out.items()))


def refused(expression):
    """The parts of a licence expression that OK does not cover (one licence of each OR is enough)."""
    rx = re.sub(r"[()]", " ", expression.replace("/", " OR "))
    return [a.strip() for a in rx.split(" AND ") if not {x.strip() for x in a.split(" OR ")} & OK]


def text_of(folder):
    for n in TAKE:
        p = os.path.join(folder, n)
        if os.path.isfile(p):
            with open(p, encoding="utf-8") as f:
                return f.read()
    raise SystemExit(f"licences: no licence text in {folder}")


def std_texts(doc):
    """[(title, text)]: the standard library's MIT text and the notices of the crates it is built from."""
    with open(os.path.join(doc, "licenses", "MIT.txt"), encoding="utf-8") as f:
        mit = f.read().split("\n\n", 2)[2]
    out = [("Rust's standard library (MIT OR Apache-2.0), https://github.com/rust-lang/rust",
            "Copyright (c) The Rust Project Contributors\n\n" + mit),
           ("musl, the C library of the Linux program (MIT), https://musl.libc.org", MUSL + mit)]
    with open(os.path.join(doc, "COPYRIGHT-library.html"), encoding="utf-8") as f:
        blocks = html.unescape(re.sub(r"<[^>]+>", "", f.read())).split("\U0001f4e6 ")[1:]
    for b in blocks:
        name = re.match(r"(.+)-\d", b.split("\n", 1)[0]).group(1)
        m = re.search(r"^\s*LICENSE-MIT(?:\.\w+)?\s*$\n(.*?)(?=^\s*[A-Z][A-Z0-9-]{5,}(?:\.\w+)?\s*$|\Z)", b, re.S | re.M)
        if name in STD and m:
            out.append((f"{b.split(chr(10), 1)[0].strip()}, in Rust's standard library (its MIT text)", m.group(1)))
    return out


def build(mingw):
    listed, texts = [], {}
    for (name, version), lic in crates().items():
        if refused(lic):
            raise SystemExit(f"licences: {name} {version}: {lic}: not in OK")
        src = glob.glob(os.path.join(os.environ.get("CARGO_HOME") or os.path.expanduser("~/.cargo"), "registry", "src",
                                     "*", f"{name}-{version}"))
        if not src:
            raise SystemExit(f"licences: {name} {version} is not in cargo's registry: build the program first")
        listed.append(f"  {name} {version}: {lic}")
        texts.setdefault(text_of(src[0]).strip(), []).append(f"{name} {version}")
    more = std_texts(os.path.join(run("rustc", "--print", "sysroot").strip(), "share", "doc", "rust"))
    with open(os.path.join(mingw, "x86_64-w64-mingw32", "share", "mingw32", "COPYING.MinGW-w64-runtime.txt"),
              encoding="utf-8") as f:
        more.append(("The MinGW-w64 runtime, in the Windows program", f.read()))
    for title, text in more:
        texts.setdefault(text.strip(), []).append(title)
    rule = "=" * 100
    head = ("The licences of the libraries inside Project Vekta's program (toolkit/: tools\\vekta.exe, project-vekta).\n"
            "Written by toolkit/licences.py; what each one is for: NOTICE.md. The program itself is MIT (LICENSE).\n\n"
            "The crates, with the licence each one declares (from https://crates.io/crates/NAME):\n\n")
    body = "".join(f"\n{rule}\n{chr(10).join(who)}\n{rule}\n\n{text}\n" for text, who in texts.items())
    lines = (head + "\n".join(listed) + "\n" + body).replace("\r\n", "\n").split("\n")
    return "\n".join(ln.rstrip() for ln in lines)


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--check", action="store_true")
    ap.add_argument("--mingw", help="the pinned llvm-mingw's folder (default: the one whose bin is on PATH)",
                    default=next((os.path.dirname(d) for d in os.environ.get("PATH", "").split(os.pathsep)
                                  if os.path.isfile(os.path.join(d, "x86_64-w64-mingw32-clang"))), None))
    a = ap.parse_args(argv)
    if not a.mingw:
        ap.error("--mingw DIR (or the llvm-mingw's bin on PATH)")
    text = build(a.mingw)
    with open(os.path.join(ROOT, "NOTICE.md"), encoding="utf-8") as f:
        notice = f.read()
    missing = [n for n, _ in crates() if f"`{n}`" not in notice]
    if missing:
        print("licences: NOTICE.md does not name " + ", ".join(missing), file=sys.stderr)
    if a.check:
        with open(OUT, encoding="utf-8") as f:
            same = f.read() == text
        if not same:
            print("licences: licenses/Rust-crates-LICENSES.txt is old: run toolkit/licences.py", file=sys.stderr)
        return 0 if same and not missing else 1
    with open(OUT, "w", encoding="utf-8", newline="\n") as f:
        f.write(text)
    print(f"{OUT}: {text.count(chr(10))} lines")
    return 1 if missing else 0


if __name__ == "__main__":
    sys.exit(main())
