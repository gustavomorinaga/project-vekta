#!/usr/bin/env python3
"""Host test for tools/triage_reports.py (`tools/triage.py reports|versions|hardware|issues`): a made-up
RecompLauncher export, built here in a temporary folder, gets the right numbers from its logs (the kz-stats recipe),
the right flags, merged ids, the version and hardware tables and the issue-body diff; the player's note and name
never reach the output. Every id, CPU, GPU, number and text here is invented: no player's report."""
import contextlib
import importlib.util
import io
import json
import os
import sys
import tempfile
import zipfile

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(ROOT, "tools"))
spec = importlib.util.spec_from_file_location("triage_reports", os.path.join(ROOT, "tools", "triage_reports.py"))
tr = importlib.util.module_from_spec(spec)
spec.loader.exec_module(tr)
import triage  # noqa: E402
TABLE = triage.load_table()
fails = 0
PLANTED = "Zorblax-Quintessa"    # a made-up note text and player name that must never be printed


def check(cond, what):
    global fails
    if not cond:
        fails += 1
        print("FAIL:", what)


def run(argv):
    out = io.StringIO()
    with contextlib.redirect_stdout(out):
        rc = triage.main(argv)
    check(rc == 0, f"exit code of {argv[:1]}")
    return out.getvalue()


def stats(windows, t=1000, flips=0, ticks=0, fps=60, tps=60, gap=16):
    """kz-stats lines: one at t, then `windows` 2-second windows of fps flips and tps ticks per second."""
    lines = [f"[kz-stats] t={t}s flips={flips} queued=0 gap=0ms heap=400MB ticks={ticks}"]
    for _ in range(windows):
        t, flips, ticks = t + 2, flips + 2 * fps, ticks + 2 * tps
        lines.append(f"[kz-stats] t={t}s flips={flips} queued=1 gap={gap}ms heap=900MB ticks={ticks}")
    return lines, (t, flips, ticks)


HEAD = """[kz] Project Vekta 0.0.0 (commit 0000000, patch set 0123456789abcdef)
[kz-sys] os: Windows 11 (10.0.1)
[kz-sys] cpu: Example 8-Core Processor
[kz-sys] settings: antialiasing=mlaa fps_limit={limit} vsync={vsync}
[kz-sys] display: 1920x1080@{hz}Hz scale 100%
[RSX vulkan] window present mode {pm} (0 immediate, 1 mailbox, 2 fifo)
"""

# log A: 22 gameplay windows (10 at 60 fps, 10 at 50 fps with a 120 ms gap, 2 at 40 fps with a 70 ms gap after a
# counter restart), a menu (ticks frozen), a window at exactly 20 ticks/s (not gameplay: the bounds are exclusive), a
# hang, a clean end; a warm cache
a, (t, f, k) = stats(10, fps=60)
b, (t, f, k) = stats(10, t, f, k, fps=50, gap=120)
menu, (t, f, k) = stats(3, t, f, k, fps=60, tps=0, gap=300)
edge, (t, f, k) = stats(1, t, f, k, fps=10, tps=20, gap=500)
restart, _ = stats(2, t + 2, 0, 0, fps=40, gap=70)    # counters back at 0: the pair across the restart is skipped
LOG_A = (HEAD.format(limit=60, vsync="on", hz=60, pm=2) + "[RSX vulkan] pipeline list: building 800 pipelines "
         "ahead on 2 threads\r\n" + "\n".join(a + b[1:] + menu[1:] + edge[1:] + restart) +
         "\n[kz-hang] begin\n[kz-hang] end\n[launcher] session ended: exit 0 (ok) after 99 s, quit\n")
# log B: 144 on a 120 Hz display with V-Sync on (#121 Report 6), no pipeline list (first run), cut (no end line),
# a crash and a known signature (fifo-resync)
LOG_B = (HEAD.format(limit=144, vsync="on", hz=120, pm=0) + "\n".join(stats(4, fps=120, tps=144)[0]) +
         "\n[cellGcmSys] FIFO resync (park) 0x1 -> put 0x2\n[kz-crash] begin\n")
# log C: the head cut away (only the last part kept): no settings, so no word on the cache; 2 windows at a 144 Hz
# clock, then 5 at 30 (the limit changed in the menu): the limit of most windows is 30
c1, (t, f, k) = stats(2, fps=120, tps=144)
LOG_C = "\n".join(c1 + stats(5, t, f, k, fps=30, tps=30)[0][1:]) + "\n"


def rep(i, version, verdict, pc, log=None, note="", updated="2026-01-01T00:00:00+00:00", system="Windows",
        proton=False):
    folder = f"reports/2026-01-01 - {verdict} - {version} - #{i}"
    return {"id": i, "game": "Project Vekta", "gameId": "project-vekta", "verdict": verdict, "status": "Answered",
            "version": version, "system": system, "proton": proton, "note": note or f"fine {PLANTED}",
            "player": PLANTED, "from": "RecompLauncher", "created": updated, "updated": updated, "hasLog": bool(log),
            "logFile": f"{folder}/play.log" if log else "", "replies": [{"from": PLANTED, "text": PLANTED}],
            "pc": pc, "_log": log}


PC_A = "Windows 11 Pro (1) · Ryzen 5 1234X · Radeon RX 9001 XT (driver 1.2.3) · 31 GB"
PC_B = "Windows 10 (2) · 12th Gen Core i5-12345 · RTX 4321 (driver 4.5.6) · 16 GB"
PC_C = "Ubuntu 99.04 · Ryzen 7 5432 · Radeon RX 6111 · 8 GB"
PC_D = "Windows 11 (3) · Core Ultra 7 111U · Graphics (driver 7.8) · 64 GB"
NEW = [rep(900003, "v9.1.0", "Plays great", PC_A, LOG_A, note="The weapon shakes when I walk"),
       rep(900002, "v9.1.0", "Has problems", PC_B, LOG_B, note="Оружие дрожит при ходьбе"),
       rep(900001, "v9.0.0", "Won't run", PC_C, LOG_C, system="Linux", proton=True,
           updated="2026-02-01T00:00:00+00:00", note="a arma treme muito"),
       rep(900004, "v9.0.0", "Plays great", PC_D, note="todo bien; fps stutter in menus")]
OLD = [rep(900001, "v8.0.0", "Has problems", PC_C, LOG_C, system="Linux", proton=True),
       rep(900005, "v8.0.0", "Plays great", PC_A)]


def write_export(folder, reports, as_zip, exported="2026-02-02T00:00:00+00:00"):
    data = {"exported": exported, "games": [{"id": "project-vekta"}],
            "reports": [{k: v for k, v in r.items() if k != "_log"} for r in reports]}
    files = {"README.txt": "x", "reports.json": json.dumps(data, ensure_ascii=False)}
    for r in reports:
        if r["_log"]:
            files[r["logFile"]] = r["_log"]
            files[os.path.dirname(r["logFile"]) + "/report.txt"] = PLANTED
    if as_zip:
        path = folder + ".zip"
        with zipfile.ZipFile(path, "w") as z:
            for n, s in files.items():
                z.writestr(n, s)
        return path
    for n, s in files.items():
        os.makedirs(os.path.dirname(os.path.join(folder, n)), exist_ok=True)
        with open(os.path.join(folder, n), "w", encoding="utf-8") as f:
            f.write(s)
    return folder


with tempfile.TemporaryDirectory() as tmp:
    new_zip = write_export(os.path.join(tmp, "new"), NEW, True)
    new_dir = write_export(os.path.join(tmp, "unpacked"), NEW, False)
    old_zip = write_export(os.path.join(tmp, "old"), OLD, True, "2026-01-15T00:00:00+00:00")

    check(tr.is_export(new_zip) and tr.is_export(new_dir), "an export is recognised, zipped or not")
    rows = {r["id"]: r for r in json.loads(run(["reports", new_zip, "--json"]))}
    check(rows == {r["id"]: r for r in json.loads(run(["reports", new_dir, "--json"]))}, "zip and folder agree")
    check(rows == {r["id"]: r for r in json.loads(run([new_zip, "--json"]))}, "triage.py EXPORT.zip = reports")

    ra = rows[900003]
    check((ra["windows"], ra["median_fps"], ra["p5_fps"]) == (22, 50.0, 40.0),
          f"A: windows, median, p5: {ra['windows']} {ra['median_fps']} {ra['p5_fps']}")
    check((ra["gaps_50"], ra["gaps_100"], ra["hangs"], ra["crashes"]) == (12, 10, 1, 0), f"A: gaps, hangs: {ra}")
    check((ra["end"], ra["end_kind"], ra["fps_limit"], ra["vsync"], ra["display_hz"], ra["present_mode"],
           ra["pipelines"]) == ("exit 0", "quit", "60", "on", 60, 2, 800), f"A: end and settings: {ra}")
    check(ra["flags"] == ["weapon-shake", "hang"], f"A: flags {ra['flags']}")
    check((ra["cpu"], ra["gpu"], ra["driver"], ra["ram_gb"], ra["os"]) ==
          ("Ryzen 5 1234X", "Radeon RX 9001 XT", "1.2.3", 31, "Windows 11 Pro (1)"), f"A: pc field: {ra}")

    rb = rows[900002]
    check(rb["flags"] == ["weapon-shake", "cold-cache", "limit-over-refresh", "crash", "cut-log", "fifo-resync"],
          f"B: flags {rb['flags']}")
    check((rb["windows"], rb["median_fps"], rb["end"]) == (4, 120.0, "no end line"), f"B: {rb}")

    rc = rows[900001]
    check(rc["flags"] == ["weapon-shake", "limit-changed", "cut-log"] and rc["fps_limit"] == "?" and
          rc["windows"] == 7 and (rc["limit"], rc["limits"]) == ("30", ["30", "144"]),
          f"C: a head-cut log: no cache flag, unknown limit at start, the limits from the ticks: {rc}")
    check(rows[900004]["flags"] == [] and not rows[900004]["has_log"] and rows[900004]["gpu"] == "Graphics",
          f"D: no log, no false weapon-shake: {rows[900004]}")
    for s in ("Die Waffe wackelt", "El arma tiembla", "L'arme tremble", "my gun jitters", "the arms jitter at high FOV"):
        check(tr.SHAKE_RX.search(s), f"weapon-shake words: {s}")
    for s in ("todo bien", "the game stutters when I switch weapons", "guns are tremendous fun",
              "o jogo engasga às vezes", "the weapon sounds are fine. The menu shakes"):
        check(not tr.SHAKE_RX.search(s), f"no weapon-shake: {s}")

    # two exports: the newer 'updated' wins and the change is noted; the older export's own reports stay
    merged = {r["id"]: r for r in json.loads(run(["reports", old_zip, new_zip, "--json"]))}
    check(sorted(merged) == [900001, 900002, 900003, 900004, 900005], f"merged ids: {sorted(merged)}")
    check(merged[900001]["version"] == "v9.0.0" and
          merged[900001]["changed"] == "v8.0.0 Has problems -> v9.0.0 Won't run", f"merge: {merged[900001]}")
    check(json.loads(run(["reports", new_zip, old_zip, "--json"]))[-1]["changed"] == merged[900001]["changed"],
          "merge does not depend on the order")

    v = json.loads(run(["versions", new_zip, "--since", old_zip, "--json"]))
    v91, v90 = v["versions"][0], v["versions"][1]
    check(v90["median_fps_by_limit"] == {"30": [30.0, 1]}, f"bucket by the limit of most windows: {v90}")
    check(v91["version"] == "v9.1.0" and v91["verdicts"] == {"Plays great": 1, "Has problems": 1, "Won't run": 0},
          f"versions: {v91}")
    check(v91["median_fps_by_limit"] == {"60": [50.0, 1], ">60": [120.0, 1]}, f"by limit: {v91}")
    check(v91["flags"]["weapon-shake"] == 2 and v91["flags"]["crash"] == 1, f"flags per version: {v91['flags']}")
    check(v["since"] == {"new": [900002, 900003, 900004], "gone": [900005],
                         "changed": [[900001, "v8.0.0 Has problems", "v9.0.0 Won't run"]]}, f"since: {v['since']}")
    vmd = run(["versions", new_zip, "--md"])
    check("| v9.1.0 | 2 | 1 | 1 | 0 | 2 | 0 |" in vmd, "versions --md")
    # the note's flag over every report, the log's over the reports with a log
    check("| v9.0.0 | 2 | 1 | 0 | 1 | 1 | 1 | 30: 30 (1) | 50 | 0 | 0 | 100 | 0 | 0 | 100 |" in vmd, f"flag %: {vmd}")

    h = json.loads(run(["hardware", new_zip, "--json"]))
    g = h["groups"]
    check(h["latest"] == "v9.1.0", "latest version")
    check(g["GPU"] == {"AMD RDNA 4": [1, 1], "NVIDIA RTX 40": [1, 0], "AMD RDNA 2": [1, 0], "Intel iGPU": [1, 0]},
          f"GPU families: {g['GPU']}")
    check(g["OS"] == {"Windows": [3, 1], "Linux+Proton": [1, 0]}, f"OS: {g['OS']}")
    check(g["RAM"] == {"32 GB": [1, 1], "16 GB": [1, 0], "8 GB or less": [1, 0], "64 GB": [1, 0]}, f"RAM: {g['RAM']}")
    check(g["CPU"]["AMD Ryzen 1000"] == [1, 1] and g["CPU"]["Intel Core gen 12"] == [1, 0] and
          g["CPU"]["Intel Core Ultra"] == [1, 0], f"CPU: {g['CPU']}")
    for gpu, want in (("RTX 5090", "RTX 50"), ("GTX 1650", "GTX"), ("RTX 3070 Ti Laptop GPU", "RTX 30"),
                      ("Radeon RX 7600/7600 XT", "RDNA 3"), ("Radeon RX 5700", "RDNA 1"), ("Radeon RX 580", "older"),
                      ("Arc B570 Graphics", "Arc"), ("AMD Custom GPU 0405", "Steam Deck APU"),
                      ("AMD Custom GPU 0932", "Steam Deck APU"), ("Quadro RTX 4000", "RTX 20"),
                      ("NVIDIA RTX A4000", "RTX 30"), ("AMD Radeon 890M Graphics", "RDNA 3.5"),
                      ("AMD Radeon 780M Graphics", "RDNA 3"), ("AMD Radeon Pro W7900", "RDNA 3"),
                      ("Intel(R) Arc(TM) Graphics", "iGPU"), ("Intel(R) Arc(TM) A770 Graphics", "Arc"),
                      ("AMD Radeon(TM) Graphics", "iGPU")):
        check(tr.gpu_family(gpu)[1] == want, f"{gpu}: {tr.gpu_family(gpu)}")
    for cpu, want in (("Core i7-920", "Core gen 1"), ("Core i7-9700K", "Core gen 9"), ("Core i5-1135G7", "Core gen 11"),
                      ("Core i5-10400F", "Core gen 10"), ("Ryzen 5 PRO 4650G", "Ryzen 4000"),
                      ("Ryzen AI 9 HX 370", "Ryzen AI 300"), ("Ryzen 7 5800X3D", "Ryzen 5000")):
        check(tr.cpu_family(cpu)[1] == want, f"{cpu}: {tr.cpu_family(cpu)}")
    check(tr.vkey("v0.9.0") > tr.vkey("v0.9.0-rc1") > tr.vkey("v0.8.2") and tr.vkey("v0.10.0") > tr.vkey("v0.9.0"),
          "a pre-release sorts below its release")
    check(tr.parse_pc("W · C · G · 31.9 GB")["ram_gb"] == 31.9, "RAM with a fraction")

    # the recipe's edges, on logs of their own
    def numbers(lines, head=""):
        return tr.log_numbers(head + "\n".join(lines) + "\n", TABLE)
    four = [f"[kz-stats] t={1000 + 2 * i}s flips={x} queued=0 gap=0ms heap=1MB ticks={120 * i}"
            for i, x in enumerate((0, 20, 120, 240, 380))]    # 4 windows: 10, 50, 60, 70 fps
    n4 = numbers(four)
    check((n4["windows"], n4["p5_fps"]) == (4, 10.0), f"p5 is the value at int(0.05 * n), not interpolated: {n4}")
    back = four[:3] + ["[kz-stats] t=1006s flips=5 queued=0 gap=0ms heap=1MB ticks=360"] + four[4:]
    nb = numbers(back)
    check((nb["windows"], nb["p5_fps"]) == (3, 10.0), f"flips that go back (ticks still counting) skip the pair: {nb}")
    quit_ = tr.triage_report({"id": 1, "version": "v1.0.0", "verdict": "Plays great",
                              "log": HEAD.format(limit=60, vsync="on", hz=60, pm=2) + "\n".join(four) +
                              "\n[kz] quitting (window closed)\n"}, TABLE)
    check((quit_["end"], quit_["end_kind"]) == ("no launcher line", "quit") and "cut-log" not in quit_["flags"],
          f"the game's own quitting line is a normal end: {quit_}")
    w60, (t, f, k) = stats(3, fps=60, tps=60)
    mid, (t, f, k) = stats(1, t, f, k, fps=60, tps=100)    # across the change: neither rate
    w144, _ = stats(20, t, f, k, fps=60, tps=144)
    ch = numbers(w60 + mid[1:] + w144[1:], HEAD.format(limit=60, vsync="on", hz=60, pm=2))
    check((ch["windows"], ch["limit"], ch["limits"], ch["limit_changed"], ch["limit_over_refresh"]) ==
          (24, "144", ["144", "60"], True, True), f"a limit changed in the menu: {ch}")
    ch = numbers(w144, HEAD.format(limit=60, vsync="off", hz=60, pm=2))
    check((ch["limit"], ch["limit_changed"], ch["limit_over_refresh"]) == ("144", True, False),
          f"60 at start, 144 in every window: {ch}")

    # issue tables: a mapping, a body without the markers (added at the end) and one with them (replaced)
    mapping = os.path.join(tmp, "map.tsv")
    with open(mapping, "w") as f:
        f.write("id\tissue\tlabel\n900003\t#7\tReport 1\n900004\t#7\tReport 2\n900009\t#7\tReport 3\n"
                "900002\t#8\tconfirmation\n")
    plain, marked = os.path.join(tmp, "7.md"), os.path.join(tmp, "8.md")
    open(plain, "w").write("# Seven\n\nText.\n")
    open(marked, "w").write(f"Top\n{tr.BEGIN}\nold table\n{tr.END}\nBottom")    # a file need not end in a newline
    home = os.environ.get("HOME")
    os.environ["HOME"] = tmp
    out = run(["issues", new_zip, old_zip, "--mapping", mapping, "--body-file", f"7={plain}", "--body-file",
               f"8={marked}", "--out", os.path.join(tmp, "diffs")])
    os.environ["HOME"] = home or ""
    check("+<sub>From the RecompLauncher export of 2026-02-02 " in out, "the newest export's date")
    check("-Bottom" not in out and "+Bottom" not in out, f"no spurious change on the last line: {out}")
    check("--body-file ~/diffs/issue-7.body.md" in out, f"no home folder in the printed command: {out}")
    check("# #7: the markers are not in the body: they would be added at the end" in out, "missing markers said")
    check("+| Report 1 | 900003 | v9.1.0 | Plays great | Ryzen 5 1234X | Radeon RX 9001 XT | 60 / on | 50 | 40 | 10 | 1 "
          "| exit 0, quit |" in out, f"issue row: {out}")
    check("+| Report 2 | 900004 | v9.0.0 | Plays great | Core Ultra 7 111U | Graphics | no log |" in out, "no-log row")
    check("+| Report 3 | 900009 | not in this export |" in out, "unknown id row")
    check("-old table" in out and "+| confirmation | 900002 |" in out and "# #8:" not in out, "markers replaced")
    body8 = open(os.path.join(tmp, "diffs", "issue-8.body.md")).read()
    check(body8.startswith(f"Top\n{tr.BEGIN}\n") and body8.endswith(f"{tr.END}\nBottom\n"), f"body 8: {body8}")
    check("gh issue edit 7 --body-file" in out, "the maintainer's command is printed, not run")

    # nothing private in any output
    every = "".join(run([c, new_zip, old_zip]) + run([c, new_zip, "--md"]) + run([c, new_zip, "--json"])
                    for c in ("reports", "versions", "hardware")) + out
    check(PLANTED not in every and "shakes" not in every and "дрожит" not in every, "the note and the name stay out")

# the checked-in mapping: ids, issues, labels; one row per (id, issue)
rows = tr.load_issues()
check(rows and len({(i, n) for i, n, _ in rows}) == len(rows), "mapping: unique (id, issue)")
check(all(len(str(i)) == 6 and n in (121, 129, 158) for i, n, _ in rows), f"mapping rows: {rows}")
with tempfile.TemporaryDirectory() as tmp:
    bad = os.path.join(tmp, "bad.tsv")
    open(bad, "w").write("123\t121\tReport 1\n")
    try:
        tr.load_issues(bad)
        check(False, "an issue without # is refused")
    except ValueError:
        pass

print("test_triage_reports:", "FAIL" if fails else "ok")
sys.exit(1 if fails else 0)
