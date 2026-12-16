#!/usr/bin/env python3
"""Host test for the --json output of the measuring reports: tools/perf/ab_report.py, tools/perf/frametimes.py
(show and soak), tools/prof_report.py and tools/check-deps.sh, and for tools/perf/run_manifest.py (a run's .run.json). Each is run on synthetic logs in a temporary folder
(no game, no GPU) and must print one JSON document with schema_version 1 and the numbers the text report gives."""
import json
import os
import shutil
import subprocess
import sys
import tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
fails = 0


def check(cond, what):
    global fails
    if not cond:
        fails += 1
        print("FAIL:", what)


def run_json(cmd):
    r = subprocess.run(cmd, capture_output=True, text=True)
    try:
        return r.returncode, json.loads(r.stdout)
    except ValueError:
        print("output of", " ".join(cmd), ":", r.stdout[-400:], r.stderr[-400:])
        return r.returncode, None


def route_log(fps, p50, main_pct, pid):
    return (f"[perf] replay: 1000 presents in 10.00 s = {fps:.1f} fps; ms p50 {p50:.2f} p90 6.00 p99 8.00 p99.9 9.00 "
            f"max 12.00; 1% low 50.0 fps, 0.1% low 40.0 fps; 3 stutters (> 2x median)\n"
            f"[perf] replay: thread CPU: KZ1HD/{pid} {main_pct:.1f}%, frame clock/{pid + 1} 40.0%\n"
            f"[route] replay ended: 1000 frames in 10.00 s = {fps:.1f} fps, 1% low 50.0 fps, 0 position differences "
            f"(at most 0)\n")


with tempfile.TemporaryDirectory() as t:
    # ab_report: two pairs, A then B and B then A; B is 10 fps faster in both
    ab = os.path.join(t, "ab")
    os.makedirs(ab)
    open(os.path.join(ab, "setup.txt"), "w").write("A: base\nB: change\n")
    for tag, fps in (("01-A", 100.0), ("02-B", 110.0), ("03-B", 112.0), ("04-A", 102.0)):
        open(os.path.join(ab, tag + ".log"), "w").write(route_log(fps, 1000.0 / fps, 90.0, 500))
        open(os.path.join(ab, tag + ".pid"), "w").write("500\n")
    open(os.path.join(ab, "05-A.log"), "w").write("[route] started\n")   # a run that did not finish
    rc, d = run_json([sys.executable, os.path.join(ROOT, "tools/perf/ab_report.py"), "--json", ab])
    # the unfinished run is not accepted (tools/perf/routes.py): exit status 1, the finished pairs still reported
    check(rc == 1 and d is not None, "ab_report --json prints JSON and exits 1 for the unfinished run")
    if d:
        check(d["schema_version"] == 1 and d["report"] == "ab", "ab_report: schema and report")
        check(d["pairs"] == 2, f"ab_report: 2 pairs, got {d['pairs']}")
        check(d["setup"] == ["A: base", "B: change"], "ab_report: setup lines")
        check([r["finished"] for r in d["runs"]] == [True, True, True, True, False], "ab_report: finished flags")
        diff = {x["key"]: x for x in d["differences"]}
        check(abs(diff["fps"]["b_minus_a"] - 10.0) < 1e-9, "ab_report: fps B - A is 10")
        check(diff["fps"]["ci95"] is not None, "ab_report: an interval with two pairs")
        check("main_ms" in diff, "ab_report: main thread CPU per frame from the pid file")
        check(d["runs"][0]["main_pct"] == 90.0, "ab_report: the main thread's share")
        check(d["accepted"] is False and d["runs"][4]["accepted"] is False, "ab_report: the unfinished run fails")
    r = subprocess.run([sys.executable, os.path.join(ROOT, "tools/perf/ab_report.py"), ab], capture_output=True, text=True)
    check(r.returncode == 1 and "2 pairs; paired difference" in r.stdout, "ab_report: the text report still prints")

    # frametimes show: one file of 4 ms frames, one of 5 ms
    a, b = os.path.join(t, "a.txt"), os.path.join(t, "b.txt")
    open(a, "w").write("# replay\n" + "4.000\n" * 200)
    open(b, "w").write("# replay\n" + "5.000\n" * 200)
    ft = os.path.join(ROOT, "tools/perf/frametimes.py")
    rc, d = run_json([sys.executable, ft, "show", a, b, "--json"])
    check(rc == 0 and d is not None, "frametimes show --json prints JSON")
    if d:
        check(d["schema_version"] == 1 and d["report"] == "frametimes", "frametimes: schema and report")
        check(len(d["files"]) == 2, "frametimes: two files")
        check(abs(d["files"][0]["stats"]["fps"] - 250.0) < 0.01, "frametimes: 4 ms frames are 250 fps")
        check(abs(d["change_percent"]["fps"] - (-20.0)) < 0.01, "frametimes: 250 -> 200 fps is -20 %")
    # frametimes soak: a soak.sh folder
    soak = os.path.join(t, "soak")
    os.makedirs(soak)
    open(os.path.join(soak, "frames.txt"), "w").write("# loop 1\n" + "4.0\n" * 100 + "# loop 2\n" + "5.0\n" * 100)
    open(os.path.join(soak, "samples.csv"), "w").write(
        "t_s,rss_mb,threads,fds,vram_mb,loops\n" + "".join(f"{i * 360},{1000 + i},37,68,250,{1 + i // 6}\n"
                                                           for i in range(11)))
    open(os.path.join(soak, "game.log"), "w").write(
        "".join(f"[route] loop {n} ended: 1000 frames in 4.00 s = {fps} fps, 1% low 50.0 fps\n"
                for n, fps in ((1, 250.0), (2, 200.0))))
    rc, d = run_json([sys.executable, ft, "soak", soak, "--json"])
    check(rc == 0 and d is not None, "frametimes soak --json prints JSON")
    if d:
        check(d["report"] == "soak" and d["schema_version"] == 1, "soak: schema and report")
        check(len(d["loops"]) == 2, f"soak: two loops, got {len(d.get('loops', []))}")
        check(d["series"] and abs(d["series"]["RSS"]["per_hour"] - 10.0) < 1e-6, "soak: RSS grows 10 MB/h")
        check([x["fps"] for x in d["loops"]] == [250.0, 200.0], "soak: fps of each loop")

    # prof_report: needs nm and a binary with symbols; the test's own compiler makes one
    cc = shutil.which("cc") or shutil.which("clang") or shutil.which("gcc")
    check(cc is not None and shutil.which("nm") is not None, "prof_report: a C compiler and nm")
    if cc and shutil.which("nm"):
        src, exe = os.path.join(t, "p.c"), os.path.join(t, "pbin")
        open(src, "w").write("int hot(int x){return x*3;}\nint cold(int x){return x+1;}\n"
                             "int main(int c,char**v){(void)v;return hot(c)+cold(c);}\n")
        subprocess.run([cc, "-O0", "-no-pie", "-o", exe, src], check=True)
        sym = {}
        for line in subprocess.run(["nm", exe], capture_output=True, text=True).stdout.splitlines():
            f = line.split()
            if len(f) == 3:
                sym[f[2]] = int(f[0], 16)
        samples = os.path.join(t, "kz_prof.txt")
        with open(samples, "w") as f:
            for _ in range(30):
                f.write(f"100 main_thread {sym['hot'] + 2:x}\n")
            for _ in range(10):
                f.write(f"100 main_thread {sym['cold'] + 2:x}\n")
        rc, d = run_json([sys.executable, os.path.join(ROOT, "tools/prof_report.py"), samples, exe, "--json"])
        check(rc == 0 and d is not None, "prof_report --json prints JSON")
        if d:
            check(d["schema_version"] == 1 and d["report"] == "prof" and d["samples"] == 40, "prof: schema and 40 samples")
            fn = {x["name"]: x["samples"] for x in d["threads"][0]["functions"]}
            check(fn.get("hot") == 30 and fn.get("cold") == 10, f"prof: 30 samples in hot, 10 in cold, got {fn}")

    # run_manifest: the session header, the GPU line and the summary from a log; the binary's hash
    log, binf, route = os.path.join(t, "r.log"), os.path.join(t, "KZ1HD"), os.path.join(t, "l4.route")
    open(binf, "wb").write(b"binary")
    open(route, "w").write("route")
    open(log, "w").write("[kz-sys] os: Linux 6.1\n[kz-sys] display: one\n[kz-sys] display: two\n"
                         "[kz-sys] settings: fps_limit=60\n[RSX vulkan] gpu: Test GPU, vendor 0x10DE (NVIDIA), device 0x2482, "
                         "driver version 580.1, VRAM 8192 MiB\n" + route_log(200.0, 5.0, 90.0, 7))
    r = subprocess.run([sys.executable, os.path.join(ROOT, "tools/perf/run_manifest.py"), log, "--binary", binf,
                        "--route", route, "--note", "level 4"], capture_output=True, text=True)
    mf = os.path.join(t, "r.run.json")
    check(r.returncode == 0 and os.path.exists(mf), "run_manifest writes r.run.json: " + r.stderr[-300:])
    if os.path.exists(mf):
        d = json.load(open(mf))
        check(d["schema_version"] == 1 and d["report"] == "run" and d["note"] == "level 4", "run: schema and note")
        check(d["binary"]["sha256"] == "9a3a45d01531a20e89ac6ae10b0b0beb0492acd7216a368aa062d1a5fecaf9cd",
              "run: the binary's sha256")
        check(d["route"]["bytes"] == 5, "run: the route's size")
        check(d["session"]["os"] == "Linux 6.1" and d["session"]["display"] == ["one", "two"], "run: session header")
        check(d["gpu"].startswith("Test GPU") and "580.1" in d["gpu"], "run: the GPU and its driver")
        check(len(d["summary"]) == 2, f"run: the [perf] and [route] summary, got {d['summary']}")
        check(isinstance(d["repo"]["dirty"], bool) and d["repo"]["commit"], "run: the repository's commit and state")

# check-deps: the same items as the table, and the exit code says whether something required is missing
cd = os.path.join(ROOT, "tools/check-deps.sh")
rc, d = run_json(["bash", cd, "--json", "--dev"])
check(d is not None, "check-deps --json prints JSON")
if d:
    check(d["schema_version"] == 1 and d["report"] == "check-deps", "check-deps: schema and report")
    check(d["ok"] == (rc == 0), "check-deps: ok matches the exit code")
    names = [x["name"] for x in d["items"]]
    check("CMake" in names and "gdb" in names, "check-deps: a required item and a --dev item")
    check("glslang development files" in names, "check-deps: glslang's CMake package (the black-screen build)")
    check(all(x["status"] in ("ok", "MISSING", "optional") for x in d["items"]), "check-deps: statuses")
    text = subprocess.run(["bash", cd, "--dev"], capture_output=True, text=True).stdout
    check(sum(1 for line in text.splitlines() if not line.startswith("check-deps:")) == len(d["items"]),
          "check-deps: as many rows as the table")

if fails:
    print(f"test_report_json: {fails} failure(s)")
    sys.exit(1)
print("test_report_json: ok")
