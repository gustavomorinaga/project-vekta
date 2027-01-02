/* Patch 3055: cellSaveData_set_before_write's hook runs once per save, before the first change to a save folder that is
 * there, while its files are still those of the last save; not for a load, for a folder's first save or for a save that
 * changes nothing. Plays the game's part with made-up callbacks; links cellSaveData.c with stubs.
 *   argv[1]: a folder for gamedata; argv[2]: check (the hook's calls), none or empty (no hook, or one that does
 *   nothing: the .sh compares what the two print and leave on the disk). */
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/stat.h>

uint8_t* vm_base;
uint32_t ppu_vm_size;
int g_resv_store_active;
uint32_t g_ww_lo, g_ww_hi;
void ppu_resv_break_store(uint64_t ea) { (void)ea; }
void spu_lockline_lock(void) {}
void spu_lockline_unlock(void) {}
void spu_coh_notify_write(uint32_t addr) { (void)addr; }
int ps3_hle_register_ctx(uint32_t nid, void* fn) { (void)nid; (void)fn; return 0; }
void ps3_ww_report_inline(uint32_t ea) { (void)ea; }

void cellSaveData_set_before_write(void (*fn)(const char* root, const char* dir));
int32_t cellSaveDataAutoSave2(uint32_t version, const char* dirName, uint32_t errDialog, void* setBuf,
                              void* funcStat, void* funcFile, uint32_t container, void* userdata);
int32_t cellSaveDataAutoLoad2(uint32_t version, const char* dirName, uint32_t errDialog, void* setBuf,
                              void* funcStat, void* funcFile, uint32_t container, void* userdata);

/* ---- the game's side: one file operation after another, then the end ---- */
enum { READ, WRITE, DELETE, WRITE_NOTRUNC };   /* CELL_SAVEDATA_FILEOP_* */
enum { STAT = 0x1000, FILES = 0x2000 };        /* the two callbacks' addresses */
enum { DIR_EA = 0x10000, SETBUF_EA = 0x10100, PARAM_EA = 0x11000, NAME_EA = 0x12000, DATA_EA = 0x13000 };
typedef struct { int op; const char *name, *text; } Op;

static const Op* s_op;
static int s_ops, s_set_param;

static void w32(uint32_t ea, uint32_t v) { v = __builtin_bswap32(v); memcpy(vm_base + ea, &v, 4); }
static void game(uint32_t opd, uint64_t cb, uint64_t get, uint64_t set, uint64_t a, uint64_t b, uint64_t c, uint64_t d,
                 uint64_t e)
{
    (void)get; (void)a; (void)b; (void)c; (void)d; (void)e;
    if (opd == STAT) {
        strcpy((char*)vm_base + PARAM_EA, "Title");
        if (s_set_param) w32((uint32_t)set, PARAM_EA);
        return;   /* result 0: go on with the files */
    }
    if (!s_ops) { w32((uint32_t)cb, 1); return; }   /* the last */
    const uint32_t n = s_op->text ? (uint32_t)strlen(s_op->text) : 16;
    strcpy((char*)vm_base + NAME_EA, s_op->name);
    if (s_op->text) memcpy(vm_base + DATA_EA, s_op->text, n);
    w32((uint32_t)set, (uint32_t)s_op->op);
    w32((uint32_t)set + 8, 1);              /* a normal file */
    w32((uint32_t)set + 28, NAME_EA);
    w32((uint32_t)set + 36, n);
    w32((uint32_t)set + 40, n);
    w32((uint32_t)set + 44, DATA_EA);
    s_op++; s_ops--;
}
void (*g_ps3_guest_caller)(uint32_t, uint64_t, uint64_t, uint64_t, uint64_t, uint64_t, uint64_t, uint64_t, uint64_t) = game;

static int run(int save, const char* dir, int set_param, const Op* ops, int n)
{
    strcpy((char*)vm_base + DIR_EA, dir);
    w32(SETBUF_EA + 4, 8);   /* fileListMax */
    s_op = ops; s_ops = n; s_set_param = set_param;
    void *const d = (void*)(uintptr_t)DIR_EA, *const buf = (void*)(uintptr_t)SETBUF_EA;
    void *const stat_cb = (void*)(uintptr_t)STAT, *const file_cb = (void*)(uintptr_t)FILES;
    /* two plain calls: through a pointer, clang's sanitizer compares these declarations with the library's own types */
    const int32_t r = save ? cellSaveDataAutoSave2(0, d, 0, buf, stat_cb, file_cb, 0, NULL)
                           : cellSaveDataAutoLoad2(0, d, 0, buf, stat_cb, file_cb, 0, NULL);
    printf("result: %s %s %08X\n", save ? "save" : "load", dir, (unsigned)r);
    return r;
}
#define RUN(save, dir, param, ...) run(save, dir, param, (const Op[]){__VA_ARGS__}, (int)(sizeof((const Op[]){__VA_ARGS__}) / sizeof(Op)))

/* ---- the host's side ---- */
static char s_root[900];
static int s_calls, fails;
static char s_got_root[1024], s_got_dir[64], s_seen[64];
static long s_sfo;

static long size_of(const char* dir, const char* name)
{
    char p[1100];
    struct stat st;
    snprintf(p, sizeof p, "%s/%s/%s", s_root, dir, name);
    return stat(p, &st) == 0 ? (long)st.st_size : -1;
}
static void hook(const char* root, const char* dir)   /* looks at the save as a copy would */
{
    char p[1200];
    s_calls++;
    snprintf(s_got_root, sizeof s_got_root, "%s", root);
    snprintf(s_got_dir, sizeof s_got_dir, "%s", dir);
    memset(s_seen, 0, sizeof s_seen);
    snprintf(p, sizeof p, "%s/%s/PROFILE.SAV", s_root, dir);
    FILE* f = fopen(p, "rb");
    if (f) { if (!fread(s_seen, 1, sizeof s_seen - 1, f)) s_seen[0] = 0; fclose(f); }
    s_sfo = size_of(dir, "PARAM.SFO");
}
static void empty(const char* root, const char* dir) { (void)root; (void)dir; }
static void want(const char* what, int calls, const char* dir, const char* seen)
{
    if (s_calls != calls || (calls && (strcmp(s_got_root, s_root) || strcmp(s_got_dir, dir) || strcmp(s_seen, seen)))) {
        fprintf(stderr, "FAIL: %s: %d call(s), not %d; root '%s', folder '%s', PROFILE.SAV '%s' (not '%s')\n", what, s_calls,
                calls, s_got_root, s_got_dir, s_seen, seen);
        fails++;
    }
    s_calls = 0;
}

int main(int argc, char** argv)
{
    if (argc < 3) return 2;
    setenv("PS3_GAMEDATA_ROOT", argv[1], 1);
    snprintf(s_root, sizeof s_root, "%s/dev_hdd0/home/00000001/savedata", argv[1]);
    ppu_vm_size = 0x10000000u;
    vm_base = mmap(NULL, ppu_vm_size, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_NORESERVE, -1, 0);
    if (vm_base == MAP_FAILED) { perror("mmap"); return 1; }
    const int check = !strcmp(argv[2], "check");
    if (check) cellSaveData_set_before_write(hook);
    if (!strcmp(argv[2], "empty")) cellSaveData_set_before_write(empty);

    const Op one = {WRITE, "PROFILE.SAV", "one"}, two = {WRITE, "PROFILE.SAV", "two"}, icon = {WRITE, "ICON0.PNG", "icon"};
    const Op three = {WRITE, "PROFILE.SAV", "three"}, four = {WRITE_NOTRUNC, "PROFILE.SAV", "four"}, read = {READ, "PROFILE.SAV", NULL};
    const Op five = {WRITE, "PROFILE.SAV", "five"}, gone = {DELETE, "ICON0.PNG", ""}, mine = {WRITE, "A/B", "bad name"};

    RUN(1, "GAME", 1, one, icon);
    if (check) want("the first save of a new folder", 0, "", "");
    const long sfo = size_of("GAME", "PARAM.SFO");
    RUN(1, "GAME", 1, two, icon);
    if (check) want("the next save", 1, "GAME", "one");
    if (check && (sfo <= 0 || s_sfo != sfo)) { fprintf(stderr, "FAIL: PARAM.SFO in the hook: %ld bytes, not %ld\n", s_sfo, sfo); fails++; }
    RUN(0, "GAME", 0, read);
    if (check) want("a load", 0, "", "");
    RUN(1, "GAME", 0, read);
    if (check) want("a save that writes nothing", 0, "", "");
    RUN(1, "GAME", 0, read, three, icon);
    if (check) want("a save without a PARAM.SFO: before the first write", 1, "GAME", "two");
    RUN(1, "GAME", 0, four);
    if (check) want("a write that does not cut the file", 1, "GAME", "three");
    RUN(1, "GAME", 0, gone, five);
    if (check) want("a delete", 1, "GAME", "foure");
    RUN(1, "GAME", 0, mine);
    if (check) want("a write the library refuses", 1, "GAME", "five");

    /* a folder with files but no PARAM.SFO: "new" to the game, which then writes over them */
    char p[1100];
    snprintf(p, sizeof p, "%s/HALF", s_root);
    mkdir(p, 0755);
    snprintf(p, sizeof p, "%s/HALF/PROFILE.SAV", s_root);
    FILE* f = fopen(p, "wb");
    if (!f || fputs("old", f) < 0 || fclose(f) != 0) { perror(p); return 1; }
    RUN(1, "HALF", 1, one);
    if (check) want("a folder without PARAM.SFO", 1, "HALF", "old");

    if (check && !fails) puts("savedata_before_write: OK");
    return fails != 0;
}
