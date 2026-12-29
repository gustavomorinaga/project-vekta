#!/usr/bin/env python3
"""Read-only check that a published GitHub release and the repository at its tag agree.

After Project Pyrrhus's and Project Helghast's tools/release/release_check.py (undecuple, MIT), with this project's
names, version source and assets. Run by .github/workflows/release-check.yml on `release: published` (and by hand
through workflow_dispatch); standard library only, so it is host-tested (tools/tests/test_release_check.py). It reads;
it never edits a release, pushes or tags.

  release_check.py --tag vX.Y.Z --release FILE|-  [--assets DIR] [--root DIR]

--release is the release JSON (GitHub REST: tag_name, name, draft, prerelease, body, assets[].name). Checks:
  1 tag = "v" + VERSION at the checked-out tag (release_version.py, the one version source)
  2 published (not a draft), a pre-release exactly up to 0.8.2 (from 0.9.0 a normal release, so that a
    client reading .../releases/latest gets the game, not a deps-* mirror), title = tag, body names the version
  3 assets are exactly the ones release.yml publishes: project-vekta-<version>-source.tar.gz (pack_source.py), the
    Windows setup program project-vekta-<version>-setup.exe (build_setup.py), the Windows folder as a zip,
    project-vekta-<version>-windows.zip (assemble_payload.py --zip), after 0.2.0 the Linux folder,
    project-vekta-<version>-linux.tar.xz (assemble_payload.py --platform linux --tar; a .tar.gz up to 0.6.0),
    SHA256SUMS, and up to 0.7.0 a .sha256 for each file
  4 (with --assets) SHA256SUMS lists exactly those files and matches them, and up to 0.7.0 each .sha256 does too
  5 (with --root) README.md and site/index.html link releases/tag/<tag>
Prints one line per problem; exit 0 only when there are none.
"""
import argparse
import hashlib
import json
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import pack_source  # noqa: E402
import release_version  # noqa: E402

SUMS = "SHA256SUMS"


def per_file_sums(version):
    """Up to 0.7.0 each file was published with its own .sha256 beside it; from 0.8.0 SHA256SUMS alone."""
    return release_version.key(version) < release_version.key("0.8.0")


def files(version):
    """The release's files, each listed in SHA256SUMS. The Linux folder comes with the releases after 0.2.0: a
    .tar.gz up to 0.6.0, a .tar.xz from 0.7.0 on."""
    out = [pack_source.name(version), f"project-vekta-{version}-setup.exe", f"project-vekta-{version}-windows.zip"]
    v = tuple(int(x) for x in version.split("."))
    if v > (0, 2, 0):
        out.append(f"project-vekta-{version}-linux.tar.{'xz' if v >= (0, 7, 0) else 'gz'}")
    return out


def expected_assets(version):
    return [n for f in files(version) for n in ((f, f + ".sha256") if per_file_sums(version) else (f,))] + [SUMS]


def check_release(rel, tag, version):
    errs = []
    if tag != "v" + version:
        errs.append(f"tag {tag} is not v{version} (VERSION)")
    if rel.get("tag_name") != tag:
        errs.append(f"release tag_name {rel.get('tag_name')!r} is not {tag!r}")
    if rel.get("draft"):
        errs.append("release is still a draft")
    want_pre = release_version.key(version) < release_version.key("0.9.0")   # 0.9.0 on: normal releases
    if bool(rel.get("prerelease")) != want_pre:
        errs.append(f"prerelease is {bool(rel.get('prerelease'))} but version {version} needs {want_pre}")
    if rel.get("name") != tag:
        errs.append(f"release title {rel.get('name')!r} is not the tag {tag!r}")
    if version not in (rel.get("body") or ""):
        errs.append(f"release body does not name {version}")
    have = [a.get("name") for a in rel.get("assets", [])]
    want = expected_assets(version)
    errs += [f"missing asset {n}" for n in want if n not in have]
    errs += [f"unexpected asset {n}" for n in have if n not in want]
    errs += [f"duplicate asset {n}" for n in sorted({n for n in have if have.count(n) > 1})]
    return errs


def sha256_file(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def parse_sums(path):
    """{name: hash} from 'HASH  NAME' / 'HASH *NAME' lines; unreadable lines become '?bad line' keys."""
    out = {}
    with open(path, encoding="utf-8") as f:
        for line in f:
            m = re.fullmatch(r"([0-9a-fA-F]{64}) [ *](.+?)\r?\n?", line)
            if m:
                out[m.group(2)] = m.group(1).lower()
            elif line.strip():
                out["?bad line: " + line.strip()] = ""
    return out


def check_hashes(d, version):
    sums_path = os.path.join(d, SUMS)
    if not os.path.exists(sums_path):
        return [f"{SUMS} not downloaded"]
    sums = parse_sums(sums_path)
    errs = [f"{SUMS}: {k[1:]}" for k in sums if k.startswith("?")]
    want = files(version)
    errs += [f"{SUMS} lists {k}, which the release does not carry" for k in sums
             if not k.startswith("?") and k not in want]
    for n in want:
        p = os.path.join(d, n)
        if not os.path.exists(p):
            errs.append(f"{n} not downloaded")
            continue
        actual = sha256_file(p)
        if sums.get(n) != actual:
            errs.append(f"{SUMS} entry for {n} is {sums.get(n)!r}, file is {actual}")
        if not per_file_sums(version):
            continue
        sp = p + ".sha256"
        if not os.path.exists(sp):
            errs.append(f"{n}.sha256 not downloaded")
            continue
        own = parse_sums(sp)
        if own.get(n) != actual:
            errs.append(f"{n}.sha256 says {own.get(n)!r}, file is {actual}")
    return errs


def check_links(root, tag):
    errs = []
    for rel in ("README.md", os.path.join("site", "index.html")):
        p = os.path.join(root, rel)
        if not os.path.exists(p):
            errs.append(f"{rel} missing at the tag")
            continue
        with open(p, encoding="utf-8") as f:
            if f"releases/tag/{tag}" not in f.read():
                errs.append(f"{rel} does not link releases/tag/{tag}")
    return errs


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--tag", required=True)
    ap.add_argument("--release", required=True, help="release JSON file, or - for stdin")
    ap.add_argument("--assets", help="folder with the downloaded assets")
    ap.add_argument("--root", default=release_version.REPO, help="repository root at the tag")
    a = ap.parse_args(argv)
    if a.release == "-":
        rel = json.load(sys.stdin)
    else:
        with open(a.release, encoding="utf-8") as f:
            rel = json.load(f)
    try:
        version = release_version.read(a.root)
    except ValueError as e:
        print(f"release-check: FAIL: {e}")
        return 1
    errs = check_release(rel, a.tag, version)
    if a.assets:
        errs += check_hashes(a.assets, version)
    errs += check_links(a.root, a.tag)
    for e in errs:
        print("release-check: FAIL: " + e)
    if not errs:
        print(f"release-check: {a.tag} OK")
    return 1 if errs else 0


if __name__ == "__main__":
    sys.exit(main())
