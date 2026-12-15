#!/usr/bin/env python3
"""Triage of a RecompLauncher player-reports export (a .zip, or the folder it unpacks to), for tools/triage.py.

    python3 tools/triage.py reports  EXPORT.zip [EXPORT2.zip ...] [--json | --md]
    python3 tools/triage.py versions EXPORT.zip [--since OLD.zip] [--json | --md]
    python3 tools/triage.py hardware EXPORT.zip [--json | --md]
    python3 tools/triage.py issues   EXPORT.zip [--issue 121 ...] [--body-file N=FILE ...] [--out DIR]

An export holds reports.json (one entry per report: verdict, version, the "pc" line, the player's note) and, for some
reports, the play.log of the player's last session. `reports` lists every report with the numbers of its log (the
2-second [kz-stats] windows while the game clock runs: median and 5th-percentile fps, gaps, hangs, how the session
ended) and flags for known patterns; `versions` compares versions; `hardware` counts what the reports ran on;
`issues` renders the numbers table of tools/feedback/report-issues.tsv for each mapped issue and prints the unified
diff of its body (fetched read-only with `gh issue view N --json body`). Nothing is written to GitHub.

The output carries only what may be public: ids, versions, verdicts, the reply's status, the report's dates, the system
and its edition, CPU and GPU names, the driver, the RAM, numbers. The
note, the player's name, the replies and the log's paths are never printed; the note is only searched for the
weapon-shake words. Standard library only.
"""
import argparse
import difflib
import json
import os
import re
import statistics
import subprocess
import sys
import zipfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import triage  # noqa: E402

ROOT = triage.ROOT
ISSUES = os.path.join(ROOT, "tools", "feedback", "report-issues.tsv")
COMMANDS = ("reports", "versions", "hardware", "issues")
BEGIN, END = "<!-- reports:begin -->", "<!-- reports:end -->"

# port/kz1hd: the frame statistics every 2 s, the pipeline list's warm-up, the launcher's last line
STATS_RX = re.compile(r"^\[kz-stats\] t=(\d+)s flips=(\d+) queued=\d+ gap=(\d+)ms heap=\d+MB ticks=(\d+)", re.M)
PIPELINES_RX = re.compile(r"pipeline list: building (\d+) pipelines ahead", re.M)
PRESENT_RX = re.compile(r"^\[RSX vulkan\] window present mode (\d+)", re.M)
ENDED_RX = re.compile(r"^\[launcher\] session ended: exit (-?\w+) \(([^)]*)\) after (\d+) s, (\w+)", re.M)
# main.cpp kz_quit: the game's own last line when the player quit (tools/release/launch.py counts it as a normal close)
QUIT_RX = re.compile(r"^\[kz\] quitting \(", re.M)
# pc_rates.h pc_tick_hz: the game clock runs at the frame limit (60 under 100), so a gameplay window's ticks per second
# tell the limit in force, also after the player changed it in the menu (main.cpp prints only the first 8 changes);
# 0, Unlimited, is a 1000 Hz clock, above the gameplay bound
TICK_HZ = (30, 60, 120, 144, 165, 240)
COLD_CACHE = 100    # ASSUMPTION: fewer pipelines than this in the list is a first run (#121 Reports 14 and 16 had 9, none)
# the player's note: a word for the weapon (or the arms holding it) near one for shaking, in English, Portuguese,
# Spanish, French, German and Russian
WEAPON = r"\b(?:weapons?|guns?|rifles?|arms|viewmodel|armas?|arme|waffen?|gewehr)\b|оружи|ствол|автомат|пушк"
SHAKE = (r"shak|tremor|jitter|wobbl|judder|jerk|trem[eiu](?!nd)|balan[c\u00e7]|tiembl|tembl|vibr|trembl|wackel|zitter|ruckel|"
         r"дрож|тряс|трях|дёрг|дерг")
SHAKE_RX = re.compile(rf"(?:{WEAPON})[^.!?\n]{{0,80}}?(?:{SHAKE})|(?:{SHAKE})[^.!?\n]{{0,80}}?(?:{WEAPON})", re.I)


# --- reading an export ---------------------------------------------------------------------------------------------

def read_export(path):
    """{"exported": str, "reports": [dict]} with each report's play.log text (or None) under "log"."""
    if zipfile.is_zipfile(path):
        with zipfile.ZipFile(path) as z:
            names = [n for n in z.namelist() if os.path.basename(n) == "reports.json"]
            if not names:
                raise ValueError(f"{path}: no reports.json (not a RecompLauncher export)")
            base = os.path.dirname(names[0])
            data = json.loads(z.read(names[0]))
            have = set(z.namelist())

            def log(rel):
                n = f"{base}/{rel}" if base else rel
                return z.read(n)[:triage.MAX_MEMBER].decode("utf-8", "replace") if n in have else None
            for r in data["reports"]:
                r["log"] = log(r["logFile"]) if r.get("logFile") else None
        return data
    with open(os.path.join(path, "reports.json"), encoding="utf-8") as f:
        data = json.load(f)
    for r in data["reports"]:
        p = os.path.join(path, r["logFile"]) if r.get("logFile") else ""
        r["log"] = open(p, encoding="utf-8", errors="replace").read() if p and os.path.isfile(p) else None
    return data


def is_export(path):
    if os.path.isdir(path):
        return os.path.isfile(os.path.join(path, "reports.json"))
    if zipfile.is_zipfile(path):
        with zipfile.ZipFile(path) as z:
            return any(os.path.basename(n) == "reports.json" for n in z.namelist())
    return False


def merge(exports):
    """{id: report}: every report of every export, the newer "updated" winning; a report whose verdict or version
    changed between exports keeps the old ones in "changed"."""
    out = {}
    for data in exports:
        for r in data["reports"]:
            old = out.get(r["id"])
            if old is None:
                out[r["id"]] = r
                continue
            new, prev = (r, old) if r.get("updated", "") >= old.get("updated", "") else (old, r)
            if (prev["version"], prev["verdict"]) != (new["version"], new["verdict"]):
                new["changed"] = f"{prev['version']} {prev['verdict']} -> {new['version']} {new['verdict']}"
            out[r["id"]] = new
    return out


# --- one report --------------------------------------------------------------------------------------------------

def parse_pc(pc):
    """"<OS> · <CPU> · <GPU> (driver <ver>) · <RAM>" -> {os, cpu, gpu, driver, ram_gb}"""
    parts = [p.strip() for p in (pc or "").split("·")]
    parts += [""] * (4 - len(parts))
    m = re.match(r"(.*?)\s*\(driver ([^)]*)\)$", parts[2])
    ram = re.match(r"(\d+(?:\.\d+)?)\s*GB", parts[3])
    gb = float(ram.group(1)) if ram else None
    return {"os": parts[0], "cpu": parts[1], "gpu": m.group(1) if m else parts[2], "driver": m.group(2) if m else "",
            "ram_gb": int(gb) if gb is not None and gb.is_integer() else gb}


def log_numbers(log, table):
    """The log recipe: gameplay windows (ticks per second between 20 and 400; menus and loads freeze the clock),
    their median and 5th-percentile fps, gap counts, hangs, crashes, the end line, the settings at start, the frame
    limits the windows ran under."""
    log = log.replace("\r", "")
    s = triage.settings(log)
    rows = [tuple(map(int, m)) for m in STATS_RX.findall(log)]
    fps, g50, g100, limits = [], 0, 0, {}
    for (t0, f0, _, k0), (t1, f1, gap, k1) in zip(rows, rows[1:]):
        dt = t1 - t0
        if dt <= 0 or f1 < f0 or k1 < k0:    # the counters restart at a level load
            continue
        tps = (k1 - k0) / dt
        if 20 < tps < 400:
            fps.append((f1 - f0) / dt)
            g50 += gap >= 50
            g100 += gap >= 100
            for hz in TICK_HZ:    # a window across a change of limit has neither rate: it counts for none
                if abs(tps - hz) <= 2:
                    limits[str(hz)] = limits.get(str(hz), 0) + 1
    fps.sort()
    # a limit counts when it held 5% of the windows (two at least): not the odd window of a change
    limits = {k: n for k, n in limits.items() if n >= max(2, 0.05 * len(fps))}
    try:    # the clock of the limit at start, as pc_tick_hz makes it
        start = int(s.get("fps_limit", ""))
        start = str(1000 if start == 0 else min(start, 1000) if start >= 100 else 30 if start <= 30 else 60)
    except ValueError:
        start = None
    rates = [int(r) for r in triage.DISPLAY_RX.findall(log) if int(r) > 0]
    disp = triage.DISPLAY_RX.search(log)
    pm = PRESENT_RX.search(log)
    pl = PIPELINES_RX.search(log)
    end = ENDED_RX.search(log)
    quit_ = QUIT_RX.search(log)
    return {
        "windows": len(fps),
        "median_fps": statistics.median(fps) if fps else None,
        "p5_fps": fps[int(len(fps) * 0.05)] if fps else None,
        "gaps_50": g50, "gaps_100": g100,
        "hangs": log.count("[kz-hang] begin"),
        "crashes": log.count("[kz-crash] begin"),
        "end": f"exit {end.group(1)}" if end else "no launcher line" if quit_ else "no end line",
        "end_kind": end.group(4) if end else "quit" if quit_ else "",
        "fps_limit": s.get("fps_limit", "?"), "vsync": s.get("vsync", "?"),
        # the limit of most gameplay windows, then the others in the order they first ran
        "limit": max(limits, key=limits.get) if limits else s.get("fps_limit", "?"),
        "limits": sorted(limits, key=lambda x: -limits[x]),
        "limit_changed": bool(limits) and (len(limits) > 1 or start is not None and start not in limits),
        "display_hz": int(disp.group(1)) if disp else None,
        "present_mode": int(pm.group(1)) if pm else None,
        "pipelines": int(pl.group(1)) if pl else None,
        "header": bool(s),
        # at start (triage.py), or the limit most windows ran under (#121 Report 6's case, set in the menu)
        "limit_over_refresh": bool(triage.limit_over_refresh(log)) or bool(
            limits and rates and s.get("vsync") != "off" and int(max(limits, key=limits.get)) > max(rates)),
        "signatures": [i for i, _, _, _ in triage.signatures({"play.log": log}, table)],
    }


def triage_report(r, table):
    """One row: public fields of the report, its log's numbers, its flags."""
    pc = parse_pc(r.get("pc"))
    row = {"id": r["id"], "version": r["version"], "verdict": r["verdict"], "status": r.get("status", ""),
           "updated": r.get("updated", ""), "system": r.get("system", ""), "proton": bool(r.get("proton")),
           "os": pc["os"], "cpu": pc["cpu"], "gpu": pc["gpu"], "driver": pc["driver"], "ram_gb": pc["ram_gb"],
           "has_log": r.get("log") is not None, "changed": r.get("changed", "")}
    flags = []
    note = r.get("note") or ""
    if SHAKE_RX.search(note):
        flags.append("weapon-shake")
    if row["has_log"]:
        n = log_numbers(r["log"], table)
        row.update(n)
        # a log cut at its head (only the last 2 MB kept) has no settings: no word on the cache either
        if n["header"] and (n["pipelines"] or 0) < COLD_CACHE:
            flags.append("cold-cache")
        if n["limit_over_refresh"]:
            flags.append("limit-over-refresh")
        if n["hangs"]:
            flags.append("hang")
        if n["crashes"]:
            flags.append("crash")
        if n["limit_changed"]:
            flags.append("limit-changed")
        if n["end"] == "no end line":
            flags.append("cut-log")
        flags += n["signatures"]
    row["flags"] = flags
    return row


def rows_of(paths, table):
    return sorted((triage_report(r, table) for r in merge(read_export(p) for p in paths).values()),
                  key=lambda x: -x["id"])


# --- output ------------------------------------------------------------------------------------------------------

def fmt(v):
    if v is None:
        return "-"
    if isinstance(v, float):
        return f"{v:g}" if v == int(v) else f"{v:.2f}".rstrip("0")
    if isinstance(v, bool):
        return "yes" if v else "no"
    if isinstance(v, list):
        return ", ".join(v)
    return str(v)


def table_out(head, rows, md):
    rows = [[fmt(c) for c in r] for r in rows]
    if md:
        return "\n".join(["| " + " | ".join(head) + " |", "|" + "---|" * len(head)] +
                         ["| " + " | ".join(r) + " |" for r in rows])
    w = [max(len(x) for x in col) for col in zip(head, *rows)]
    return "\n".join("  ".join(c.ljust(n) for c, n in zip(r, w)).rstrip() for r in [head] + rows)


REPORT_COLS = [("id", "id"), ("version", "version"), ("verdict", "verdict"), ("status", "status"),
               ("system", "system"), ("proton", "proton"), ("cpu", "CPU"), ("gpu", "GPU"), ("driver", "driver"),
               ("ram_gb", "RAM GB"), ("has_log", "log"), ("windows", "windows"), ("median_fps", "median"),
               ("p5_fps", "p5"), ("gaps_50", ">=50ms"), ("gaps_100", ">=100ms"), ("hangs", "hangs"),
               ("crashes", "crashes"), ("end", "end"), ("fps_limit", "limit at start"), ("limits", "limits"),
               ("vsync", "vsync"),
               ("display_hz", "Hz"), ("present_mode", "present"), ("flags", "flags"), ("changed", "changed")]


def cmd_reports(a, table):
    rows = rows_of(a.export, table)
    if a.json:
        return json.dumps(rows, indent=1, ensure_ascii=False)
    return table_out([h for _, h in REPORT_COLS], [[r.get(k) for k, _ in REPORT_COLS] for r in rows], a.md)


def bucket(limit):
    """Reports are comparable when the limits of most of their gameplay windows fall in the same bucket."""
    try:
        n = int(limit)
    except (TypeError, ValueError):
        return "?"
    return "off" if n <= 0 else "30" if n <= 30 else "60" if n <= 60 else ">60"


def vkey(v):
    """v1.2.3 sorts above v1.2.3-rc1, its pre-release."""
    m = re.match(r"v?(\d+)\.(\d+)\.(\d+)(.*)", v or "")
    return (*map(int, m.groups()[:3]), not m.group(4), m.group(4)) if m else (-1, 0, 0, False, v or "")


FLAGS = ("weapon-shake", "cold-cache", "limit-over-refresh", "limit-changed", "hang", "crash", "cut-log")
NOTE_FLAGS = ("weapon-shake",)    # from the note: a share of every report; the others need a log


def cmd_versions(a, table):
    rows = rows_of(a.export, table)
    out = []
    for v in sorted({r["version"] for r in rows}, key=vkey, reverse=True):
        rs = [r for r in rows if r["version"] == v]
        logged = [r for r in rs if r["has_log"]]
        med = {}
        for r in logged:
            if r["median_fps"] is not None:
                med.setdefault(bucket(r["limit"]), []).append(r["median_fps"])
        out.append({"version": v, "reports": len(rs),
                    "verdicts": {k: sum(r["verdict"] == k for r in rs) for k in ("Plays great", "Has problems",
                                                                                 "Won't run")},
                    "with_log": len(logged), "without_log": len(rs) - len(logged),
                    "median_fps_by_limit": {b: (statistics.median(x), len(x)) for b, x in sorted(med.items())},
                    "flags": {f: sum(f in r["flags"] for r in rs) for f in FLAGS}})
    since = None
    if a.since:
        old = merge([read_export(a.since)])
        new = merge(read_export(p) for p in a.export)
        since = {"new": sorted(set(new) - set(old)), "gone": sorted(set(old) - set(new)),
                 "changed": [(i, f"{old[i]['version']} {old[i]['verdict']}", f"{new[i]['version']} {new[i]['verdict']}")
                             for i in sorted(set(old) & set(new))
                             if (old[i]["version"], old[i]["verdict"]) != (new[i]["version"], new[i]["verdict"])]}
    if a.json:
        return json.dumps({"versions": out, "since": since}, indent=1)
    head = ["version", "reports", "great", "problems", "won't run", "log", "no log", "median fps by limit (n)"] + \
        [f"{f} %" for f in FLAGS]
    body = [[o["version"], o["reports"], *o["verdicts"].values(), o["with_log"], o["without_log"],
             "; ".join(f"{b}: {fmt(m)} ({n})" for b, (m, n) in o["median_fps_by_limit"].items()) or "-",
             *(f"{100 * o['flags'][f] / n:.0f}" if (n := o["reports"] if f in NOTE_FLAGS else o["with_log"]) else "-"
               for f in FLAGS)] for o in out]
    text = table_out(head, body, a.md)
    if since:
        text += (f"\n\nsince {os.path.basename(a.since)}: {len(since['new'])} new "
                 f"({', '.join(map(str, since['new'])) or 'none'}); {len(since['gone'])} gone; "
                 f"{len(since['changed'])} changed")
        text += "".join(f"\n  {i}: {o} -> {n}" for i, o, n in since["changed"])
    return text


def gpu_family(gpu, cpu=""):
    g = gpu.upper()
    if re.search(r"CUSTOM GPU 0405|CUSTOM GPU 0932|VAN GOGH|SEPHIROTH", g):    # the Steam Deck LCD, OLED
        return "AMD", "Steam Deck APU"
    if re.search(r"RTX|GTX|GEFORCE|NVIDIA|QUADRO", g):
        if re.search(r"QUADRO RTX \d{4}", g):    # Turing
            return "NVIDIA", "RTX 20"
        if re.search(r"RTX A\d{3,4}\b", g):    # Ampere
            return "NVIDIA", "RTX 30"
        m = re.search(r"RTX\s*(\d)\d{2,3}\b", g)
        if m:
            return "NVIDIA", f"RTX {m.group(1)}0"
        return "NVIDIA", "GTX" if "GTX" in g else "other"
    if "ARC" in g:    # a bare "Arc(TM) Graphics" is a Core Ultra's own GPU
        return "Intel", "Arc" if re.search(r"ARC\S*\s+[A-Z]\d{3}", g) else "iGPU"
    if re.search(r"RADEON|\bRX\b", g):
        m = (re.search(r"RX\s*(\d)\d{3}", g) or re.search(r"PRO W(\d)\d{3}", g) or
             re.search(r"RADEON\s*(\d)\d0M", g))
        if not m and re.fullmatch(r"(AMD )?RADEON(\(TM\))? GRAPHICS", g.strip()):
            return "AMD", "iGPU"    # an APU's GPU without a model number
        gen = {"9": "RDNA 4", "8": "RDNA 3.5", "7": "RDNA 3", "6": "RDNA 2", "5": "RDNA 1"}.get(m.group(1) if m else "",
                                                                                                 "older")
        return "AMD", gen
    if re.search(r"INTEL|UHD|IRIS", g) or (g.strip() == "GRAPHICS" and re.search(r"intel|core", cpu, re.I)):
        return "Intel", "iGPU"
    return "other", "other"


def cpu_family(cpu):
    m = re.search(r"Ryzen (?:AI )?\d+ (?:PRO )?(\d)\d{3}", cpu)
    if m:
        return "AMD", f"Ryzen {m.group(1)}000"
    m = re.search(r"Ryzen AI \d+ (?:HX |PRO )?(\d)\d{2}\b", cpu)
    if m:
        return "AMD", f"Ryzen AI {m.group(1)}00"
    if "Ryzen" in cpu or "AMD" in cpu:
        return "AMD", "other"
    if "Xeon" in cpu:
        return "Intel", "Xeon"
    if "Core Ultra" in cpu:
        return "Intel", "Core Ultra"
    m = re.search(r"(\d+)th Gen", cpu)
    if m:
        return "Intel", f"Core gen {m.group(1)}"
    m = re.search(r"i\d-(\d{3,5})(?!\d)", cpu)
    if m:    # i7-920: gen 1; i7-9700K: 9; i5-1135G7, i5-10400: 11, 10
        d = m.group(1)
        return "Intel", f"Core gen {1 if len(d) == 3 else d[:2] if len(d) == 5 or d[0] == '1' else d[0]}"
    if re.search(r"Core|Pentium|Celeron|Intel", cpu):
        return "Intel", "other"
    return "other", "other"


def os_kind(r):
    if re.search(r"steamos|steam deck", r["os"], re.I) or gpu_family(r["gpu"])[1] == "Steam Deck APU":
        return "Steam Deck"
    if r["system"] == "Linux":
        return "Linux+Proton" if r["proton"] else "Linux"
    return r["system"] or "?"


def ram_bucket(gb):
    if gb is None:
        return "?"
    return next(name for top, name in ((12, "8 GB or less"), (24, "16 GB"), (40, "32 GB"), (80, "64 GB"),
                                       (1 << 30, "more than 64 GB")) if gb < top)


def cmd_hardware(a, table):
    rows = rows_of(a.export, table)
    latest = max((r["version"] for r in rows), key=vkey)
    groups = {"GPU": lambda r: " ".join(gpu_family(r["gpu"], r["cpu"])),
              "CPU": lambda r: " ".join(cpu_family(r["cpu"])), "OS": os_kind, "RAM": lambda r: ram_bucket(r["ram_gb"])}
    out = {}
    for g, key in groups.items():
        c = {}
        for r in rows:
            n, great = c.get(key(r), (0, 0))
            c[key(r)] = (n + 1, great + (r["version"] == latest and r["verdict"] == "Plays great"))
        out[g] = dict(sorted(c.items(), key=lambda kv: -kv[1][0]))
    if a.json:
        return json.dumps({"latest": latest, "groups": out}, indent=1)
    return "\n\n".join(table_out([g, "reports", f"plays great on {latest}"],
                                 [[k, n, "yes" if great else "no"] for k, (n, great) in c.items()], a.md)
                       for g, c in out.items())


# --- issue tables ------------------------------------------------------------------------------------------------

def load_issues(path=ISSUES):
    """[(id, issue number, label)] from the mapping table (tab-separated: id, issue, label; # comments)."""
    out = []
    with open(path, encoding="utf-8") as f:
        for n, line in enumerate(f, 1):
            line = line.rstrip("\n")
            if not line or line.startswith("#") or line.startswith("id\t"):
                continue
            cols = line.split("\t")
            if len(cols) != 3 or not cols[0].isdigit() or not re.fullmatch(r"#\d+", cols[1]):
                raise ValueError(f"{path}:{n}: want id, #issue, label")
            out.append((int(cols[0]), int(cols[1][1:]), cols[2]))
    return out


ISSUE_COLS = ["Report", "Id", "Version", "Verdict", "CPU", "GPU", "Limit / V-Sync", "Median fps", "p5 fps",
              "Gaps >= 100 ms", "Hangs", "End"]


def issue_table(mapped, rows):
    """The markdown table for one issue's mapped reports, in the mapping's order."""
    body = []
    for rid, label in mapped:
        r = rows.get(rid)
        if r is None:
            body.append([label, rid, "not in this export"] + ["-"] * 9)
            continue
        if not r["has_log"]:
            body.append([label, rid, r["version"], r["verdict"], r["cpu"], r["gpu"], "no log"] + ["-"] * 5)
            continue
        end = r["end"] + (f", {r['end_kind']}" if r["end_kind"] else "")
        more = ([f"also {', '.join(r['limits'][1:])}"] if len(r["limits"]) > 1 else []) + \
            ([f"{r['fps_limit']} at start"] if r["fps_limit"] not in ("?", r["limit"]) else [])
        lim = r["limit"] + (f" ({'; '.join(more)})" if more else "")
        body.append([label, rid, r["version"], r["verdict"], r["cpu"], r["gpu"], f"{lim} / {r['vsync']}",
                     r["median_fps"], r["p5_fps"], r["gaps_100"], r["hangs"], end])
    return table_out(ISSUE_COLS, body, True)


def new_body(body, tab, source):
    """(new body, note): the table between the markers, or the markers and the table added at the end."""
    block = f"{BEGIN}\n{tab}\n\n<sub>From the RecompLauncher export of {source} (tools/triage.py issues).</sub>\n{END}"
    i, j = body.find(BEGIN), body.find(END)
    if i >= 0 and j > i:
        return body[:i] + block + body[j + len(END):], ""
    return body.rstrip("\n") + "\n\n" + block + "\n", "the markers are not in the body: they would be added at the end"


def fetch_body(n):
    # read-only: the body as it is now
    return subprocess.run(["gh", "issue", "view", str(n), "--json", "body", "-q", ".body"], check=True,
                          capture_output=True, text=True).stdout


def cmd_issues(a, table):
    rows = {r["id"]: r for r in rows_of(a.export, table)}
    exported = max(read_export(p)["exported"] for p in a.export)[:10]
    files = dict(x.split("=", 1) for x in a.body_file)
    by = {}
    for rid, n, label in load_issues(a.mapping):
        by.setdefault(n, []).append((rid, label))
    wanted = [int(str(x).lstrip("#")) for x in a.issue] or sorted(by)
    out = []
    for n in wanted:
        if n not in by:
            out.append(f"#{n}: no report mapped in {os.path.relpath(a.mapping, ROOT)}")
            continue
        tab = issue_table(by[n], rows)
        if str(n) in files:
            with open(files[str(n)], encoding="utf-8") as f:
                body = f.read()
        else:
            body = fetch_body(n)
        body = body.replace("\r\n", "\n")
        body += "" if body.endswith("\n") else "\n"    # gh ends it with one; a file may not
        new, note = new_body(body, tab, exported)
        diff = "".join(difflib.unified_diff(body.splitlines(True), new.splitlines(True), f"#{n} now",
                                            f"#{n} with the table"))
        text = (f"# #{n}: {note}\n" if note else "") + (diff or f"# #{n}: no change\n")
        if a.out:
            os.makedirs(a.out, exist_ok=True)
            with open(os.path.join(a.out, f"issue-{n}.diff"), "w", encoding="utf-8") as f:
                f.write(text)
            with open(os.path.join(a.out, f"issue-{n}.body.md"), "w", encoding="utf-8") as f:
                f.write(new)
            path = os.path.abspath(os.path.join(a.out, f"issue-{n}.body.md"))
            home = os.path.expanduser("~")
            if path.startswith(ROOT + os.sep):    # no home folder in what may be pasted
                path = os.path.relpath(path, ROOT)
            elif path.startswith(home + os.sep):
                path = "~" + path[len(home):]
            text += f"# to apply, the maintainer runs: gh issue edit {n} --body-file {path}\n"
        out.append(text.rstrip("\n"))
    return "\n\n".join(out)


def main(argv=None):
    ap = argparse.ArgumentParser(prog="triage.py", description=__doc__.split("\n\n")[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    for c, h in (("reports", "one row per report, with its log's numbers and flags"),
                 ("versions", "verdicts, logs, fps and flags per version"),
                 ("hardware", "what the reports ran on"),
                 ("issues", "the numbers table of each mapped issue, as a diff of its body")):
        p = sub.add_parser(c, help=h)
        p.add_argument("export", nargs="+", help="RecompLauncher export(s), .zip or unpacked folder; the newer "
                                                 "'updated' of a report wins")
        p.add_argument("--table", default=triage.TABLE, help="the signatures table")
        if c != "issues":
            g = p.add_mutually_exclusive_group()
            g.add_argument("--json", action="store_true")
            g.add_argument("--md", action="store_true", help="markdown tables")
        if c == "versions":
            p.add_argument("--since", metavar="OLD", help="an older export: new reports, changed verdicts or versions")
        if c == "issues":
            p.add_argument("--issue", action="append", default=[], help="issue number (default: every mapped one)")
            p.add_argument("--mapping", default=ISSUES, help="report-to-issue table (default: %(default)s)")
            p.add_argument("--body-file", action="append", default=[], metavar="N=FILE",
                           help="read issue N's body from FILE instead of gh")
            p.add_argument("--out", help="also write issue-N.diff and issue-N.body.md here")
    a = ap.parse_args(argv)
    table = triage.load_table(a.table)
    print({"reports": cmd_reports, "versions": cmd_versions, "hardware": cmd_hardware,
           "issues": cmd_issues}[a.cmd](a, table))
    return 0


if __name__ == "__main__":
    sys.exit(main())
