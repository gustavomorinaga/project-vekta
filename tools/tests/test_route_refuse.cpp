/* Builds port/kz1hd/route.cpp against stubs (test_route_refuse.sh) and checks that a route recorded at another tick
 * rate than the game clock's is refused, and that under KZ_ROUTE_EXIT=1 the game then quits with status 4 instead of
 * idling until the script's time limit (seen 2026-12-10: a 144 Hz route at KZ_TICK_HZ=60 idled for 14 minutes). A route
 * file that cannot be opened (a typo in KZ_ROUTE_PLAY) is refused the same way. */
#include <cstdio>
#include <cstdlib>
#include <cstdint>
#include <sys/wait.h>
#include <unistd.h>
#include "route.h"

extern "C" {
volatile int g_kz_tick_hz = 60;
void ppu_register_function(uint64_t, void (*)(ppu_context*)) {}
void kz_quit(const char*) { _exit(99); }
void ps3_audio_set_clock_ms(double) {}
int ps3_audio_clock_caught_up(void) { return 1; }
void kz_perf_begin(void) {}
void kz_perf_report(const char*) {}
void kz_validation_summary(void) {}
void func_003D48F0(ppu_context*) {}
void func_001A5380(ppu_context*) {}
}
uint8_t vm_read8(uint32_t) { return 0; }
uint32_t vm_read32(uint32_t) { return 0; }
void vm_write8(uint32_t, uint8_t) {}
void vm_write32(uint32_t, uint32_t) {}

static int run(const char* exit_env, const char* route)
{
    const pid_t p = fork();
    if (p == 0) {
        if (exit_env) setenv("KZ_ROUTE_EXIT", exit_env, 1); else unsetenv("KZ_ROUTE_EXIT");
        setenv("KZ_ROUTE_PLAY", route, 1);
        kz_route_register();
        kz_route_tick_begin();
        _exit(0);   /* still running: the replay was turned off and the game goes on */
    }
    int st = 0;
    waitpid(p, &st, 0);
    return WIFEXITED(st) ? WEXITSTATUS(st) : 128 + WTERMSIG(st);
}

int main(int argc, char** argv)
{
    if (argc != 2) return 2;
    FILE* f = fopen(argv[1], "w");
    fprintf(f, "H tick_hz 144\nF 1 1 0 0\n");
    fclose(f);
    int bad = 0;
    int rc = run("1", argv[1]);
    if (rc != 4) { fprintf(stderr, "FAIL: KZ_ROUTE_EXIT=1, refused route: exit status %d, want 4\n", rc); bad = 1; }
    rc = run(nullptr, argv[1]);
    if (rc != 0) { fprintf(stderr, "FAIL: no KZ_ROUTE_EXIT, refused route: exit status %d, want 0 (go on)\n", rc); bad = 1; }
    const char* missing = "/nonexistent/kz-route-missing.route";
    rc = run("1", missing);
    if (rc != 4) { fprintf(stderr, "FAIL: KZ_ROUTE_EXIT=1, missing route: exit status %d, want 4\n", rc); bad = 1; }
    rc = run(nullptr, missing);
    if (rc != 0) { fprintf(stderr, "FAIL: no KZ_ROUTE_EXIT, missing route: exit status %d, want 0 (go on)\n", rc); bad = 1; }
    if (!bad) puts("ok route refusal");
    return bad;
}
