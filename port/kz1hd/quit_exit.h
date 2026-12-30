/*
 * Killzone 1 HD -- the end of the process at quit (main.cpp kz_quit_code), with the exit code it was given.
 *
 * On Windows _exit is ExitProcess: every loaded DLL (the graphics driver, DLSS, overlays) gets its detach call before
 * the process ends, and one that takes seconds there keeps the game alive after its "[kz] quitting" line, while one
 * that crashes or ends the process itself replaces the code (#121: exit 1 after Quit Game). The logs are flushed and
 * the saves finished by then, so TerminateProcess ends the process at once, code kept. Elsewhere _exit already does.
 */
#ifndef KZ_QUIT_EXIT_H
#define KZ_QUIT_EXIT_H
#ifdef _WIN32
#include <windows.h>
#include <process.h>
#else
#include <unistd.h>
#endif

static inline void kz_quit_exit(int code)
{
#ifdef _WIN32
    TerminateProcess(GetCurrentProcess(), (UINT)code);
#endif
    _exit(code);
}
#endif
