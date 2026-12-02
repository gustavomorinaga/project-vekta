#!/usr/bin/env python3
"""Writes <run>.run.json beside a game run's log: what was run, so that two results can be told apart later.

    run_manifest.py <log> --binary <file> [--route <file>] [--note "level 4 ..."] [--out <json>]

The manifest (schema_version 1): when it was written; the repository's commit, branch and whether the tree had
uncommitted changes (the build may hold them); the binary's sha256, size and modification time; the route's sha256;
and from the log, the session header (each "[kz-sys] <key>: <value>" line: os, cpu, cores, memory, env, settings,
...), the GPU and its driver ("[RSX vulkan] gpu: ...", patch 2082) and the [route]/[perf] summary lines. A log with no
header (a run that never started) still gets a manifest, with those fields empty. tools/perf/route_play.sh and the
tools/tests/ingame_*.py checks write one for every run; it holds the log's environment line, so it stays in work/
with the log. Standard library only.
"""
import argparse
import datetime
import hashlib
import json
import os
import re
import subprocess

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def git(*args):
    r = subprocess.run(["git", "-C", ROOT, *args], capture_output=True, text=True)
    return r.stdout.strip() if r.returncode == 0 else None


def file_info(path):
    if not path or not os.path.isfile(path):
        return None
    st = os.stat(path)
    return {"name": os.path.basename(path), "sha256": sha256(path), "bytes": st.st_size,
            "modified": datetime.datetime.fromtimestamp(st.st_mtime, datetime.timezone.utc).isoformat(timespec="seconds")}


def from_log(path):
    sys_lines, gpu, summary = {}, None, []
    if os.path.exists(path):
        with open(path, errors="replace") as f:
            for line in f:
                line = line.rstrip("\n")
                m = re.match(r"\[kz-sys\] ([\w-]+): (.*)$", line)
                if m:
                    k, v = m.group(1), m.group(2)
                    if k in sys_lines:   # display: one line per monitor
                        sys_lines[k] = (sys_lines[k] if isinstance(sys_lines[k], list) else [sys_lines[k]]) + [v]
                    else:
                        sys_lines[k] = v
                    continue
                m = re.match(r"\[RSX vulkan\] gpu: (.*)$", line)
                if m and gpu is None:
                    gpu = m.group(1)
                elif re.match(r"\[route\] (replay|loop \d+) ended|\[perf\] (replay|loop \d+): \d+ presents", line):
                    summary.append(line)
    return sys_lines, gpu, summary


def manifest(log, binary, route=None, note=None):
    status = git("status", "--porcelain", "--untracked-files=no")
    sys_lines, gpu, summary = from_log(log)
    return {"schema_version": 1, "report": "run",
            "written": datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds"),
            "log": os.path.basename(log), "note": note,
            "repo": {"commit": git("rev-parse", "HEAD"), "branch": git("rev-parse", "--abbrev-ref", "HEAD"),
                     "dirty": bool(status) if status is not None else None,
                     "changed_files": len(status.splitlines()) if status else 0},
            "binary": file_info(binary), "route": file_info(route),
            "gpu": gpu, "session": sys_lines, "summary": summary}


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("log")
    ap.add_argument("--binary", required=True)
    ap.add_argument("--route")
    ap.add_argument("--note")
    ap.add_argument("--out", help="default: the log's name with .run.json for .log")
    a = ap.parse_args()
    out = a.out or (a.log[:-4] if a.log.endswith(".log") else a.log) + ".run.json"
    with open(out, "w", encoding="utf-8") as f:
        json.dump(manifest(a.log, a.binary, a.route, a.note), f, indent=1, sort_keys=True)
        f.write("\n")


if __name__ == "__main__":
    main()
