#!/usr/bin/env python3
"""Host test for tools/release/https_open.py: on Windows the port's downloads work with an expired intermediate in the
CA certificate store. A throwaway chain is made with the shape of github.com's since 2026-12-26 (leaf <- YE2 <- Root YE
<- ISRG Root X2 <- ISRG Root X1) and served on localhost; Windows' two stores are stand-ins, CA holding the expired
"Root X2" that Root X1 signed. Python's own default context refuses that server; fetch_toolchain.py, precheck.py and
version_check.py must reach it. A wrong host name, a root not trusted for servers and an unknown root stay refused, a
root Windows adds when asked is picked up, and no script players run calls urllib's urlopen itself. Needs the
openssl program; no network."""
import http.server
import importlib.util
import json
import os
import pathlib
import shutil
import ssl
import subprocess
import sys
import tempfile
import threading
import urllib.error
import urllib.request
from unittest import mock

ROOT = pathlib.Path(__file__).resolve().parents[2]
REL = ROOT / "tools" / "release"
sys.path.insert(0, str(REL))
import fetch_toolchain as ft  # noqa: E402
import https_open  # noqa: E402
import version_check as vc  # noqa: E402

spec = importlib.util.spec_from_file_location("precheck", str(REL / "precheck.py"))
precheck = importlib.util.module_from_spec(spec)
spec.loader.exec_module(precheck)

fails = 0


def check(cond, what):
    global fails
    if not cond:
        fails += 1
        print("FAIL:", what)


if not shutil.which("openssl"):
    sys.exit("test_https_open: FAIL: needs the openssl program")

EXT = """[ca]
basicConstraints=critical,CA:TRUE
keyUsage=critical,keyCertSign,cRLSign
subjectKeyIdentifier=hash
authorityKeyIdentifier=keyid
[leaf]
basicConstraints=critical,CA:FALSE
keyUsage=critical,digitalSignature
extendedKeyUsage=serverAuth
subjectAltName=DNS:localhost
subjectKeyIdentifier=hash
authorityKeyIdentifier=keyid
"""
# "openssl ca" is the one command that takes a start and an end date in every OpenSSL (x509's -not_before is from 3.4,
# and its -days refuses an end before the start on some versions)
CA_CNF = """[ca]
default_ca=dates
[dates]
database=index.txt
new_certs_dir=.
rand_serial=yes
default_md=sha256
policy=names
[names]
commonName=supplied
"""
RELEASES = json.dumps([{"tag_name": "v9.9.9", "html_url": "u", "draft": False}]).encode()


class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.send_header("Content-Length", str(len(RELEASES)))
        self.end_headers()
        if self.command == "GET":
            self.wfile.write(RELEASES)

    do_HEAD = do_GET

    def log_message(self, *a):
        pass


class Server(http.server.ThreadingHTTPServer):
    def handle_error(self, request, client_address):   # a refused handshake is what some checks want
        pass


def refused(url):
    """The certificate error's verify_code, 0 when the request went through."""
    try:
        https_open.urlopen(url, 10).close()
        return 0
    except urllib.error.URLError as e:
        return getattr(e.reason, "verify_code", repr(e))


with tempfile.TemporaryDirectory() as tmp:
    d = pathlib.Path(tmp)
    (d / "ext.cnf").write_text(EXT)
    (d / "ca.cnf").write_text(CA_CNF)
    (d / "index.txt").write_text("")
    (d / "req.cnf").write_text("[req]\ndistinguished_name=dn\n[dn]\n")

    def openssl(*args):
        r = subprocess.run(["openssl", *args], cwd=tmp, capture_output=True, text=True)
        if r.returncode:
            sys.exit(f"test_https_open: FAIL: openssl {' '.join(args)}: {r.stderr}")

    def cert(name, subject, issuer=None, dates=None, section="ca"):
        """name.pem for the key of subject, signed by issuer (a certificate's name; its key is its subject's);
        dates: (start, end) as YYYYMMDDHHMMSSZ, else 30 days from now."""
        key = subject.replace(" ", "")
        if not (d / f"{key}.key").exists():
            openssl("genpkey", "-algorithm", "EC", "-pkeyopt", "ec_paramgen_curve:P-256", "-out", f"{key}.key")
        openssl("req", "-new", "-config", "req.cnf", "-key", f"{key}.key", "-subj", f"/CN={subject}", "-out", "csr")
        if dates:
            openssl("ca", "-batch", "-notext", "-config", "ca.cnf", "-in", "csr", "-cert", f"{issuer}.pem", "-keyfile",
                    f"{issuer}.key", "-startdate", dates[0], "-enddate", dates[1], "-extfile", "ext.cnf",
                    "-extensions", section, "-out", f"{name}.pem")
            return
        by = ["-CA", f"{issuer}.pem", "-CAkey", f"{issuer}.key"] if issuer else ["-signkey", f"{key}.key"]
        serial = str(len(list(d.glob("*.pem"))) + 1)
        openssl("x509", "-req", "-in", "csr", *by, "-set_serial", serial, "-days", "30", "-extfile", "ext.cnf",
                "-extensions", section, "-out", f"{name}.pem")

    def der(name):
        return ssl.PEM_cert_to_DER_cert((d / f"{name}.pem").read_text())

    cert("RootX1", "Root X1")
    cert("RootX2", "Root X2")
    cert("X2-old", "Root X2", "RootX1", ("20200904000000Z", "20250915160000Z"))   # expired: what Windows' CA store kept
    cert("X2-new", "Root X2", "RootX1")            # what the server sends
    cert("RootYE", "Root YE", "RootX2")
    cert("YE2", "YE2", "RootYE")
    cert("leaf", "localhost", "YE2", section="leaf")
    cert("Other", "Other Root")
    (d / "chain.pem").write_text("".join((d / f"{n}.pem").read_text() for n in ("leaf", "YE2", "RootYE", "X2-new")))

    srv = Server(("127.0.0.1", 0), Handler)
    tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    tls.minimum_version = ssl.TLSVersion.TLSv1_2
    tls.load_cert_chain(d / "chain.pem", d / "localhost.key")
    srv.socket = tls.wrap_socket(srv.socket, server_side=True, do_handshake_on_connect=False)
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    url = f"https://localhost:{srv.server_port}/"

    X1, OLD = (der("RootX1"), "x509_asn", True), (der("X2-old"), "x509_asn", True)
    stores, asked = {"ROOT": [X1], "CA": [OLD]}, []
    env = {k: v for k, v in os.environ.items() if not k.lower().endswith("_proxy") and not k.startswith("SSL_CERT")}
    with mock.patch.dict(os.environ, {**env, "no_proxy": "*"}, clear=True), mock.patch.object(sys, "platform", "win32"), \
            mock.patch.object(ssl, "enum_certificates", lambda store: stores[store], create=True), \
            mock.patch.object(https_open, "ask_windows", lambda u, t: bool(asked.append(u))):
        # the bug: Python's own default context, with both stores, takes the expired copy
        try:
            urllib.request.urlopen(url, timeout=10, context=ssl.create_default_context()).close()
            check(False, "the test chain reproduces the bug: Python's default context refuses it")
        except urllib.error.URLError as e:
            check(getattr(e.reason, "verify_code", 0) == 10, f"refused because a certificate has expired: {e}")

        check(https_open.windows_context().minimum_version >= ssl.TLSVersion.TLSv1_2, "TLS 1.2 or newer only")
        try:
            with ft.open_url(url) as r:
                check(r.read() == RELEASES, "fetch_toolchain.py downloads")
        except OSError as e:
            check(False, f"fetch_toolchain.py downloads: {e}")
        with mock.patch.object(precheck, "GITHUB_URL", url):
            err = precheck.Facts().github()
            check(err is None, f"precheck.py's GitHub item gets its answer: {err}")
        with mock.patch.object(vc, "URL", url):
            check(vc.fetch_latest() == ("v9.9.9", "u"), "version_check.py reads the releases")
        check(not asked, "Windows is not asked when the root is there")

        check(refused(url.replace("localhost", "127.0.0.1")) == 64 and not asked,
              "a certificate for another host is refused")   # X509_V_ERR_IP_ADDRESS_MISMATCH
        stores["ROOT"] = [(b"not a certificate", "x509_asn", True), X1]
        check(refused(url) == 0, "an unreadable certificate in the store does not cost the others")
        server_auth, client_auth = ssl.Purpose.SERVER_AUTH.oid, ssl.Purpose.CLIENT_AUTH.oid
        stores["ROOT"] = [(X1[0], "x509_asn", frozenset({server_auth}))]
        check(refused(url) == 0, "a root trusted for servers is used")
        for trust in (frozenset({client_auth}), frozenset()):
            stores["ROOT"] = [(X1[0], "x509_asn", trust)]
            check(refused(url) in https_open.NO_ROOT, f"a root not trusted for servers is not used: {trust}")

        # a root that is not in ROOT yet
        stores["ROOT"], asked[:] = [(der("Other"), "x509_asn", True)], []
        check(refused(url) in https_open.NO_ROOT and asked == [url], "an unknown root is refused; Windows asked once")
        with mock.patch.object(https_open, "ask_windows", lambda u, t: True):
            check(refused(url) in https_open.NO_ROOT, "also when Windows accepts it without adding the root")
        with mock.patch.object(https_open, "ask_windows", lambda u, t: not stores["ROOT"].append(X1)):
            check(refused(url) == 0, "a root Windows added when asked is used")
        with mock.patch.object(https_open, "ask_windows", side_effect=OSError("no winhttp")):
            stores["ROOT"] = []
            check(refused(url) in https_open.NO_ROOT, "without WinHTTP the certificate error is the answer")
    srv.shutdown()

with mock.patch.object(sys, "platform", "linux"), mock.patch.object(urllib.request, "urlopen") as plain:
    https_open.urlopen("https://example.invalid/", 3)
    check(plain.call_args == mock.call("https://example.invalid/", timeout=3), "elsewhere it is urllib's own urlopen")

if sys.platform == "win32":   # the real WinHTTP: every call's types, against a closed port (no network)
    check(https_open.ask_windows("https://127.0.0.1:1/", 2) is False, "WinHTTP: no answer from a closed port")

# installer_art.py's --fetch-fonts is for the maintainer, never on a player's PC, and art.json pins that script's bytes
direct = [p.name for p in sorted(REL.glob("*.py")) if p.name not in ("https_open.py", "installer_art.py") and
          "request.urlopen" in p.read_text(encoding="utf-8")]
check(not direct, f"every request a player's PC makes goes through https_open.py: {direct}")
print("test_https_open:", "FAIL" if fails else "ok")
sys.exit(1 if fails else 0)
