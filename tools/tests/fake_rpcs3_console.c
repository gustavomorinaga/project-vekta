/* A stand-in for the player's rpcs3.exe --decrypt on Windows, for tools/tests/test_console_feed.py (run under Wine by
 * tools/wine-host-tests.sh). Built as a GUI program (-mwindows), as rpcs3.exe is. It takes the key the way RPCS3's
 * --decrypt does (its behaviour, read in rpcs3/rpcs3.cpp and rpcs3/util/console.cpp at commit 1808e241; no RPCS3 code
 * here): attach to the parent's console, or open one, read CONIN$ one word at a time, stop at an empty read (end of
 * file), ask again after a word that is not a key. A key here is any 32 hex digits: they are written to <input>.unedat
 * so that the test can compare them with what it sent. FAKE_RPCS3_HANG=1: never read (the watchdog's case). The
 * process id goes to <input>.pid. */
#include <ctype.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <windows.h>

static int is_key(const char* s)
{
    if (strlen(s) != 32) return 0;
    for (; *s; s++) if (!isxdigit((unsigned char)*s)) return 0;
    return 1;
}

int main(int argc, char** argv)
{
    if (argc != 3 || strcmp(argv[1], "--decrypt") != 0) return 1;
    char path[1024];
    snprintf(path, sizeof path, "%s.pid", argv[2]);
    FILE* f = fopen(path, "w");
    if (f) { fprintf(f, "%lu\n", (unsigned long)GetCurrentProcessId()); fclose(f); }
    if (!(AttachConsole(ATTACH_PARENT_PROCESS) || AllocConsole())) return 3;
    if (!freopen("CONOUT$", "w", stdout) || !freopen("CONIN$", "r", stdin)) return 4;
    printf("Decrypting binaries...\n");
    if (getenv("FAKE_RPCS3_HANG")) for (;;) Sleep(1000);
    for (;;) {
        printf("Enter KLIC of %s\nHexadecimal only, 32 characters:\n", strrchr(argv[2], '\\') ? strrchr(argv[2], '\\') + 1 : argv[2]);
        fflush(stdout);
        char word[128] = "";
        if (scanf("%127s", word) != 1 || !word[0]) break;   /* end of file: RPCS3 stops */
        if (!is_key(word)) { printf("Failed to decrypt with specified KLIC, retrying.\n"); continue; }
        snprintf(path, sizeof path, "%s.unedat", argv[2]);
        FILE* o = fopen(path, "wb");
        if (!o) return 5;
        fputs(word, o);
        fclose(o);
        memset(word, 0, sizeof word);
        printf("Decrypted %s -> %s\n", argv[2], path);
        break;
    }
    printf("Finished decrypting all binaries.\n");
    fflush(stdout);
    return 0;
}
