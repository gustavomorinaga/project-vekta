#!/usr/bin/env python3
"""Bring the player's Killzone HD save from their RPCS3 into the port, once and only after a yes.

    tools/release/rpcs3_saves.py [--root DIR] [--rpcs3 DIR] --list   the saves found, newest first
    tools/release/rpcs3_saves.py [--root DIR] [--rpcs3 DIR] --copy   copies the newest one of this edition

The install (firstrun.py) and the launcher (launch.py) ask through offer(): only when the port has no save yet, and
one time (work/saves-offer keeps what was answered). --saves copy|skip of both answers beforehand.

What is found: savedata/<title> in the home folders of every RPCS3 rpcs3_locate.py finds (its places and rules, no
wide scans), for the four titles of the game (tools/edition_map.py EDITIONS). A save counts only when it is whole:
  - PARAM.SFO reads, and its SAVEDATA_DIRECTORY is the folder's own name;
  - PROFILE.SAV has 2048 bytes, starts with KLZ_PP__, and the big-endian word at 0x0C is the CRC-32 of its first
    0x640 bytes with that word as zero, or its complement.
So a damaged save, or one still encrypted as a PS3 keeps it, is never offered.

What is copied: PARAM.SFO, PROFILE.SAV and ICON0.PNG, into a folder whose name starts with a dot (the port's save
listing skips those), checked again there, then renamed to the folder this install's game uses: the TITLE_ID of the
PARAM.SFO it runs from (port/kz1hd/main.cpp, cellGame_init_from_paramsfo). RPCS3's files are only read, and a save the
port already has is never touched.

A save of the other title of the same edition (the PlayStation Store's or the disc's) gets this install's title in the
folder's name and in PARAM.SFO; PROFILE.SAV holds no title, so it stays as it is. ASSUMPTION: the game takes such a
save (Simon3Sarkis' port does the same; not tried here in the game). CROSS_REGION: a US save in a European install, or
the other way round, is not offered until that was tried once.

The checks and the rename follow the idea of bring_saves.cpp in Simon3Sarkis' Killzone HD port (NOTICE.md); written
anew here. Exit: 0 = listed or copied, 1 = nothing copied, 2 = usage. Standard library only, Python 3.8+.
"""
import argparse
import datetime
import os
import re
import shutil
import sys
import time
import zlib

HERE = os.path.dirname(os.path.abspath(__file__))
for _p in (os.path.dirname(HERE), HERE):
    if _p not in sys.path:
        sys.path.insert(0, _p)
import edition_map  # noqa: E402
import rpcs3_locate as loc  # noqa: E402  (vendored unchanged from Project Pyrrhus)

CROSS_REGION = False            # offer a US save to a European install and the other way round
MARKER = "saves-offer"          # in the work folder: copied, declined, none (looked, nothing found) or failed
PROFILE, SFO = "PROFILE.SAV", "PARAM.SFO"
FILES = (SFO, PROFILE, "ICON0.PNG")
MAGIC, SIZE, SUMMED, SUM_AT = b"KLZ_PP__", 2048, 0x640, 0x0C
TITLES = tuple(t for ed in edition_map.EDITIONS.values() for t in ed["titles"])
STALE = re.compile(r"\.rpcs3-\d+$")
QUESTION = ("A Killzone HD save was found in your RPCS3 (last played {when}, {path}).\n\nCopy it to Project Vekta? "
            "Your RPCS3 files are not changed.")


def profile_problem(data):
    """Why these bytes are no whole PROFILE.SAV, or None."""
    if len(data) != SIZE:
        return f"{PROFILE} has not {SIZE} bytes"
    if not data.startswith(MAGIC):
        return f"{PROFILE} is not a Killzone HD profile"
    crc = zlib.crc32(data[:SUM_AT] + bytes(4) + data[SUM_AT + 4:SUMMED]) & 0xFFFFFFFF
    if int.from_bytes(data[SUM_AT:SUM_AT + 4], "big") not in (crc, crc ^ 0xFFFFFFFF):
        return f"{PROFILE} is damaged (its checksum does not match)"
    return None


def _is_link(path):
    return os.path.islink(path) or getattr(os.path, "isjunction", lambda p: False)(path)


def save_problem(folder, name=None):
    """Why this folder holds no whole save called name (default: the folder's own name), or None."""
    name = name or os.path.basename(folder)
    if _is_link(folder) or not os.path.isdir(folder):
        return "it is not a folder"
    for f in (SFO, PROFILE):
        if os.path.islink(os.path.join(folder, f)) or not os.path.isfile(os.path.join(folder, f)):
            return f"{f} is missing"
    sfo = loc.param_sfo(folder)
    if not sfo["ok"]:
        return f"{SFO} cannot be read"
    if sfo["keys"].get("SAVEDATA_DIRECTORY") != name:
        return f"{SFO} names another save folder"
    try:
        with open(os.path.join(folder, PROFILE), "rb") as f:
            return profile_problem(f.read(SIZE + 1))
    except OSError as err:
        return f"{PROFILE} cannot be read: {err}"


def find(hint=None):
    """The whole Killzone HD saves of every RPCS3 found (hint: one more folder to look in), newest first:
    [{"path", "name", "region", "time"}]. Reads only."""
    out, seen = [], set()
    for c in loc.find_rpcs3(hint or None):
        for name in TITLES if c.get("root") else ():
            try:
                users = loc.saves(c, name)["users"]
            except OSError:
                continue
            for e in (e for entries in users.values() for e in entries):
                real = os.path.normcase(os.path.realpath(e["path"]))
                if e["name"] != name or real in seen or save_problem(e["path"]):
                    continue
                seen.add(real)
                try:
                    when = os.path.getmtime(os.path.join(e["path"], PROFILE))
                except OSError:
                    continue
                out.append({"path": e["path"], "name": name, "region": edition_map.edition_of(name), "time": when})
    return sorted(out, key=lambda s: -s["time"])


def fitting(saves, name):
    """Those of saves that are offered to the install whose game uses the save folder name."""
    return [s for s in saves if CROSS_REGION or s["region"] == edition_map.edition_of(name)]


def wanted_name(vfs):
    """The save folder of this install's game, the TITLE_ID of the PARAM.SFO it runs from; None when it has none of
    the game's four titles."""
    title = edition_map.sfo_title(os.path.join(vfs, "PS3_GAME", SFO))
    return title if title in TITLES else None


def savedata_dir(run_folder, environ=None):
    """Where the game keeps its saves: gamedata/ in the folder it runs from, or $PS3_GAMEDATA_ROOT (ps3recomp's
    cellSaveData.c reads it)."""
    root = (os.environ if environ is None else environ).get("PS3_GAMEDATA_ROOT") or "gamedata"
    return os.path.join(run_folder, root, "dev_hdd0", "home", "00000001", "savedata")


def port_has_save(run_folder, environ=None):
    """Whether the port has any save, whatever it holds. A folder that cannot be listed counts as one that has."""
    try:
        return any(not n.startswith(".") for n in os.listdir(savedata_dir(run_folder, environ)))
    except FileNotFoundError:
        return False
    except OSError:
        return True


def in_rpcs3(path, hint=None):
    """Whether path lies in an RPCS3's folder or its dev_hdd0, links followed (a savedata folder shared by a link)."""
    def real(p):
        return os.path.normcase(os.path.realpath(p))
    p = real(path)
    for c in loc.find_rpcs3(hint or None):
        for base in (c.get("root"), c.get("dev_hdd0")):
            if base and (p + os.sep).startswith(real(base).rstrip(os.sep) + os.sep):
                return True
    return False


def _remove(folder):
    shutil.rmtree(folder, ignore_errors=True)


def _retitle(sfo, old, new):
    """PARAM.SFO of the copy: the old title becomes the new one wherever it stands. Both have nine letters, so nothing
    in the file moves."""
    with open(sfo, "rb") as f:
        data = f.read()
    with open(sfo, "wb") as f:
        f.write(data.replace(old.encode(), new.encode()))


def _into_place(tmp, final):
    """tmp renamed to final. Never over a save: a rename onto a folder that holds something fails on Linux, onto any
    folder on Windows, where an antivirus may also hold the new files for a moment: then it is tried again."""
    for left in range(4, -1, -1):
        try:
            os.rename(tmp, final)
            return
        except PermissionError:
            if not left or os.path.lexists(final):
                raise
            time.sleep(0.05)


def bring(save, run_folder, name, environ=None, hint=None):
    """Copies save (an entry of find()) into the port as savedata/<name>. None when done, else why not: then nothing
    is left in the port."""
    if port_has_save(run_folder, environ):
        return "Project Vekta already has a save"
    savedata = savedata_dir(run_folder, environ)
    if in_rpcs3(savedata, hint):
        return f"{savedata} is inside an RPCS3 folder"
    try:
        for n in os.listdir(savedata) if os.path.isdir(savedata) else ():
            if STALE.match(n) and not _is_link(os.path.join(savedata, n)):
                _remove(os.path.join(savedata, n))       # a copy that was cut short (the PC lost power)
    except OSError as err:
        return str(err)
    tmp = os.path.join(savedata, f".rpcs3-{os.getpid()}")
    try:
        r = loc.copy_save(save["path"], tmp, overwrite=False, dry_run=False)
        if not r["ok"]:
            return r["text"]
        for n in os.listdir(tmp):
            p = os.path.join(tmp, n)
            if n not in FILES:
                _remove(p) if os.path.isdir(p) else os.remove(p)
        if save["name"] != name:
            _retitle(os.path.join(tmp, SFO), save["name"], name)
        bad = save_problem(tmp, name)
        if bad:
            return f"the copy is not whole: {bad}"
        if port_has_save(run_folder, environ):
            return "Project Vekta already has a save"
        _into_place(tmp, os.path.join(savedata, name))
        return None
    except OSError as err:
        return str(err)
    finally:
        _remove(tmp)        # already renamed when it went well


def _mark(work, text):
    try:
        os.makedirs(work, exist_ok=True)
        with open(os.path.join(work, MARKER), "w", encoding="utf-8", newline="\n") as f:
            f.write(text + "\n")
    except OSError:
        pass        # then it is asked once more


def saved_hint(work):
    """The RPCS3 the player's own game files lie in (work/paths.env), when it is not in a usual place; else None."""
    import firstrun
    import rpcs3_import
    for path in firstrun.read_paths(work).values():
        root = rpcs3_import.rpcs3_root_of(path) if path else None
        if root:
            return str(root)
    return None


def when_text(save):
    return datetime.datetime.fromtimestamp(save["time"]).strftime("%Y-%m-%d %H:%M")


def offer(run_folder, vfs, work, yes_no, say, answer=None, hint=None, environ=None):
    """_offer(), and any surprise is told once as a failed copy: it must stop neither a finished install nor the
    game."""
    try:
        return _offer(run_folder, vfs, work, yes_no, say, answer, hint, environ)
    except EOFError:        # the console was closed at the question: the caller's to handle
        raise
    except Exception as err:   # noqa: BLE001
        _mark(work, "failed")
        say(f"Your RPCS3 save was not copied: {type(err).__name__}: {err}.", error=True)
        return "failed"


def _offer(run_folder, vfs, work, yes_no, say, answer, hint, environ):
    """The one entry of the install and the launcher. Looks for a save and asks yes_no(text) once; answer: "copy"
    copies the newest without asking, "skip" only notes that the player wants none. say(text, error=False) tells what
    was done. Returns "has-save", "asked" (an earlier time), "none", "declined", "copied" or "failed" (told, and asked
    again next time)."""
    if port_has_save(run_folder, environ):
        if answer == "copy":
            say("Project Vekta has a save, so none is copied from RPCS3.")
        return "has-save"
    if answer == "skip":
        _mark(work, "declined")
        return "declined"
    if not answer and os.path.exists(os.path.join(work, MARKER)):
        return "asked"
    name = wanted_name(vfs)
    hint = hint or saved_hint(work)
    saves = fitting(find(hint), name) if name and not in_rpcs3(savedata_dir(run_folder, environ), hint) else []
    if not saves:
        if name:
            _mark(work, "none")
        if answer == "copy":
            say("No whole Killzone HD save of this edition was found in your RPCS3: none was copied.")
        return "none"
    save = saves[0]
    if not answer and not yes_no(QUESTION.format(when=when_text(save), path=save["path"])):
        _mark(work, "declined")
        return "declined"
    why = bring(save, run_folder, name, environ, hint)
    if why:
        say(f"Your RPCS3 save was not copied: {why}.", error=True)
        return "failed"
    _mark(work, "copied")
    say(f"Your RPCS3 save ({save['name']}, last played {when_text(save)}) was copied to Project Vekta.")
    return "copied"


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--root", default=os.path.dirname(os.path.dirname(HERE)), help="the Project Vekta folder")
    ap.add_argument("--rpcs3", metavar="DIR", help="your RPCS3's folder, when it is not in a usual place")
    what = ap.add_mutually_exclusive_group(required=True)
    what.add_argument("--list", action="store_true", help="show the saves found, newest first; changes nothing")
    what.add_argument("--copy", action="store_true", help="copy the newest save of this edition, when Project Vekta "
                                                          "has no save yet")
    a = ap.parse_args(argv)
    import kzbuild
    import launch
    root = os.path.abspath(a.root)
    env = kzbuild.resolve(root=root)
    if a.list:
        name = wanted_name(env["KZ_VFS"])
        saves = find(a.rpcs3 or saved_hint(env["KZ_WORK"]))
        for s in saves:
            note = "" if name and fitting([s], name) else "  (another edition than this install)" if name else ""
            print(f"{when_text(s)}  {s['name']}  {s['path']}{note}")
        if not saves:
            print("no whole Killzone HD save found in an RPCS3")
        return 0
    if not wanted_name(env["KZ_VFS"]):
        print("there is no built game here yet: install Project Vekta first", file=sys.stderr)
        return 1
    got = offer(launch.saves_folder(root), env["KZ_VFS"], env["KZ_WORK"], None, lambda text, error=False: print(text),
                answer="copy", hint=a.rpcs3)
    return 0 if got == "copied" else 1


if __name__ == "__main__":
    sys.exit(main())
