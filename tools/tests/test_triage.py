#!/usr/bin/env python3
"""Host test for tools/triage.py and tools/crash-signatures.tsv: made-up log snippets in the shape of the reports
received (#121 Reports 4-8, #129, #193, #195, #199, #202) get the right known problem, the stall summary and the
frame-limit note; a clean log gets none. Every line here is synthetic, written from the port's log formats
(docs/dev/crash-reports.md, port/kz1hd/stall_log.h) and the issues' descriptions: no player's log, path or name."""
import importlib.util
import os
import sys
import tempfile
import zipfile

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
spec = importlib.util.spec_from_file_location("triage", os.path.join(ROOT, "tools", "triage.py"))
triage = importlib.util.module_from_spec(spec)
spec.loader.exec_module(triage)
TABLE = triage.load_table()
fails = 0


def check(cond, what):
    global fails
    if not cond:
        fails += 1
        print("FAIL:", what)


def ids(texts):
    return [r[0] for r in triage.signatures(texts, TABLE)]


HEADER = """[kz] Project Vekta 0.0.0 (commit 0000000, patch set 0123456789abcdef)
[kz-sys] os: Windows 10 (10.0.19045)
[kz-sys] cpu: Example 8-Core Processor
[kz-sys] settings: antialiasing=on fps_limit=60 vsync=on
[kz-sys] display: 1920x1080@60Hz
[RSX vulkan] driver: Example driver 1.0 (driver id 1, conformance 1.3.0.0)
"""

# #129 Report 2: a null read in AMD's driver while the MLAA pass compiles; the support package's symbolized copy names
# the port's frame.
crash129 = HEADER + """[RSX vulkan] building the MLAA pass
[kz-crash] begin
[kz-crash] exception: 0xC0000005 EXCEPTION_ACCESS_VIOLATION
[kz-crash] module: amdvlk64.dll+0x771ade
[kz-crash] #0 amdvlk64.dll+0x771ade
[kz-crash] #14 KZ1HD.exe+0x1a0f00
[kz-crash] signature: KZ-0000-0001
[kz-crash] end
"""
with tempfile.TemporaryDirectory() as t:
    z = os.path.join(t, "support.zip")
    with zipfile.ZipFile(z, "w") as f:
        f.writestr("play.log", crash129)
        f.writestr("crash/crash-20260101-000000-named.txt", "#14 KZ1HD.exe+0x1a0f00 vk_mlaa_build+0x336\n")
        f.writestr("saves/kz1hd_pc.ini.bin", "not text")
    texts = triage.read_source(z)
    check(sorted(texts) == ["crash/crash-20260101-000000-named.txt", "play.log"], f"zip text members: {sorted(texts)}")
    got = ids(texts)
    check(got[:1] == ["mlaa-amd-compile"] and "amd-driver-crash" in got, f"#129 in a support package: {got}")
    lines, _ = triage.report(texts, TABLE)
    check("ended: crash report, signature KZ-0000-0001 (0xC0000005 EXCEPTION_ACCESS_VIOLATION)" in lines,
          f"#129 ending: {lines}")
    check("gpu: ?; driver: Example driver 1.0 (driver id 1, conformance 1.3.0.0)" in lines, "driver line")
    check(any(x.startswith("  mlaa-amd-compile (#129): ") and x.endswith(
        "[in play.log, crash/crash-20260101-000000-named.txt]") for x in lines), f"#129 members: {lines}")
    # the play.log alone, without the named copy: the driver crash, not the MLAA one
    check(ids({"play.log": crash129}) == ["amd-driver-crash"], "#129 play.log alone")

# a support package whose last run ended cleanly, with an earlier session's crash and its report: the ending is the
# last run's, and the old crash's row names the files it came from
with tempfile.TemporaryDirectory() as t:
    z = os.path.join(t, "support.zip")
    with zipfile.ZipFile(z, "w") as f:
        f.writestr("play.log", HEADER)
        f.writestr("logs/play-20261201-000000.log", crash129)
        f.writestr("crash/crash-20261201-000000.txt", crash129)
    lines, found = triage.report(triage.read_source(z), TABLE)
    check("ended: no crash or hang report" in lines, f"old session's crash is not the last run's ending: {lines}")
    check([r[3] for r in found] == [["logs/play-20261201-000000.log", "crash/crash-20261201-000000.txt"]],
          f"old crash's members: {found}")

# #129, after 0.7.0: the compile did not return last time, MLAA left out
check(ids({"play.log": HEADER + "[RSX vulkan] the MLAA pass: its compile did not return on this driver last time "
                                "(the game closed in it?), so it is left out\n"}) == ["mlaa-left-out"], "#129 left out")

# #199: Skirmish on Park Terminal, the stream skipped ahead, then no new frame
freeze = HEADER + """[cellGcmSys] FIFO resync (park) 0x00012340 -> put 0x00015670
[kz-hang] begin
[kz-hang] no new frame for 5 s
[kz-hang] frames: 41234
[kz-hang] end
"""
check(ids({"play.log": freeze}) == ["fifo-freeze", "fifo-resync"], f"#199 freeze: {ids({'play.log': freeze})}")
lines, _ = triage.report({"play.log": freeze}, TABLE)
check("ended: hang report (no signature)" in lines, "#199 ending")
check(ids({"play.log": HEADER + "[cellGcmSys] FIFO resync (park) 0x1 -> put 0x2\n"}) == ["fifo-resync"],
      "#199 a resync the game survived")

# #246, #266, #272, #276, #281: the main thread in CopyFrame's wait for the post-process queue, the vblank handler on
# its lock or not; the names are in the support package's symbolized copy only. The wait alone (jm_gfx's, in
# another caller) is not it.
hang246 = """begin
no new frame for 5 s
thread: 1 main
#7 KZ1HD.exe+0x4801fe  func_000679F8+0x59e
#8 KZ1HD.exe+0x48082e  func_00067ADC+0x10e
#9 KZ1HD.exe+0xc9e7b1  func_001109E8+0x591
thread: 2 unnamed
#2 KZ1HD.exe+0x6fe3c  _ZL16sys_lwmutex_lockP11ppu_context+0x4fc
#4 KZ1HD.exe+0xca1d9d  func_00110E74+0x2bd
end
"""
hang_name = "crash/hang-20260101-000000.symbolized.txt"
got = ids({"play.log": HEADER, hang_name: hang246})
check(got == ["post-queue-hang"], f"#246 hang: {got}")
# one of #276's two reports, and #281's: the same wait, the vblank handler not on the lock
free = hang246.split("thread: 2")[0] + "thread: 2 unnamed\n#3 KZ1HD.exe+0x41e1b5c  gcm_isr_thread+0x3c\nend\n"
got = ids({"play.log": HEADER, hang_name: free})
check(got == ["post-queue-hang"], f"#276 hang without the vblank handler: {got}")
other = hang246.replace("func_001109E8", "func_0021E28C")
check(not ids({"play.log": HEADER, hang_name: other}), "another wait on a job queue is not #246")

# #195: the Linux folder's first run in a path with a space
fr195 = ('CMake Error: file INSTALL cannot find\n  "~/Game Library/project-vekta/work/linux-deps-build/sdl2/libSDL2.so": '
         "No such file or directory.\n")
check(ids({"firstrun-20260101-000000.log": fr195}) == ["sdl2-path-space"], "#195")

# #193: the setup heard nothing from the build; and the 0.8.1 first run healing a moved folder
check(ids({"setup.log": "The build did not start (no word from it in two minutes). Start Project Vekta from the "
                        "Start menu\n"}) == ["moved-folder"], "#193 before 0.8.1")
check(ids({"firstrun.log": "a fresh build: the port folder was moved or renamed (it was ~/Games/old)\n"})
      == ["moved-folder-healed"], "#193 healed")

# #202: a folder with an .iso given as the installed game
check(ids({"setup.log": "No PARAM.SFO in this folder. Pick the installed game folder\n"}) == ["no-param-sfo"], "#202")

# #121 Report 6: 144 on a 120 Hz display with V-Sync on
r6 = HEADER.replace("fps_limit=60", "fps_limit=144").replace("@60Hz", "@120Hz")
lines, found = triage.report({"play.log": r6}, TABLE)
check(not found, f"#121 Report 6 matches no crash row: {found}")
check(any(x.startswith("note: frame limit 144 above the display's 120 Hz with V-Sync on") for x in lines),
      f"#121 Report 6 note: {lines}")
for s in ("fps_limit=144 vsync=off", "fps_limit=0 vsync=on", "fps_limit=120 vsync=on"):
    log = HEADER.replace("fps_limit=60 vsync=on", s).replace("@60Hz", "@120Hz")
    check(not triage.limit_over_refresh(log), f"no note for {s} at 120 Hz")
# SDL reports 0 Hz when it does not know the rate: no note
check(not triage.limit_over_refresh(HEADER.replace("@60Hz", "@0Hz")), "no note for a 0 Hz display")

# an AMD card: the driver by its id, V-Sync On as FIFO, a compile that never returned; nothing on another vendor's
amd = HEADER + "[RSX vulkan] window present mode 2 (0 immediate, 1 mailbox, 2 fifo)\n"
cut = amd + "[RSX vulkan] building the MLAA pass\n"
FIFO, CUT = "V-Sync On runs as FIFO", "the log ends inside a compile: building the MLAA pass"
for what, log, want in (
        ("AMD's own, V-Sync On", amd, ["AMD driver: AMD's own", FIFO]),
        ("MAILBOX", amd.replace("mode 2", "mode 1"), ["AMD driver: AMD's own"]),
        ("V-Sync FIFO, chosen", amd.replace("vsync=on", "vsync=fifo"), ["AMD driver: AMD's own"]),
        ("AMDVLK", HEADER.replace("driver id 1,", "driver id 2,"), ["AMD driver: AMDVLK, discontinued"]),
        ("RADV", HEADER.replace("driver id 1,", "driver id 3,"), ["AMD driver: RADV"]),
        ("a cut compile", cut, ["AMD driver: AMD's own", FIFO, CUT]),
        ("a finished compile", cut + "[RSX vulkan] the MLAA pass: built in 17364 ms\n", ["AMD driver: AMD's own", FIFO]),
        ("NVIDIA", cut.replace("driver id 1,", "driver id 4,"), []),
        ("a two-digit id", cut.replace("driver id 1,", "driver id 13,"), []),
        ("no driver line", "[kz] Project Vekta 0.0.0\n", [])):
    got = triage.amd_notes(log)
    check(len(got) == len(want) and all(g.strip().startswith(w) for g, w in zip(got, want)), f"AMD, {what}: {got}")
    check([x for x in triage.report({"play.log": log}, TABLE)[0] if x in got] == got, f"AMD, {what}: in the report")

# #121 Reports 4 and 8: long frames between loads, a texture burst, a pipeline built mid-frame (the stall log's lines)
stall = HEADER + """[kz-stall] 812.345 s, frame 48211: 73.4 ms, cause pipeline; program 1 in 3.2 ms, pipeline 2 in 61.0 ms, unaccounted 9.2 ms
[rsx stall] 812.330 s: pipeline 38.5 ms (driver)
[rsx stall] 812.340 s: pipeline 22.0 ms (listed, waited for)
[kz-stall] 900.100 s, frame 52000: 413.0 ms, cause texture new; texture new 48 in 384.0 ms, unaccounted 29.0 ms
[kz-stall] 950.000 s, frame 53000: 120.0 ms, cause 2D screen, no 3D; texture update 3 in 2.0 ms, unaccounted 118.0 ms
[kz-stall] 951.000 s, frame 53010: 55.0 ms, cause movie, movie open, no 3D; unaccounted 55.0 ms
"""
st = triage.stalls(stall)
check(st["frames"] == 4, f"stall count: {st}")
check(st["by_cause"] == {"pipeline": (1, 73.4), "texture new": (1, 413.0), "2D screen": (1, 120.0),
                         "movie": (1, 55.0)}, f"by cause: {st['by_cause']}")
check(st["worst"][0][:3] == (413.0, 900.1, 52000), f"worst: {st['worst']}")
check(st["waits"][0] == (38.5, 812.33, "pipeline", "driver") and len(st["waits"]) == 2, f"waits: {st['waits']}")
lines, _ = triage.report({"play.log": stall}, TABLE)
check("long frames: 4: texture new 1 (413 ms), 2D screen 1 (120 ms), pipeline 1 (73 ms), movie 1 (55 ms)" in lines,
      f"stall summary: {lines}")
check("shader waits: 2, longest pipeline 38.5 ms at 812.330 s (driver)" in lines, "wait summary")

# a clean session: nothing
lines, found = triage.report({"play.log": HEADER}, TABLE)
check(not found and "ended: no crash or hang report" in lines and not any(x.startswith("note:") for x in lines),
      f"clean log: {lines}")

# the table: four columns, unique ids, every row matched by a case above
rows = triage.load_table()
check(len({r[0] for r in rows}) == len(rows), "unique ids")
covered = {"mlaa-amd-compile", "mlaa-left-out", "amd-driver-crash", "fifo-freeze", "fifo-resync", "sdl2-path-space",
           "moved-folder", "moved-folder-healed", "no-param-sfo", "post-queue-hang"}
check(ids({"play.log": HEADER + "[RSX vulkan] device lost in vkQueueSubmit\n"}) == ["device-lost"], "device lost")
covered.add("device-lost")
check({r[0] for r in rows} == covered, f"rows without a case: {sorted({r[0] for r in rows} - covered)}")
with tempfile.TemporaryDirectory() as t:
    bad = os.path.join(t, "bad.tsv")
    open(bad, "w").write("x\t-\tonly three\n")
    try:
        triage.load_table(bad)
        check(False, "a row with three columns is refused")
    except ValueError:
        pass

print("test_triage:", "FAIL" if fails else "ok")
sys.exit(1 if fails else 0)
