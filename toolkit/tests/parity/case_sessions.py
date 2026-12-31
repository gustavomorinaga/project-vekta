"""sessions.rs and firstrun.rs's redactor() against tools/release/sessions.py and firstrun.py, through a door of the
debug build: both read a list of calls from stdin and print each answer."""
import json
import os
import re

from parity import Case, norm_times

DRIVER = r"""
import json, sys
repo = sys.argv[1]
sys.path[:0] = [repo + "/tools/release", repo + "/tools"]
import firstrun, sessions as S
codes, sess, before = {}, {}, {}
def call(name, *a):
    global codes, sess, before
    if name == "codes":
        codes = {k: tuple(v) for k, v in a[0].items()}
        return S.gpu_lost_code(codes)
    if name in ("exit_text", "scan", "unfinished", "reports_since"):
        return getattr(S, name)(*a, *([before] if name == "reports_since" else []))
    if name == "meaning":
        return S.meaning(a[0], codes)
    if name == "classify":
        return S.classify(a[0], a[1], codes, a[2])
    if name == "end_line":
        return S.end_line(*a, codes)
    if name == "begin":
        sess = S.begin(*a)
    elif name == "report_files":
        before = S.report_files(*a)
    elif name == "finish":
        return S.finish(a[0], sess, *a[1:], codes)
    elif name == "tidy":
        return S.tidy(a[0], firstrun.redactor(), a[1])
    elif name == "redact":
        return firstrun.redactor(a[0] or "/", a[1])(a[2])
    else:
        getattr(S, name)(*a)       # mark_interrupted, rotate, prune: the folder's tree says the rest
for c in json.load(sys.stdin):
    try:
        r = call(*c)
    except OSError as e:
        r = [type(e).__name__, str(e)]
    print(json.dumps(r))
"""


def write(box, name, data, t=None):
    p = os.path.join(box, *name.split("/"))
    os.makedirs(os.path.dirname(p), exist_ok=True)
    with open(p, "wb") as f:
        f.write(data if isinstance(data, bytes) else data.encode())
    if t is not None:
        os.utime(p, (t, t))


def norm(text):
    text = norm_times(text)
    return re.sub(r"<time>[+-]\d\d:\d\d", "<time>", text)


def case(name, calls, setup=lambda box: None, **kw):
    return Case(name, "x-sessions", "", [], setup, stdin=json.dumps(calls), norm=kw.pop("norm", norm),
                py=["{python}", "-c", DRIVER, "{repo}"], **kw)


CODES = {"FAILED": [1, ""], "NO_RPCS3": [73, "x"], "CPU": [75, ""], "EBOOT": [76, ""], "NO_VULKAN": [77, ""],
         "GPU_LOST": [78, ""], "NO_DATA_KEY": [79, ""], "STOPPED": [130, ""]}
RCS = [0, 1, 2, 73, 75, 76, 77, 78, 79, 130, 255, 0xC0000005, 0xC0000409, 0xC00000FD, 0xC000001D, 0xC0000094,
       0xC0000374, 0xC0000135, 0xC0000142, 0x40010004, 0xC000013A, 0x80000000, 0x7FFFFFFF, 0xC0000001, 0xFFFFFFFF]
SEEN = [{}, {"closed": True}, {"crash": True, "closed": True}, {"hang": True}, {"hang_over": True, "closed": True},
        {"gpu_lost": True, "crash": True}]
REPORTS = [[], ["crash-1.txt"], ["hang-1.txt"], ["crash-1.txt", "hang-1.txt"]]


def table(rcs):
    out = []
    for codes in ({}, CODES):
        out.append(["codes", codes])
        for rc in rcs:
            out += [["exit_text", rc], ["meaning", rc], ["end_line", rc, 72.9, "quit"]]
            out += [["classify", rc, s, r] for s in SEEN for r in REPORTS]
    return out


HANG, OVER = "[kz-hang] begin\n", "[kz] hang watch: frames again after 6.2 s\n"
LOGS = {
    "hang": HANG, "over": HANG + OVER, "again": HANG + OVER + HANG, "odd": OVER + HANG, "only over": OVER, "empty": "",
    "quit": "[kz] quitting (Quit Game)\n", "closed": "x window closed", "disabled": "window disabled\r\n",
    "lost": "[RSX vulkan] device lost in vkQueueSubmit\n",
    "crash": "[kz-crash] begin\n[kz-crash] signature: KZ-12\n[kz-hang] signature: KZ-1a2B-3C4D5\n",
    "bytes": b"\xff\xfe[kz-crash] begin \xc3\xa9 [kz-crash] signature: KZ-0000-FFFF",
}


def logs(box):
    for k, v in LOGS.items():
        write(box, f"{k}.log", v)


def journal(*lines):
    return "".join((ln if isinstance(ln, str) else json.dumps(ln)) + "\n" for ln in lines)


def history(box):
    kinds = {2: "crash", 4: "hang-killed", 6: "gpu-lost", 8: "crash", 13: "crash"}
    lines = ["not json", "[1]", ""]
    for d in range(1, 16):
        n = f"play-202611{d:02d}-120000.log"
        write(box, f"work/logs/{n}", n)
        lines.append({"start": f"2026-11-{d:02d}T12:00:00", "end": "x", "log": n, "kind": kinds.get(d, "quit")})
    write(box, "work/logs/play-20261105-120000-2.log", "x")
    write(box, "work/logs/firstrun-20261101-120000.log", "x")
    write(box, "work/logs/sessions.jsonl", journal(*lines))


def last(line, mtime=1795438800, more=lambda box: None):
    def setup(box):
        write(box, "work/play.log", "a log\n", mtime)
        write(box, "work/logs/sessions.jsonl", journal({"start": "x", "end": "x"}, line))
        more(box)
    return setup


def many(box):
    write(box, "work/logs/sessions.jsonl", journal(*[{"start": str(i), "z": 1, "a": i / 2} for i in range(230)]))
    write(box, "work/play.log", "x\n")


def reports(box):
    for n in ("crash-2.txt", "hang-1.txt", "other.txt", "crash-3.log", ".crash-4.txt"):
        write(box, f"work/crash/{n}", n)


HOME = "{box}/home"
GAME_LOG = ("[kz] Project Vekta 9.8.7\r\n" + "[cellSpurs] _SendSignal(0x1, 3)\n" * 120 + "[rsx] a\n[rsx] a\r\n\n\n[rsx] b")


def game_log(name):
    def setup(box):
        h = os.path.join(box, name)
        write(box, "play.log", f"[vfs] {h}/x/y\n[vfs] {h}\n{h}2/x {h}: {h}\n".encode() + b"\xff\r\r\n" + GAME_LOG.encode())
    return setup


def redactions():
    out = []
    for win, homes in ((False, ["/home/jane", "/srv/players/José", "/home/Müller/", "/home/山田", "/", "", "C:\\x"]),
                       (True, ["C:\\Users\\Jane Doe", "D:\\José", "C:\\Users\\MÜLLER\\", "\\\\nas\\homes\\Иван",
                               "C:\\", "C:\\Users\\İnci", "C:/Users/Straße"])):
        for h in homes:
            f, b = h.replace("\\", "/"), h.replace("/", "\\")
            spelled = [h, f, b, h.upper(), h.lower(), f.replace("/", "//"), b.replace("\\", "\\\\"), f.replace(":", "_", 1)]
            for s in spelled:
                for end in ("/x", "\\x", "", "\n", ":", '"', " ", "2/x", "é/x", "_x", "-x", ".x"):
                    out.append(["redact", h, win, f"a {s}{end} b"])
                    out.append(["redact", h, win, f"-I{s}{end}"])
    return out


CASES = [
    case("codes", table(RCS)),
    case("signals", table([-n for n in range(1, 66)]), systems=("linux",)),
    case("logs", [["scan", f"{k}.log"] for k in (*LOGS, "none")], logs),
    case("prune", [["prune", "work"], ["prune", "none"]], history),
    case("rotate", [["rotate", "work", "work/play.log"]],
         last({"start": "2026-11-23T10:00:00-03:00", "log": "play-20261123-100000.log"}), norm=str),
    case("rotate, a name that is taken", [["rotate", "work", "work/play.log"]],
         last({"start": "2026-11-23T10:00:00", "log": "play-20261123-100000.log"}, 1795440000,
              lambda box: (write(box, "work/logs/play-20261123-100000.log", "1"),
                           write(box, "work/logs/play-20261123-100000-2.log", "2"))), norm=str),
    # Wine's Python reads TZ, the Rust side Windows' own time zone: the names from a file's time differ there
    case("rotate, a log older than the session", [["rotate", "work", "work/play.log"]],
         last({"start": "2026-11-24T10:00:00+00:00", "log": "play-20261124-100000.log"}), norm=str, systems=("linux",)),
    case("rotate, a time that is none", [["rotate", "work", "work/play.log"], ["rotate", "work", "work/play.log"]],
         last({"start": "2026-31-24", "log": "play-1.log"}), norm=str, systems=("linux",)),
    case("not ended", [["unfinished", "work"], ["mark_interrupted", "work", "work/play.log"], ["unfinished", "work"],
                       ["mark_interrupted", "work", "none.log"], ["mark_interrupted", "none", "none.log"],
                       ["unfinished", "none"]],
         last({"start": "2026-11-23T10:00:00-03:00", "log": "é", "version": "9", "more": [1.5, None]}), norm=str),
    case("ended", [["unfinished", "work"]], last({"start": "x", "end": "y"})),
    case("a session", [["codes", CODES], ["report_files", "work"], ["begin", "work", "9.8.7", "zip"],
                       ["reports_since", "work"], ["finish", "work", -11, 3.99, "crash", ["crash-2.txt"], "KZ-1A2B-3C4D"],
                       ["unfinished", "work"], ["begin", "work", "9.8.7", ""], ["finish", "work", 0, 61, "clean", [], ""]],
         many),
    case("reports", [["reports_since", "work"], ["report_files", "work"], ["reports_since", "work"]], reports),
    case("a folder that cannot be made", [["begin", "file/work", "1", "zip"]], lambda box: write(box, "file", "x"),
         systems=("linux",)),
    case("tidy", [["tidy", "play.log", "[launcher] end é"], ["tidy", "none.log", ""], ["tidy", "new.log", "end"]],
         game_log("home")),
    case("tidy, José", [["tidy", "play.log", ""]], game_log("José"), env={"HOME": "{box}/José"}, systems=("linux",)),
    case("tidy, Zoë Müller", [["tidy", "play.log", ""]], game_log("Zoë Müller"), env={"HOME": "{box}/Zoë Müller"},
         systems=("linux",)),
    case("redact", redactions(), norm=str),
]
if __name__ == "__main__":
    raise SystemExit("run parity.py sessions")
