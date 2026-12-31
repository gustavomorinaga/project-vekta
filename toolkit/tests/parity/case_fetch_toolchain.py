"""fetch-toolchain against tools/release/fetch_toolchain.py: made-up archives from an https server on this machine (its
certificate is made here and trusted through SSL_CERT_FILE), the refusals, and the manifest's rules."""
import atexit
import hashlib
import http.server
import io
import json
import os
import shutil
import ssl
import subprocess
import tarfile
import tempfile
import threading
import zipfile

from parity import Case

S = "tools/release/fetch_toolchain.py"
TOP = tempfile.mkdtemp(prefix="parity-https-")
atexit.register(shutil.rmtree, TOP, True)
HOUR = 1700000000


# ---------------------------------------------------------------------------------------------------- the archives
def zipped(members):
    b = io.BytesIO()
    with zipfile.ZipFile(b, "w", zipfile.ZIP_DEFLATED) as z:
        for name, data, mode in members:
            i = zipfile.ZipInfo(name, (2024, 1, 2, 3, 4, 6))
            i.external_attr = mode << 16
            i.compress_type = zipfile.ZIP_DEFLATED if len(data) > 20 else zipfile.ZIP_STORED
            z.writestr(i, data)
    return b.getvalue()


def tarred(kind, members, fmt=tarfile.PAX_FORMAT):
    """members: (name, bytes | None for a folder | "-> to" | "=> to" for links, mode)"""
    b = io.BytesIO()
    with tarfile.open(fileobj=b, mode="w:" + kind, format=fmt) as t:
        for name, data, mode in members:
            i = tarfile.TarInfo(name)
            i.mode, i.mtime = mode, HOUR
            if data is None:
                i.type = tarfile.DIRTYPE
            elif isinstance(data, str):
                i.type = tarfile.SYMTYPE if data[:2] == "->" else tarfile.LNKTYPE
                i.linkname = data[3:]
            else:
                i.size = len(data)
            t.addfile(i, io.BytesIO(data) if isinstance(data, bytes) else None)
    return b.getvalue()


BIG = b"".join(hashlib.sha256(b"%d" % i).digest() + b"the same words " * 9 for i in range(12000))
TREE = [("top/", b"", 0o755), ("top/bin/tool", b"#!/bin/sh\n" * 9, 0o755), ("top/doc/a b.txt", b"text", 0o644),
        ("top/./big", BIG, 0), ("top/caf\u00e9.txt", b"e", 0o444), ("top/empty/", b"", 0o755), ("loose", b"", 0o600)]
LONG = "top/" + "a-long-folder-name/" * 9 + "file"
TAR = [("top", None, 0o755), ("top/bin", None, 0o700), ("top/bin/tool-1.2", b"#!/bin/sh\n" * 9, 0o755),
       ("top/bin/tool", "-> tool-1.2", 0o777), ("top/lib/hard", "=> top/bin/tool-1.2", 0o755), ("top/big", BIG, 0o400),
       (LONG, b"long", 0o644), ("top/up", "-> bin/../big", 0o777), ("./top/dot", b"dot", 0o644),
       ("top/caf\u00e9", b"e", 0o644)]
FILES = {
    "a-1.0.zip": zipped(TREE),
    "b.tar.gz": tarred("gz", TAR),
    "c.tar.xz": tarred("xz", TAR, tarfile.GNU_FORMAT),
    "dots.zip": zipped([("ok", b"ok", 0o644), ("a/../../out", b"no", 0o644)]),
    "drive.zip": zipped([("C:/out", b"no", 0o644)]),
    "back.zip": zipped([("in\\side", b"yes", 0o644), ("..\\out", b"no", 0o644)]),
    "link.zip": zipped([("link", b"/etc/passwd", 0o120777)]),
    "abs.tar.gz": tarred("gz", [("/out", b"no", 0o644)]),
    "dots.tar.gz": tarred("gz", [("a/../b", b"no", 0o644)]),
    "up.tar.gz": tarred("gz", [("a/l", "-> ../../out", 0o777)]),
    "root.tar.xz": tarred("xz", [("ok", b"ok", 0o644), ("l", "-> /etc", 0o777)]),
    "hardup.tar.gz": tarred("gz", [("l", "=> ../out", 0o777)]),
    "set/1.0/LICENSE.txt": b"the licence\n",
    "set/1.0/lib/lin.so": b"linux" * 100,
    "set/1.0/lib/win.dll": b"windows" * 100,
}
FILES["cut.tar.gz"] = FILES["b.tar.gz"][:-5000]
FILES["cut.zip"] = FILES["a-1.0.zip"][:-100]


# ------------------------------------------------------------------------------------------------------ the server
class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        p = self.path.lstrip("/").split("?")[0]
        if p.startswith("moved/"):
            self.send_response(302)
            self.send_header("Location", "/" + p[6:] + "?x=1")
            self.send_header("Content-Length", "0")
            self.end_headers()
            return
        body = FILES.get(p.replace("short/", ""))
        # what the tool says it is, without its version
        if body is None or self.headers["User-Agent"] != "project-vekta-fetch":
            self.send_error(404 if body is None else 400)
            return
        self.send_response(200)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body[:-1000] if p.startswith("short/") else body)
        self.close_connection = True

    def log_message(self, *a):
        pass


def serve():
    def ssl_cmd(*a):
        subprocess.run(["openssl", *a], cwd=TOP, check=True, capture_output=True)
    ssl_cmd("req", "-x509", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:prime256v1", "-nodes", "-days", "2",
            "-subj", "/CN=parity", "-keyout", "ca.key", "-out", "ca.pem", "-addext", "keyUsage=critical,keyCertSign")
    ssl_cmd("req", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:prime256v1", "-nodes", "-subj", "/CN=localhost",
            "-keyout", "s.key", "-out", "s.csr")
    with open(os.path.join(TOP, "ext"), "w") as f:
        f.write("subjectAltName=DNS:localhost,IP:127.0.0.1\nauthorityKeyIdentifier=keyid\n")
    ssl_cmd("x509", "-req", "-in", "s.csr", "-CA", "ca.pem", "-CAkey", "ca.key", "-CAcreateserial", "-days", "2",
            "-extfile", "ext", "-out", "s.pem")
    ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    ctx.load_cert_chain(os.path.join(TOP, "s.pem"), os.path.join(TOP, "s.key"))
    s = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    s.socket = ctx.wrap_socket(s.socket, server_side=True)
    s.handle_error = lambda *a: None   # a client that hangs up on a bad certificate
    threading.Thread(target=s.serve_forever, daemon=True).start()
    return f"https://localhost:{s.server_address[1]}"


URL = serve()


# ----------------------------------------------------------------------------------------------------- the manifest
def sha(b):
    return hashlib.sha256(b).hexdigest()


def entry(name, file, host="any", **kw):
    kind = next(k for k in ("zip", "tar.gz", "tar.xz") if file.endswith(k))
    e = {"name": name, "host": host, "version": "1.0", "pin": "v1.0", "release_page": "https://x.org/" + name,
         "url": f"{URL}/{file}", "sha256": sha(FILES[file]), "archive": kind, "license": "MIT", "strip_top": True}
    e.update(kw)
    return e


def pin(file, **kw):
    return dict({"path": file, "os": "any", "size": len(FILES["set/1.0/" + file]), "sha256": sha(FILES["set/1.0/" + file])},
                **kw)


SET = {"name": "sdk", "version": "1.0", "pin": "v1", "release_page": "https://x.org", "license": "own", "consent": "ask",
       "license_url": "https://x.org/{version}/LICENSE.txt", "license_file": "LICENSE.txt",
       "url": URL + "/set/{version}/{path}",
       "files": [pin("LICENSE.txt"), pin("lib/lin.so", os="linux"), pin("lib/win.dll", os="windows")]}
GOOD = [entry("a", "a-1.0.zip", url=URL + "/a-{version}.zip"), entry("b", "b.tar.gz", "linux"),
        entry("c", "c.tar.xz", "windows"), entry("whole", "b.tar.gz", "native", strip_top=False)]


def manifest(entries=GOOD, sets=(SET,), extra=None):
    def setup(box):
        with open(os.path.join(box, "m.json"), "w", encoding="utf-8", newline="\n") as f:
            json.dump(dict({"format": 1, "components": entries, "file_sets": list(sets)}, **(extra or {})), f, indent=2)
    return setup


def case(name, args=(), setup=manifest(), env=None, **kw):
    e = dict({"SSL_CERT_FILE": os.path.join(TOP, "ca.pem")}, **(env or {}))
    return Case(name, "fetch-toolchain", S, ["--manifest", "{box}/m.json", "--cache", "{box}/c", *args], setup, e, **kw)


def one(name, file, **kw):
    return case(name, setup=manifest([entry("x", file, **{k: kw.pop(k) for k in ("url", "sha256") if k in kw})]), **kw)


def have(done, downloads=(), entries=GOOD):
    """A cache with these trees, and these downloads (name: bytes)."""
    def setup(box):
        manifest(entries)(box)
        os.makedirs(f"{box}/c/downloads")
        pins = {e["name"]: e["sha256"] for e in entries}
        for n, right in done.items():
            os.makedirs(f"{box}/c/{n}")
            with open(f"{box}/c/{n}/mine", "w") as f:
                f.write("kept or not")
            pins[n] = pins[n] if right else "0" * 64
        with open(f"{box}/c/fetched.json", "w") as f:
            json.dump({n: pins[n] for n in done}, f)
        for n, b in dict(downloads).items():
            with open(f"{box}/c/downloads/{n}", "wb") as f:
                f.write(b)
    return setup


def text(t):
    def setup(box):
        with open(os.path.join(box, "m.json"), "w") as f:
            f.write(t)
    return setup


OWN = "https://github.com/gustavomorinaga/project-vekta/releases/download/"
BAD = [entry("a", "a-1.0.zip", "mars"), entry("a", "a-1.0.zip"), entry("B_", "b.tar.gz", archive="rar"),
       entry("h", "b.tar.gz", sha256="ABC"), entry("u", "b.tar.gz", url="http://x.org/u.zip"), {"name": "few"}, {},
       entry("fill", "b.tar.gz", sha256="TO-FILL"), entry("conf", "b.tar.gz", url="TO-CONFIRM", version="TO-CONFIRM"),
       entry("up", "b.tar.gz", upstream_url="http://x.org/b.tar.gz"),
       entry("up2", "b.tar.gz", url=OWN + "d/b-{version}.tar.gz", upstream_url="https://x.org/c-{version}.tar.gz"),
       entry("up3", "b.tar.gz", url=OWN + "d/b-{version}.tar.gz", upstream_url="https://x.org/b-{version}.tar.gz"),
       entry("own", "b.tar.gz", url=OWN + "d/b.tar.gz", build="tools/none.py"),
       entry("own2", "b.tar.gz", url=OWN + "d/b.tar.gz", build="tools/kzbuild.py")]
BAD_SETS = [{"name": "s"}, dict(SET, name="a"), dict(SET, name="s1", url="https://x.org/x", license_url="ftp://x"),
            dict(SET, name="s2", files=[pin("LICENSE.txt"), pin("LICENSE.txt"), pin("lib/lin.so", path="../it's"),
                                        pin("lib/lin.so", os="mac"), pin("lib/win.dll", size=0),
                                        pin("lib/win.dll", path="a//b", sha256="x")])]
TO_FILL = [entry("before", "a-1.0.zip"), entry("x", "b.tar.gz", sha256="TO-FILL"), entry("y", "b.tar.gz", sha256="TO-FILL")]
POSIX = ("linux",)   # links in archives: Windows needs a right for them, and Wine makes none

CASES = [
    case("the default host", systems=POSIX),
    case("a zip", ["--only", "a"]),
    case("--host windows", ["--host", "windows"], systems=POSIX),
    case("--host native, the top folder kept", ["--host=native"], systems=POSIX),
    case("--host all", ["--host", "all"], systems=POSIX),
    case("KZ_WORK", env={"KZ_WORK": "{box}/w"}, systems=POSIX),
    Case("the default cache", "fetch-toolchain", S, ["--manifest", "{box}/m.json", "--only", "a"], manifest(),
         {"SSL_CERT_FILE": os.path.join(TOP, "ca.pem"), "KZ_WORK": "{box}/w"}),
    case("a tree that is current is kept", setup=have({"a": True, "b": False}), systems=POSIX),
    case("a download that is the pin is used", ["--offline"], systems=POSIX,
         setup=have({}, {"a-1.0.zip": FILES["a-1.0.zip"], "b.tar.gz": FILES["b.tar.gz"]})),
    case("a download that is not the pin", ["--only", "a"], setup=have({"a": False}, {"a-1.0.zip": b"old"})),
    case("--offline, nothing there", ["--offline"], setup=have({}, {"a-1.0.zip": b"old"})),
    case("an unknown name", ["--only", "a,zz,b,aa"]),
    case("not the pin", setup=manifest([entry("x", "a-1.0.zip", sha256="0" * 64), entry("y", "a-1.0.zip")])),
    case("TO-FILL refused", setup=manifest(TO_FILL)),
    case("--fill", ["--fill", "--only", "x"], setup=manifest(TO_FILL), systems=POSIX),
    case("--fill and --offline", ["--fill", "--offline"], compare=("rc", "out", "tree")),
    case("TO-CONFIRM refused", setup=manifest([entry("x", "a-1.0.zip", url="TO-CONFIRM")])),
    one("a redirect", "a-1.0.zip", url=URL + "/moved/a-1.0.zip"),
    one("404", "a-1.0.zip", url=URL + "/none.zip"),
    one("nobody listens", "a-1.0.zip", url="https://localhost:9/a.zip", systems=POSIX),
    # there: the hash of what came is not the pin; here: the connection ended early (the .part file stays)
    one("a download cut short", "a-1.0.zip", url=URL + "/short/a-1.0.zip", compare=("rc", "out")),
    one("a certificate nobody signed", "a-1.0.zip", env={"SSL_CERT_FILE": "/dev/null"}, compare=("rc", "out", "tree"),
        systems=POSIX),
    *(one(f"unsafe: {n}", n) for n in ("dots.zip", "drive.zip", "back.zip", "link.zip", "abs.tar.gz", "dots.tar.gz",
                                       "up.tar.gz", "root.tar.xz", "hardup.tar.gz")),
    # an archive with the pinned hash that is cut: a traceback there, a line here
    one("cut.tar.gz", "cut.tar.gz", compare=("rc",)),
    one("cut.zip", "cut.zip", compare=("rc",)),
    case("--check", ["--check"]),
    case("--check --strict", ["--check", "--strict"], setup=manifest(TO_FILL)),
    case("--check, all that can be wrong", ["--check"], setup=manifest(BAD, BAD_SETS, {"format": 2})),
    case("--check --strict, all that can be wrong", ["--check", "--strict"], setup=manifest(BAD, BAD_SETS)),
    case("a wrong manifest", setup=manifest(BAD, BAD_SETS)),
    case("no manifest", setup=lambda box: None),
    case("not JSON", setup=text("{"), compare=("rc", "out", "tree")),
    case("an empty manifest", setup=text("{}"), args=["--check"]),
    Case("the repository's manifest", "fetch-toolchain", S, ["--check", "--strict"]),
    Case("the repository's manifest, offline", "fetch-toolchain", S, ["--host", "all", "--offline", "--cache", "{box}/c"]),
    case("--set, no consent", ["--set", "sdk"]),
    case("--set, the licence", ["--set", "sdk", "--license-only"]),
    case("--set, accepted", ["--set", "sdk", "--accept-license", "--os", "linux"]),
    case("--set --os windows", ["--set", "sdk", "--accept-license", "--os", "windows"]),
    case("--set --offline", ["--set", "sdk", "--accept-license", "--offline"]),
    case("--set, no licence file", ["--set", "sdk", "--license-only"], manifest(sets=[dict(SET, license_file="no")])),
    case("--set, not the pin", ["--set", "sdk", "--accept-license"],
         manifest(sets=[dict(SET, files=[pin("LICENSE.txt"), pin("lib/lin.so", size=3), pin("lib/win.dll", size=3)])])),
    case("--set, unknown", ["--set", "dlss"]),
    case("--os mac", ["--os", "mac"], compare=("rc", "out", "tree")),
    case("an option nobody has", ["--now"], compare=("rc", "out", "tree")),
]
