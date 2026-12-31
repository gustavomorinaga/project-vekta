"""version-check against tools/release/version_check.py: the .ini it reads and writes, and the day's answer it keeps.
Nothing here asks GitHub: the state file is always today's."""
import datetime
import json
import os

from parity import Case

S = "tools/release/version_check.py"
# the parity environment's TZ is UTC-3, three hours ahead of UTC
TODAY = (datetime.datetime.now(datetime.timezone.utc) + datetime.timedelta(hours=3)).date().isoformat()
ON = {"KZ_VERSION_CHECK": "1"}


def box(ini=None, version="0.5.0\n", state=None):
    def setup(d):
        os.makedirs(os.path.join(d, "work"))
        for name, text in (("vekta-install.ini", ini), ("VERSION", version), ("work/version-check.json", state)):
            if text is not None:
                with open(os.path.join(d, name), "wb") as f:
                    f.write(text if isinstance(text, bytes) else text.encode())
    return setup


def day(tag, url="https://example.invalid/x"):
    return json.dumps({"day": TODAY, "tag": tag, "url": url})


def case(name, setup, *args, **kw):
    return Case(name, "version-check", S, ["--root", "{box}", *args], setup, **kw)


INIS = {
    "none": None, "empty": "", "on": "[update]\ncheck=1\n", "off": "[update]\ncheck=0\n",
    "the setup's": "[install]\r\nportable=1\r\n[update]\r\ncheck=1\r\n", "a BOM": "\ufeff[update]\nCheck : 1 \n",
    "comments": "; a\n# b\n[install]\n; c\nportable = 0 ; not a comment\nPath = C:\\Users\\José = x\n\n\n[Update]\ncheck=1\n",
    "a longer value": "[install]\nnote = one\n  two\n\n  three\n\nportable=1\n[update]\n  check = 1\n",
    "the default": "[DEFAULT]\ncheck=1\nx=2\n[update]\n", "the default alone": "[DEFAULT]\ncheck=1\n",
    "no value": "[install]\nportable\nnext=1\n[update]\ncheck=1\n", "an empty value": "[install]\nportable=\n[update]\ncheck=\n",
    "before a section": "check=1\n[update]\ncheck=1\n", "a key twice": "[update]\ncheck=1\nCHECK=1\n[install]\na=1\n",
    "a section twice": "[install]\na=1\n[update]\ncheck=1\n[install]\nb=1\n", "not UTF-8": b"[install]\nname=Jos\xe9\n",
    "a comment in a value": "[install]\na = 1\n  ; no\n  2\n# x\n  3\nb = 2\n", "brackets": "[a]b]\nx=1\n[]\n[c] tail\ny=2\n",
    "no key": "[install]\n= 1\nb=2\n",
}
CASES = [
    *(case(f"enable: {n}", box(i), "--enable") for n, i in INIS.items()),
    *(case(f"disable: {n}", box(i), "--disable") for n, i in INIS.items()),
    *(case(f"asked: {n}", box(i, state=day("v0.6.0"))) for n, i in INIS.items()),
    case("off by the environment", box(INIS["on"]), env={"KZ_VERSION_CHECK": "0"}),
    case("another value", box(INIS["on"], state=day("v0.6.0")), env={"KZ_VERSION_CHECK": "yes"}),
    case("RecompLauncher", box(INIS["on"]), env={"RECOMPLAUNCHER": "1", **ON}),
    case("newer", box(state=day("v0.10.0")), env=ON), case("the same", box(state=day("0.5.0")), env=ON),
    case("older", box(state=day("v0.4.9")), env=ON), case("no version", box(state=day("nightly")), env=ON),
    case("no link", box(state=json.dumps({"day": TODAY, "tag": "v1.0.0"})), env=ON),
    case("an empty link", box(state=day("v1.0.0", None)), env=ON),
    case("no VERSION", box(version=None, state=day("v1.0.0")), env=ON),
    case("both", box(), "--enable", "--disable", compare=("rc", "out", "tree")),
]
if __name__ == "__main__":
    raise SystemExit("run parity.py version_check")
