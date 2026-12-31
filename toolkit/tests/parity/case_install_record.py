"""install-record against tools/release/install_record.py, on records made here."""
import json
import os

from parity import Case


def rec(run, event, t="2026-12-17T10:00:00Z", **kw):
    return json.dumps(dict({"t": t, "event": event, "run": run}, **kw))


ABOUT = {"door": "zip", "copy": "disc", "edition": "us", "version": "0.9.1", "os": "linux"}
GOOD = [rec("a1", "start", step="check", **ABOUT), rec("a1", "done", step="check", secs=0.5),
        rec("a1", "done", step="lift", secs=61.5), rec("a1", "done", step="data"),
        rec("a1", "end", ok=True, secs=1234.5, exit=0)]
BAD = [rec("b2", "start", step="compile", door="", copy="saved"), rec("b2", "fail", step="compile", exit=3, door="setup"),
       rec("b2", "end", ok=False, exit=1, secs=2.5)]
OPEN = [rec("c3", "start", step="lift", **ABOUT)]
ODD = ["", "not json", "[1, 2]", "{}", rec("d4", "end"), rec("d4", "end", step="data", exit=None),
       json.dumps({"event": "start"}), json.dumps({"run": "e", "event": "fail"}), "{\"run\": \"f\", \"event\"",
       rec("g", "end", ok=1), rec("h", "end", ok=0, step="x", exit=2.5), rec("é", "start", step="é", door="José")]


def box(lines, sep="\n"):
    def setup(d):
        os.makedirs(os.path.join(d, "work"))
        with open(os.path.join(d, "work", "install-record.jsonl"), "wb") as f:
            f.write((sep.join(lines) + sep).encode())
    return setup


def case(name, lines, *args, sep="\n", **kw):
    return Case(name, "install-record", "tools/release/install_record.py", ["--work", "{box}/work", *args],
                box(lines, sep), **kw)


CASES = [
    case("the last", GOOD + BAD), case("all", GOOD + BAD + OPEN, "--all"), case("mixed", GOOD[:2] + OPEN + GOOD[2:], "--all"),
    case("odd lines", ODD, "--all"), case("Windows line ends", GOOD + OPEN, "--all", sep="\r\n"), case("empty", []),
    Case("KZ_WORK", "install-record", "tools/release/install_record.py", [], box(BAD), env={"KZ_WORK": "{box}/work"}),
    Case("none", "install-record", "tools/release/install_record.py", ["--work", "{box}/none"]),
    Case("a wrong line", "install-record", "tools/release/install_record.py", ["--al", "x"], compare=("rc", "out", "tree")),
]
if __name__ == "__main__":
    raise SystemExit("run parity.py install_record")
