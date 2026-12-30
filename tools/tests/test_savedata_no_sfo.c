/* Patch 3053: a save folder with the title's file but no PARAM.SFO is a save, not new data: reported as new, the
 * title wrote a fresh save over the file. An empty folder, or one with only the system's PARAM.PFD, stays new data
 * (Virtua Fighter 5 needs that). Includes the patched tree's cellSaveData.c for its static function. */
#include "cellSaveData.c"

uint8_t* vm_base;
uint32_t ppu_vm_size;
void (*g_ps3_guest_caller)(uint32_t, uint64_t, uint64_t, uint64_t, uint64_t, uint64_t, uint64_t, uint64_t, uint64_t);

static int fails;
static void check(const char* root, const char* dir, const char* file, int want)
{
    char p[1024];
    snprintf(p, sizeof p, "%s/%s", root, dir);
    mkdir(p, 0755);
    if (file) {
        snprintf(p, sizeof p, "%s/%s/%s", root, dir, file);
        FILE* f = fopen(p, "wb");
        if (!f) { perror(p); fails++; return; }
        fputs("x", f);
        fclose(f);
        snprintf(p, sizeof p, "%s/%s", root, dir);
    }
    const int got = dir_has_save(p);
    if (got != want) { fprintf(stderr, "FAIL: %s with %s: dir_has_save %d, not %d\n", dir, file ? file : "nothing", got, want); fails++; }
}

int main(int argc, char** argv)
{
    if (argc < 2) return 2;
    char none[1024];
    snprintf(none, sizeof none, "%s/none", argv[1]);
    if (dir_has_save(none)) { fprintf(stderr, "FAIL: a folder that is not there\n"); fails++; }
    check(argv[1], "empty", NULL, 0);
    check(argv[1], "pfd", "PARAM.PFD", 0);
    check(argv[1], "sfo", "PARAM.SFO", 1);
    check(argv[1], "data", "PROFILE.SAV", 1);
    if (!fails) puts("ok   a save without its PARAM.SFO is not new data");
    return fails != 0;
}
