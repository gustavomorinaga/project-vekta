#!/usr/bin/env python3
"""urlopen for the port's own HTTPS requests (fetch_toolchain.py, precheck.py, version_check.py),
with a certificate check that works on every Windows PC. Everywhere else it is urllib's own urlopen.

On Windows, Python's default context trusts what is in the ROOT and in the CA certificate stores. CA holds
intermediates that Windows collected over the years, expired ones included, and OpenSSL prefers a certificate of its
trusted set to the one the server sends: with the "ISRG Root X2" that ISRG Root X1 signed and that expired on
2025-09-15 in CA, github.com (whose chain goes through ISRG Root X2 since 2026-12-26) failed with
CERTIFICATE_VERIFY_FAILED, "certificate has expired" (seen 2026-12-28). So only ROOT is trusted here; the
intermediates come from the server, as TLS asks. The certificate, its dates and the host name are checked as before.

ROOT may also lack a root that Windows trusts: Windows gets many of them from Windows Update the first time one of its
own programs meets them, and Python only reads what is there already. When a request fails for a root that is not
there, Windows itself (WinHTTP) is asked for the same address once, with its own certificate check, and the request is
made once more with ROOT read again. What Windows answered decides nothing: the second request is checked in full.
ASSUMPTION: that this makes Windows add the root is from Microsoft's and others' descriptions, not yet seen on a PC
without it; when it does not, the first error stands.

Standard library only, Python 3.10+.
"""
import ssl
import sys
import urllib.error
import urllib.parse
import urllib.request

# OpenSSL's X509_V_ERR_* for "the chain does not end in a trusted root"
NO_ROOT = (2, 19, 20, 21)


def windows_context():
    """A client context (certificate and host name checked) that trusts Windows' ROOT store and not its CA store."""
    ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)   # CERT_REQUIRED and check_hostname
    ctx.minimum_version = ssl.TLSVersion.TLSv1_2
    ctx.verify_flags |= ssl.VERIFY_X509_PARTIAL_CHAIN | ssl.VERIFY_X509_STRICT   # as ssl.create_default_context
    for der, encoding, trust in ssl.enum_certificates("ROOT"):
        # trust: True (any use), or the uses this root is trusted for
        if encoding == "x509_asn" and (trust is True or ssl.Purpose.SERVER_AUTH.oid in trust):
            try:
                ctx.load_verify_locations(cadata=der)
            except ssl.SSLError:
                pass   # one unreadable certificate does not cost the others
    ctx.set_default_verify_paths()   # SSL_CERT_FILE and SSL_CERT_DIR, as Python's default context
    return ctx


def ask_windows(url, timeout):
    """One HEAD request made by Windows (WinHTTP, which follows redirects). True when Windows accepted the answer."""
    import ctypes
    u = urllib.parse.urlsplit(url)
    path = (u.path or "/") + (f"?{u.query}" if u.query else "")
    ptr, text, num = ctypes.c_void_p, ctypes.c_wchar_p, ctypes.c_uint32
    w = ctypes.WinDLL("winhttp")
    for name, res, args in (("WinHttpOpen", ptr, (text, num, text, text, num)),
                            ("WinHttpSetTimeouts", ctypes.c_int, (ptr,) + (ctypes.c_int,) * 4),
                            ("WinHttpConnect", ptr, (ptr, text, ctypes.c_uint16, num)),
                            ("WinHttpOpenRequest", ptr, (ptr, text, text, text, text, ptr, num)),
                            ("WinHttpSendRequest", ctypes.c_int, (ptr, text, num, ptr, num, num, ctypes.c_size_t)),
                            ("WinHttpReceiveResponse", ctypes.c_int, (ptr, ptr)),
                            ("WinHttpCloseHandle", ctypes.c_int, (ptr,))):
        f = getattr(w, name)
        f.restype, f.argtypes = res, args
    handles = []
    try:
        session = w.WinHttpOpen("project-vekta", 4, None, None, 0)   # 4: the system's proxy settings
        handles.append(session)
        if not session or not w.WinHttpSetTimeouts(session, *(int(timeout * 1000),) * 4):
            return False
        server = w.WinHttpConnect(session, u.hostname, u.port or 443, 0)
        handles.append(server)
        if not server:
            return False
        request = w.WinHttpOpenRequest(server, "HEAD", path, None, None, None, 0x00800000)   # WINHTTP_FLAG_SECURE
        handles.append(request)
        return bool(request and w.WinHttpSendRequest(request, None, 0, None, 0, 0, 0)
                    and w.WinHttpReceiveResponse(request, None))
    finally:
        for h in reversed(handles):
            if h:
                w.WinHttpCloseHandle(h)


def urlopen(req, timeout):
    """urllib.request.urlopen(req, timeout=timeout) with the certificate check described above."""
    if sys.platform != "win32":
        return urllib.request.urlopen(req, timeout=timeout)
    try:
        return urllib.request.urlopen(req, timeout=timeout, context=windows_context())
    except urllib.error.URLError as e:
        if getattr(e.reason, "verify_code", None) not in NO_ROOT:
            raise
        try:
            asked = ask_windows(req if isinstance(req, str) else req.full_url, timeout)
        except (OSError, AttributeError):   # no WinHTTP: the first error is the answer
            asked = False
        if not asked:
            raise
    return urllib.request.urlopen(req, timeout=timeout, context=windows_context())
