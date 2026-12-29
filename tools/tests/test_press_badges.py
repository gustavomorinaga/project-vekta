#!/usr/bin/env python3
"""Host test for tools/release/press_badges.py: the committed badges are the launchers' own files (pinned SHA-256); a
changed or missing one is refused; the README, docs/INSTALL.md and the site link both badges to the port's pages and
show Quiver's at half its size, as tall as RecompLauncher's."""
import importlib.util
import pathlib
import shutil
import struct
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location("press_badges", ROOT / "tools/release/press_badges.py")
press = importlib.util.module_from_spec(spec)
spec.loader.exec_module(press)
fails = 0


def check(cond, what):
    global fails
    if not cond:
        fails += 1
        print("FAIL:", what)


bad = press.problems()
check(not bad, f"the badges are the launchers' files: {bad}")

with tempfile.TemporaryDirectory() as tmp:
    copy = pathlib.Path(tmp) / "press"
    shutil.copytree(press.PRESS, copy)
    for rel in press.KIT:
        f = copy / rel
        data = f.read_bytes()
        f.write_bytes(data + b"changed")
        check(any(rel in p for p in press.problems(copy)), f"a changed {rel} is refused")
        f.unlink()
        check(any(rel in p for p in press.problems(copy)), f"a missing {rel} is refused")
        f.write_bytes(data)

width, height = struct.unpack(">II", (press.PRESS / press.QUIVER_BADGE).read_bytes()[16:24])   # the PNG's IHDR
for rel in ("README.md", "docs/INSTALL.md", "site/index.html", "site/plain.html"):
    text = (ROOT / rel).read_text(encoding="utf-8")
    check(press.RECOMPLAUNCHER_PAGE in text and "press/recomplauncher/badge-dark.svg" in text,
          f"{rel} links the RecompLauncher badge to the port's page")
    check(f'<a href="{press.QUIVER_PAGE}"><img src="' in text and
          f'press/{press.QUIVER_BADGE}" width="{width // 2}" height="{height // 2}"' in text and height // 2 == 56,
          f"{rel} links the Quiver badge to the port's page, at {width // 2}x56")

print("test_press_badges:", "FAIL" if fails else "ok")
sys.exit(1 if fails else 0)
