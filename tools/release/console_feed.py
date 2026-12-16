#!/usr/bin/env python3
"""Windows only: run a program with one line typed into a console of its own, hidden (the data step's RPCS3).

    console_feed.py -- PROGRAM [ARGS...]      (the line comes on standard input, a pipe)

Why: on Windows, RPCS3's --decrypt does not read the key it asks for from its standard input. It attaches to its
parent's console (or opens a new one when the parent has none) and reads the console input, CONIN$, one word at a
time; an empty read (end of file) ends the run, and a refused key gets the question again. Read for behaviour only in
RPCS3's rpcs3/rpcs3.cpp (the --decrypt branch) and rpcs3/util/console.cpp (attach_console), commit
1808e241d7b1bfb1c521e392b4c51a7d5494e9ca, the pinned 0.0.43-20640 build of tools/release/rpcs3_disc.py; RPCS3 is
GPL-2.0 and nothing of it is copied here.

How: rpcs3_import._run_one starts this script with CREATE_NO_WINDOW: a console of its own with no window, so none is
shown and none is handed to Windows Terminal.
It reads the line from its standard input, turns the console's echo off, puts the line and Enter into the console's
input buffer (WriteConsoleInputW), and starts the program, which attaches to this console as its parent's and reads
those keys. When the program asks for the key a second time (RPCS3's ASK on the screen twice: the key was refused),
this script ends it. Typing Ctrl+Z after the key does not stop it on Windows: the C runtime hands a console reader
Ctrl+Z as a character, not end of file (Wine's ends the read), so RPCS3 waited for another key until the watchdog
(tools/tests/test_console_feed.py's stand-in on a Windows 11 machine, 2026-12-16). When the program ends, the text it
wrote on the console goes to standard output and this script exits with its code (1 when it was ended). The line goes
to no file, command line or environment, and with the echo off not to the console's screen either (the script refuses
to type it when the echo cannot be turned off). Standard library only.

kill_on_close(handle): the caller's own guard (rpcs3_import, tools/kzbuild.py): a process put in a job that ends it,
and every process it starts, when the job's handle is closed or the caller ends, even by TerminateProcess.
"""
import subprocess
import sys

ASK = "Enter KLIC of "   # RPCS3's question (rpcs3.cpp, see above); a second one means the key was refused

if sys.platform == "win32":
    import ctypes
    from ctypes import wintypes as W

    K = ctypes.WinDLL("kernel32", use_last_error=True)
    K.CreateFileW.restype = W.HANDLE
    K.CreateFileW.argtypes = [W.LPCWSTR, W.DWORD, W.DWORD, W.LPVOID, W.DWORD, W.DWORD, W.HANDLE]
    K.CreateJobObjectW.restype = W.HANDLE
    K.CreateJobObjectW.argtypes = [W.LPVOID, W.LPCWSTR]
    for _f in ("CloseHandle", "GetConsoleMode", "SetConsoleMode", "WriteConsoleInputW", "AssignProcessToJobObject",
               "SetInformationJobObject", "GetConsoleScreenBufferInfo", "ReadConsoleOutputCharacterW"):
        getattr(K, _f).restype = W.BOOL
    K.CloseHandle.argtypes = [W.HANDLE]
    K.AssignProcessToJobObject.argtypes = [W.HANDLE, W.HANDLE]
    K.SetInformationJobObject.argtypes = [W.HANDLE, ctypes.c_int, W.LPVOID, W.DWORD]
    K.GetConsoleMode.argtypes = [W.HANDLE, W.LPDWORD]
    K.SetConsoleMode.argtypes = [W.HANDLE, W.DWORD]
    K.WriteConsoleInputW.argtypes = [W.HANDLE, W.LPVOID, W.DWORD, W.LPDWORD]
    K.GetConsoleScreenBufferInfo.argtypes = [W.HANDLE, W.LPVOID]

    class KEY_EVENT_RECORD(ctypes.Structure):
        _fields_ = [("bKeyDown", W.BOOL), ("wRepeatCount", W.WORD), ("wVirtualKeyCode", W.WORD),
                    ("wVirtualScanCode", W.WORD), ("UnicodeChar", W.WCHAR), ("dwControlKeyState", W.DWORD)]

    class INPUT_RECORD(ctypes.Structure):   # EventType then the event union; a key event is its largest member
        _fields_ = [("EventType", W.WORD), ("Event", KEY_EVENT_RECORD)]

    class COORD(ctypes.Structure):
        _fields_ = [("X", W.SHORT), ("Y", W.SHORT)]

    K.ReadConsoleOutputCharacterW.argtypes = [W.HANDLE, W.LPWSTR, W.DWORD, COORD, W.LPDWORD]

    class CONSOLE_SCREEN_BUFFER_INFO(ctypes.Structure):
        _fields_ = [("dwSize", COORD), ("dwCursorPosition", COORD), ("wAttributes", W.WORD),
                    ("srWindow", W.SHORT * 4), ("dwMaximumWindowSize", COORD)]

    class JOBOBJECT_EXTENDED_LIMIT_INFORMATION(ctypes.Structure):
        _fields_ = [("PerProcessUserTimeLimit", ctypes.c_int64), ("PerJobUserTimeLimit", ctypes.c_int64),
                    ("LimitFlags", W.DWORD), ("MinimumWorkingSetSize", ctypes.c_size_t),
                    ("MaximumWorkingSetSize", ctypes.c_size_t), ("ActiveProcessLimit", W.DWORD),
                    ("Affinity", ctypes.c_size_t), ("PriorityClass", W.DWORD), ("SchedulingClass", W.DWORD),
                    ("IoInfo", ctypes.c_uint64 * 6), ("ProcessMemoryLimit", ctypes.c_size_t),
                    ("JobMemoryLimit", ctypes.c_size_t), ("PeakProcessMemoryUsed", ctypes.c_size_t),
                    ("PeakJobMemoryUsed", ctypes.c_size_t)]

GENERIC_RW, SHARE_RW, OPEN_EXISTING = 0xC0000000, 3, 3
ENABLE_ECHO_INPUT = 0x0004
KEY_EVENT, VK_RETURN = 1, 0x0D


def python_exe():
    """A console Python for this script (pythonw.exe has no console to hide)."""
    exe = sys.executable
    return exe[:-len("pythonw.exe")] + "python.exe" if exe.lower().endswith("pythonw.exe") else exe


def kill_on_close(handle):
    """The handle of a new job holding the process handle (and what it starts), which ends them all when it is
    closed (CloseHandle) or when this process ends. shortcut: assigned just after the process started, so a child it
    starts in its first moments could escape; this script starts the program only after its own start-up."""
    job = K.CreateJobObjectW(None, None)
    info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION()
    info.LimitFlags = 0x2000   # JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
    if not job or not K.SetInformationJobObject(job, 9, ctypes.byref(info), ctypes.sizeof(info)) or \
            not K.AssignProcessToJobObject(job, int(handle)):
        raise OSError(ctypes.get_last_error(), "kill_on_close: the job could not be made")
    return job


def close(handle):
    K.CloseHandle(handle)


def _keys(text):
    """The key events (down, up) that type text; '\\r' is Enter."""
    recs = (INPUT_RECORD * (2 * len(text)))()
    for i, ch in enumerate(text):
        vk = VK_RETURN if ch == "\r" else 0
        for j, down in enumerate((True, False)):
            r = recs[2 * i + j]
            r.EventType = KEY_EVENT
            r.Event.bKeyDown, r.Event.wRepeatCount, r.Event.wVirtualKeyCode = down, 1, vk
            r.Event.UnicodeChar = ch
    return recs


def _type(line):
    con = K.CreateFileW("CONIN$", GENERIC_RW, SHARE_RW, None, OPEN_EXISTING, 0, None)
    if con in (None, W.HANDLE(-1).value):
        raise OSError(ctypes.get_last_error(), "no console input (CONIN$)")
    try:
        mode = W.DWORD()
        if not K.GetConsoleMode(con, ctypes.byref(mode)) or \
                not K.SetConsoleMode(con, mode.value & ~ENABLE_ECHO_INPUT):   # the line is never drawn on the console
            raise OSError(ctypes.get_last_error(), "the console's echo could not be turned off")
        recs = _keys(line + "\r")
        n = W.DWORD()
        if not K.WriteConsoleInputW(con, recs, len(recs), ctypes.byref(n)) or n.value != len(recs):
            raise OSError(ctypes.get_last_error(), "WriteConsoleInputW")
        ctypes.memset(recs, 0, ctypes.sizeof(recs))
    finally:
        K.CloseHandle(con)


def _screen():
    """What is on this console's screen, line by line, trailing blanks cut (the program's output). A row filled to
    the last column is taken as wrapped and joined to the next one (a line exactly that long is joined too)."""
    out = K.CreateFileW("CONOUT$", GENERIC_RW, SHARE_RW, None, OPEN_EXISTING, 0, None)
    if out in (None, W.HANDLE(-1).value):
        return ""
    try:
        info = CONSOLE_SCREEN_BUFFER_INFO()
        if not K.GetConsoleScreenBufferInfo(out, ctypes.byref(info)):
            return ""
        width, lines, wrapped = info.dwSize.X, [], False
        buf, n = ctypes.create_unicode_buffer(width), W.DWORD()
        for y in range(info.dwCursorPosition.Y + 1):
            if K.ReadConsoleOutputCharacterW(out, buf, width, COORD(0, y), ctypes.byref(n)):
                row = buf[:n.value].rstrip()
                if wrapped:
                    lines[-1] += row
                else:
                    lines.append(row)
                wrapped = len(row) == width
        return "\n".join(lines).strip("\n")
    finally:
        K.CloseHandle(out)


def main(argv):
    if sys.platform != "win32" or len(argv) < 2 or argv[0] != "--":
        print("usage (Windows): console_feed.py -- PROGRAM [ARGS...] < line", file=sys.stderr)
        return 2
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")   # the pump reads UTF-8; paths may be in any script
    line = sys.stdin.readline().strip()
    _type(line)
    del line
    # shortcut: the watchdog or a stop kills this script here, so a hung RPCS3's console text is not in the log;
    # give this script its own deadline below the watchdog if a hang on Windows needs that text.
    proc = subprocess.Popen(argv[1:], stdin=subprocess.DEVNULL)   # attaches to this console (rpcs3.cpp, see above)
    while True:
        try:
            rc = proc.wait(0.25)
            break
        except subprocess.TimeoutExpired:
            if _screen().count(ASK) > 1:   # the key was refused and RPCS3 waits for another: end it
                proc.kill()
    text = _screen()
    if text:
        print(text, flush=True)
    return rc


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
