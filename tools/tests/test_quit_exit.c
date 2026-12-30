/* The exit code of a quit (port/kz1hd/quit_exit.h) on Windows (under Wine, tools/wine-host-tests.sh), with a stand-in
 * for a DLL that misbehaves when the process ends (#121): this file built with -shared -DKZ_TEST_DLL, which ends the
 * process with code 1 in its detach call. With _exit (the old quit) the code becomes 1; kz_quit_exit keeps the one it
 * was given. */
#include <stdio.h>
#include <stdlib.h>
#include "quit_exit.h"

#ifdef KZ_TEST_DLL
BOOL WINAPI DllMain(HINSTANCE h, DWORD reason, LPVOID reserved)
{
    (void)h; (void)reserved;
    if (reason == DLL_PROCESS_DETACH) TerminateProcess(GetCurrentProcess(), 1);
    return TRUE;
}
#else

static int child(const char *how)
{
    char exe[MAX_PATH];
    STARTUPINFOA si = {sizeof si};
    PROCESS_INFORMATION pi;
    DWORD code = 99;
    _putenv_s("KZ_TEST_QUIT", how);
    GetModuleFileNameA(NULL, exe, sizeof exe);
    if (!CreateProcessA(exe, NULL, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) return -1;
    WaitForSingleObject(pi.hProcess, 60000);
    GetExitCodeProcess(pi.hProcess, &code);
    return (int)code;
}

int main(void)
{
    const char *how = getenv("KZ_TEST_QUIT");
    int fails = 0, rc;
    if (how) {
        if (!LoadLibraryA("quit_detach_dll.exe")) return 98;
        if (*how == 'o') _exit(0);   /* the old quit */
        kz_quit_exit(atoi(how));
    }
    if ((rc = child("old")) != 1) { printf("FAIL: the stand-in DLL does not change _exit's code: %d\n", rc); fails++; }
    if ((rc = child("0")) != 0) { printf("FAIL: a quit ended with %d, want 0\n", rc); fails++; }
    if ((rc = child("78")) != 78) { printf("FAIL: a lost GPU ended with %d, want 78\n", rc); fails++; }
    _putenv_s("KZ_TEST_QUIT", "");
    if (!fails) puts("quit exit: OK");
    return fails;
}
#endif
