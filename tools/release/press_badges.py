#!/usr/bin/env python3
"""Launcher badges: checks assets/press/, the badges the README, docs/INSTALL.md and the site show.

  assets/press/recomplauncher/  badge-dark.svg and badge-dark.png from RecompLauncher's press kit
                                (https://recomplauncher.com/press). Its README says badge-dark works on light and dark
                                pages, so only that one is kept.
  assets/press/quiver/          available-on-quiver.png, the badge Quiver Launcher's developer panel gives
                                (https://quiverlauncher.com/badges/available-on-quiver.png), twice the size it is shown.

Both are the launchers' own files, byte for byte: never recoloured, stretched or redrawn, and linked to the port's page
there. Their SHA-256 is pinned below (KIT). To take a newer badge, replace the file and its SHA-256.

    python3 tools/release/press_badges.py    # exit 1 when a badge is missing or changed
"""
import hashlib
import pathlib
import sys

ROOT = pathlib.Path(__file__).resolve().parents[2]
PRESS = ROOT / "assets" / "press"
RECOMPLAUNCHER_PAGE = "https://recomplauncher.com/game/project-vekta"
QUIVER_PAGE = "https://quiverlauncher.com/apps/killzone-hd-project-vekta"
QUIVER_BADGE = "quiver/available-on-quiver.png"
# RecompLauncher press kit (recomplauncher-press-kit.zip, files dated 2026-10-27), checked 2026-11-20; Quiver's badge
# downloaded 2026-12-29.
KIT = {
    "recomplauncher/badge-dark.svg": "ad29e778c2e8c6c6dbe95fa100914ea2e8d36346c0fa09308ec2a051c5c300a8",
    "recomplauncher/badge-dark.png": "21182acee84aa869a68923e4647b0ff4e4e2bf968004590c893a1003fe631600",
    QUIVER_BADGE: "f353029371e3523f97ef6a51d95971fcbfc6e0a0fdf8a55a0a26b2ef5aa81c89",
}


def problems(press=PRESS):
    out = []
    for rel, want in KIT.items():
        p = press / rel
        if not p.is_file():
            out.append(f"{rel} missing (copy it unchanged from the launcher)")
        elif hashlib.sha256(p.read_bytes()).hexdigest() != want:
            out.append(f"{rel} is not the launcher's file (SHA-256 pinned in KIT): use it unchanged")
    return out


def main():
    bad = problems()
    for p in bad:
        print("press_badges:", p, file=sys.stderr)
    if not bad:
        print("press_badges: ok")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
