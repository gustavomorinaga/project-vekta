#!/usr/bin/env python3
"""Host test for tools/install-matrix.py: --dry-run runs, starts and locks nothing, and its plan keeps the machine
rules (every scenario under work/build.lock, KZ_JOBS=4 and --jobs 4, the Windows VM untouched without --windows, and
with it reverted, started before its scenarios and shut down after them even when one fails); the install folder has
a space and an accent; a scenario with no copy is "not run" (exit 3); the verdict reads the install record (compile
done: pass; stopped with a reason: fail; nothing: silent). No game data, no network, no container or VM: the commands
are only planned or given to a stand-in."""
import importlib.util
import json
import os
import re
import subprocess
import sys
import tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
TOOL = os.path.join(ROOT, "tools", "install-matrix.py")
spec = importlib.util.spec_from_file_location("install_matrix", TOOL)
mx = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mx)
fails = 0


def check(cond, what):
    global fails
    if not cond:
        fails += 1
        print("FAIL:", what)


cfg = json.loads(subprocess.run([sys.executable, TOOL, "--example-config"], capture_output=True, text=True,
                                check=True).stdout)
with tempfile.TemporaryDirectory() as t:
    conf = os.path.join(t, "matrix.json")
    with open(conf, "w", encoding="utf-8") as f:
        json.dump(cfg, f)
    out = os.path.join(t, "results")
    lock = os.path.join(ROOT, "work", "build.lock")
    had_lock = os.path.exists(lock)

    # --dry-run without --windows: the Linux plan only
    p = subprocess.run([sys.executable, TOOL, "--config", conf, "--dry-run", "--out", out], capture_output=True,
                       text=True, encoding="utf-8")
    text = p.stdout
    check(p.returncode == 3, f"a dry run with copies missing exits 3 (not run): {p.returncode} {p.stderr}")
    check(not os.path.exists(out) and os.path.exists(lock) == had_lock, "a dry run writes and locks nothing")
    check("virsh" not in text and "ssh " not in text and "Windows VM off" in text,
          "without --windows the VM is not touched")
    runs = [b.split("\nlock ")[0] for b in re.split(r"^\$ ", text, flags=re.M)[1:]]   # each command, all its lines
    locks = [ln for ln in text.splitlines() if ln.startswith("lock ")]
    check(len(runs) == 4 and len(locks) == 4, f"two copies on two images, each under the lock: {len(runs)} {len(locks)}")
    check(all("build.lock" in ln for ln in locks), "the lock is work/build.lock")
    check(all("KZ_JOBS=4" in ln and "--jobs 4" in ln for ln in runs), "KZ_JOBS=4 and --jobs 4 in every run")
    check(all(mx.HOSTILE in ln for ln in runs) and " " in mx.HOSTILE and not mx.HOSTILE.isascii(),
          "the install folder has a space and an accent")
    check("--copy /copy/KILLZONE_TRILOGY" in text and "--rap /rap/EP9000-NPEA00418_00-GKILLZONE1000001.rap" in text,
          "the copy and its .rap are given read-only to the first run")
    check(text.count("| not run |") == len(mx.IDS) * 2 - 4, "scenarios without a copy are listed as not run")

    # --windows: revert, start, the scenario under the lock, shut down last
    p = subprocess.run([sys.executable, TOOL, "--config", conf, "--dry-run", "--out", out, "--windows",
                        "--only", "disc-trilogy-us", "--images", "ubuntu:22.04"], capture_output=True, text=True,
                       encoding="utf-8")
    lines = p.stdout.splitlines()
    idx = lambda s: next((i for i, ln in enumerate(lines) if s in ln), -1)  # noqa: E731
    check(p.returncode == 0, f"every configured scenario planned: exit {p.returncode}")
    order = [idx("snapshot-revert"), idx("virsh start"), idx("disc-trilogy-us on windows"), idx("virsh shutdown")]
    check(all(i >= 0 for i in order) and order == sorted(order), f"VM order revert, start, run, shut down: {order}")
    check(idx("virsh shutdown") == max(i for i, ln in enumerate(lines) if ln.startswith("$ ")),
          "the VM shutdown is the last command")
    check("@('--copy', 'E:\\copies\\KILLZONE_TRILOGY')" in p.stdout and "$env:KZ_JOBS = '4'" in p.stdout and
          "D:\\" + mx.HOSTILE in p.stdout, "the Windows script: the copy, KZ_JOBS=4, the folder on D:")

    # the VM is shut down even when a scenario fails
    calls = []

    def fake(argv, **kw):
        calls.append(argv)
        if argv[0] == "ssh" and "-EncodedCommand" in argv and len(calls) > 4:
            raise RuntimeError("the VM fell over")
        return subprocess.CompletedProcess(argv, 0)
    m = mx.Matrix(dict(cfg, windows=dict(cfg["windows"], boot_wait=1)), os.path.join(t, "w"), run=fake,
                  say=lambda s: None, lock_path=os.path.join(t, "build.lock"), sleep=lambda s: None)
    try:
        m.windows(["disc-trilogy-us"])
        check(False, "the failure goes through")
    except RuntimeError:
        pass
    check(calls[-1] == cfg["windows"]["stop"], f"the VM is shut down after a failure: {calls[-1]}")

    # verdicts from the record
    sys.path.insert(0, os.path.join(ROOT, "tools", "release"))
    import install_record as ir
    d = os.path.join(t, "v")
    os.makedirs(d)
    check(mx.verdict(d)[0] == "silent", "no record: silent")
    for e in ({"run": "a", "event": "start", "step": "compile"}, {"run": "a", "event": "done", "step": "compile",
                                                                   "secs": 99}):
        ir.append(d, e)
    check(mx.verdict(d)[0] == "pass", f"compile done: pass {mx.verdict(d)}")
    d2 = os.path.join(t, "v2")
    ir.append(d2, {"run": "b", "event": "start", "step": "check"})
    ir.append(d2, {"run": "b", "event": "end", "ok": False, "step": "check", "exit": 1})
    with open(os.path.join(d2, "firstrun.out"), "w") as f:
        f.write("REASON the game cannot be used: x\nRESULT ok=0 step=check elapsed=1\n")
    check(mx.verdict(d2)[0] == "fail" and "stopped at step check" in mx.verdict(d2)[1], f"a stop: {mx.verdict(d2)}")
    d3 = os.path.join(t, "v3")
    ir.append(d3, {"run": "c", "event": "start", "step": "lift"})
    check(mx.verdict(d3)[0] == "silent", f"an install that never ended, no RESULT: silent {mx.verdict(d3)}")

    p = subprocess.run([sys.executable, TOOL, "--config", conf, "--dry-run", "--only", "nope"], capture_output=True)
    check(p.returncode == 2, "an unknown scenario is a bad argument")

print("test_install_matrix: " + ("ok" if not fails else f"{fails} failed"))
sys.exit(1 if fails else 0)
