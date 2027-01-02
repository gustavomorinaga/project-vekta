/* save_copies.h: the save folder is copied before it is written over, only when its PROFILE.SAV is whole and differs
 * from the newest copy; the newest N copies stay and nothing but this header's own folders is ever removed; whatever
 * goes wrong, the save folder keeps its bytes. argv[1]: an empty folder. The profiles are made here. Builds and runs on
 * Linux and, under Wine, on Windows (tools/wine-host-tests.sh). */
#include "save_copies.h"
#ifndef _WIN32
#include <signal.h>
#include <sys/resource.h>
#include <utime.h>
#endif

static int fails;
#define CHECK(c, ...) do { if (!(c)) { fprintf(stderr, "FAIL (line %d): ", __LINE__); fprintf(stderr, __VA_ARGS__); \
                                       fputc('\n', stderr); fails++; } } while (0)
#define T0 ((time_t)1798891200)   /* 2027-01-02 12:00:00 UTC */

static char root[700], made[KZ_SAVE_PATH];   /* root: this case's savedata */

static const char* at(const char* fmt, const char* a)   /* a path under root; fmt starts after "savedata" */
{
    static char p[4][KZ_SAVE_PATH];
    static int i;
    char tail[600];
    i = (i + 1) % 4;
    snprintf(tail, sizeof tail, fmt, a);
    snprintf(p[i], sizeof p[i], "%s%s", root, tail);
    return p[i];
}
static void put(const char* path, const void* bytes, size_t n)
{
    FILE* f = fopen(path, "wb");
    if (!f || fwrite(bytes, 1, n, f) != n || fclose(f) != 0) { perror(path); exit(1); }
}
static int holds(const char* path, const void* bytes, size_t n)
{
    static unsigned char b[40000];
    FILE* f = fopen(path, "rb");
    if (!f) return 0;
    const size_t got = fread(b, 1, sizeof b, f);
    fclose(f);
    return got == n && !memcmp(b, bytes, n);
}
/* A whole profile; v makes it differ. plain: the sum is the CRC-32 itself, not its complement. */
static unsigned char P[KZ_PROFILE_SIZE];
static const unsigned char* profile(int v, int plain)
{
    memset(P, 0, sizeof P);
    memcpy(P, "KLZ_PP__", 8);
    P[10] = 1; P[11] = 5;
    P[0x140] = (unsigned char)v; P[0x141] = (unsigned char)(v >> 8);
    P[0x700] = 0xEE;   /* after the bytes the sum covers */
    uint32_t c = kz_save_crc32(P, KZ_PROFILE_SUMMED);
    if (!plain) c = ~c;
    for (int i = 0; i < 4; i++) P[12 + i] = (unsigned char)(c >> (24 - 8 * i));
    return P;
}
static void folder_time(const char* path, time_t t)   /* when something was last put in it */
{
#ifdef _WIN32   /* _utime does not open folders */
    const ULONGLONG u = ((ULONGLONG)t + 11644473600ull) * 10000000ull;
    const FILETIME f = {(DWORD)u, (DWORD)(u >> 32)};
    const HANDLE h = CreateFileA(path, FILE_WRITE_ATTRIBUTES, FILE_SHARE_READ | FILE_SHARE_WRITE, NULL, OPEN_EXISTING,
                                 FILE_FLAG_BACKUP_SEMANTICS, NULL);
    const int ok = h != INVALID_HANDLE_VALUE && SetFileTime(h, NULL, NULL, &f);
    if (h != INVALID_HANDLE_VALUE) CloseHandle(h);
#else
    const struct utimbuf f = {t, t};
    const int ok = utime(path, &f) == 0;
#endif
    if (!ok) { fprintf(stderr, "cannot set the time of %s\n", path); exit(1); }
}
static int count_entry(void* n, const char* name, const char* path) { (void)name; (void)path; ++*(int*)n; return 0; }
static int entries(const char* folder) { int n = 0; return kz_save_each(folder, count_entry, &n) == 0 ? n : -1; }

static unsigned char icon[40000 - 1];
static const char sfo[] = "\0PSF made up";

/* A new savedata with one save in it, folder GAME. */
static void start(const char* base, const char* name)
{
    snprintf(root, sizeof root, "%s/%s", base, name);
    if (kz_save_mkdir(root) != 0) { perror(root); exit(1); }
    strcat(root, "/savedata");
    kz_save_mkdir(root);
    kz_save_mkdir(at("/GAME", ""));
    put(at("/GAME/PARAM.SFO", ""), sfo, sizeof sfo);
    put(at("/GAME/ICON0.PNG", ""), icon, sizeof icon);
    put(at("/GAME/PROFILE.SAV", ""), profile(1, 0), KZ_PROFILE_SIZE);
}
static void play(int v) { put(at("/GAME/PROFILE.SAV", ""), profile(v, 0), KZ_PROFILE_SIZE); }
static int copy(time_t now, int keep) { return kz_save_copy(root, "GAME", now, keep, made, sizeof made); }
static int is_there(const char* stamp) { return kz_save_kind(at("-copies/GAME/%s", stamp)) == KZ_SAVE_FOLDER; }
static int copies_made(void) { return kz_save_kind(at("-copies", "")) != KZ_SAVE_NONE; }

int main(int argc, char** argv)
{
    if (argc < 2) return 2;
#ifdef _WIN32
    _putenv("TZ=UTC0");
    _tzset();
#else
    setenv("TZ", "UTC", 1);
    tzset();
#endif
    kz_save_room = 0;   /* whatever this machine has free */
    for (size_t i = 0; i < sizeof icon; i++) icon[i] = (unsigned char)(i * 7 + (i >> 8));

    /* the check of a profile */
    CHECK(kz_save_crc32((const unsigned char*)"123456789", 9) == 0xCBF43926u, "the CRC-32's check value");
    CHECK(kz_profile_whole(profile(1, 0), KZ_PROFILE_SIZE), "a whole profile");
    CHECK(kz_profile_whole(profile(1, 1), KZ_PROFILE_SIZE), "a whole profile whose sum is the CRC-32 itself");
    CHECK(!kz_profile_whole(profile(1, 0), KZ_PROFILE_SIZE - 1), "a byte short");
    CHECK(!kz_profile_whole(profile(1, 0), 0), "empty");
    profile(1, 0); P[0] = 'X';
    CHECK(!kz_profile_whole(P, KZ_PROFILE_SIZE), "another magic");
    profile(1, 0); P[0x63F] ^= 1;
    CHECK(!kz_profile_whole(P, KZ_PROFILE_SIZE), "one bit of the last summed byte");
    memset(P, 0, sizeof P);
    CHECK(!kz_profile_whole(P, KZ_PROFILE_SIZE), "all zeros, as after a power cut");

    /* the names that are a copy's */
    static const char* const ours[] = {"20270102-120000", "20270102-120000-2", "20270102-120000-999999"};
    static const char* const not_ours[] = {"", "mine", "20270102", "20270102-12000", "20270102-1200000", "20270102-120000-",
        "20270102-120000-0", "20270102-120000-02", "20270102-120000-2a", "20270102-120000-1000000", "20270102-120000.tmp",
        "20270102-120000 (2)", "20271302-120000", "20270100-120000", "20270102-240000", "20270102_120000", "x20270102-120000",
        "20270102-120000-2-3", "99999999-999999", "20270102-120000.bak"};
    for (size_t i = 0; i < sizeof ours / sizeof *ours; i++) CHECK(kz_save_is_copy_name(ours[i]), "%s is a copy's name", ours[i]);
    for (size_t i = 0; i < sizeof not_ours / sizeof *not_ours; i++)
        CHECK(!kz_save_is_copy_name(not_ours[i]), "'%s' is not a copy's name", not_ours[i]);
    CHECK(kz_save_is_tmp_name("20270102-120000-2.tmp") && !kz_save_is_tmp_name("mine.tmp") &&
          !kz_save_is_tmp_name("20270102-120000.tmp.tmp"), "the names of a copy being made");

    /* KZ_SAVE_COPIES */
    CHECK(kz_save_keep(NULL) == 20 && kz_save_keep("") == 20 && kz_save_keep("0") == 0 && kz_save_keep("7") == 7 &&
          kz_save_keep("200") == 200 && kz_save_keep("201") == 200 && kz_save_keep("99999999999999999999") == 200 &&
          kz_save_keep("-1") == 20 && kz_save_keep("all") == 20 && kz_save_keep("5 ") == 20, "KZ_SAVE_COPIES's values");

    /* the first copies */
    start(argv[1], "first");
    CHECK(copy(T0, 0) == 0 && !copies_made(), "0 copies: nothing is made");
    CHECK(copy(T0, 20) == 1, "the first copy: %s", made);
    CHECK(strlen(made) > 15 && !strcmp(made + strlen(made) - 15, "20270102-120000"), "its path is given: %s", made);
    CHECK(entries(at("-copies/GAME/20270102-120000", "")) == 3 &&
          holds(at("-copies/GAME/20270102-120000/PARAM.SFO", ""), sfo, sizeof sfo) &&
          holds(at("-copies/GAME/20270102-120000/ICON0.PNG", ""), icon, sizeof icon) &&
          holds(at("-copies/GAME/20270102-120000/PROFILE.SAV", ""), profile(1, 0), KZ_PROFILE_SIZE), "it holds the three files");
    CHECK(entries(at("-copies/GAME", "")) == 1 && entries(at("/GAME", "")) == 3 && entries(root) == 1,
          "no .tmp is left, and nothing is added to savedata");
    CHECK(copy(T0 + 5, 20) == 0 && entries(at("-copies/GAME", "")) == 1, "the same save again: no second copy");
    play(2);
    CHECK(copy(T0 + 5, 20) == 1 && is_there("20270102-120005") && entries(at("-copies/GAME", "")) == 2, "a changed save: a second one");
    play(3);
    CHECK(copy(T0 + 5, 20) == 1 && is_there("20270102-120005-2"), "in the same second: -2");
    play(4);
    CHECK(copy(T0 - 7200, 20) == 1 && is_there("20270102-120005-3"), "the clock set back: still the newest name");
    play(5);
    CHECK(copy(T0 + 9, 20) == 1 && is_there("20270102-120009") && entries(at("-copies/GAME", "")) == 5, "and the clock's own time after that");
    play(6);
    P[0x701] = 9;   /* outside the sum */
    put(at("/GAME/PROFILE.SAV", ""), P, sizeof P);
    CHECK(copy(T0 + 10, 20) == 1, "a change outside the summed bytes counts too");

    /* a damaged save gets no copy, and the copies stay */
    start(argv[1], "damaged");
    CHECK(copy(T0, 1) == 1, "a good copy");
    put(at("/GAME/PROFILE.SAV", ""), profile(2, 0), KZ_PROFILE_SIZE - 1);
    CHECK(copy(T0 + 1, 1) == -1 && strstr(made, "damaged"), "cut short: %s", made);
    profile(2, 0); P[0x200] ^= 4;
    put(at("/GAME/PROFILE.SAV", ""), P, sizeof P);
    CHECK(copy(T0 + 2, 1) == -1, "a wrong sum");
    put(at("/GAME/PROFILE.SAV", ""), "", 0);
    CHECK(copy(T0 + 3, 1) == -1, "empty");
    remove(at("/GAME/PROFILE.SAV", ""));
    CHECK(copy(T0 + 4, 1) == 0, "no PROFILE.SAV: nothing to keep");
    CHECK(kz_save_copy(root, "OTHER", T0, 1, made, sizeof made) == 0 && entries(root) == 1, "no such save: nothing to keep");
    CHECK(entries(at("-copies/GAME", "")) == 1 && entries(at("-copies", "")) == 1 &&
          holds(at("-copies/GAME/20270102-120000/PROFILE.SAV", ""), profile(1, 0), KZ_PROFILE_SIZE), "the good copy is untouched");

    /* the newest copies stay, and so does everything that is not one */
    start(argv[1], "prune");
    CHECK(copy(T0, 3) == 1, "a first copy");
    kz_save_mkdir(at("-copies/GAME/mine", ""));
    put(at("-copies/GAME/mine/PROFILE.SAV", ""), "m", 1);
    put(at("-copies/GAME/note.txt", ""), "n", 1);
    put(at("-copies/GAME/20200101-000000", ""), "f", 1);             /* a file with a copy's name */
    kz_save_mkdir(at("-copies/GAME/20200102-000000", ""));           /* a copy's name, but no profile in it */
    put(at("-copies/GAME/20200102-000000/photo.png", ""), "p", 1);
    kz_save_mkdir(at("-copies/GAME/20200103-000000", ""));           /* a copy's name and a profile, but a folder in it */
    put(at("-copies/GAME/20200103-000000/PROFILE.SAV", ""), "q", 1);
    kz_save_mkdir(at("-copies/GAME/20200103-000000/inside", ""));
    kz_save_mkdir(at("-copies/GAME/20200104-000000 old", ""));       /* a copy the player renamed */
    put(at("-copies/GAME/20200104-000000 old/PROFILE.SAV", ""), "r", 1);
    for (int i = 1; i <= 12; i++) { play(1 + i); CHECK(copy(T0 + (i > 10 ? 10 : i), 3) == 1, "copy %d: %s", i, made); }
    CHECK(is_there("20270102-120010") && is_there("20270102-120010-2") && is_there("20270102-120010-3") &&
          entries(at("-copies/GAME", "")) == 3 + 6, "the newest 3 stay (%d entries)", entries(at("-copies/GAME", "")));
    CHECK(holds(at("-copies/GAME/mine/PROFILE.SAV", ""), "m", 1) && holds(at("-copies/GAME/note.txt", ""), "n", 1) &&
          holds(at("-copies/GAME/20200101-000000", ""), "f", 1) && holds(at("-copies/GAME/20200102-000000/photo.png", ""), "p", 1) &&
          holds(at("-copies/GAME/20200103-000000/PROFILE.SAV", ""), "q", 1) &&
          kz_save_kind(at("-copies/GAME/20200103-000000/inside", "")) == KZ_SAVE_FOLDER &&
          holds(at("-copies/GAME/20200104-000000 old/PROFILE.SAV", ""), "r", 1), "what is not ours is still there");
    play(40);
    CHECK(copy(T0 + 20, 1) == 1 && entries(at("-copies/GAME", "")) == 1 + 6 && is_there("20270102-120020"), "a smaller KZ_SAVE_COPIES");

    /* -10 is newer than -9 */
    start(argv[1], "ten");
    for (int i = 1; i <= 11; i++) { play(i); CHECK(copy(T0, 2) == 1, "copy %d: %s", i, made); }
    CHECK(entries(at("-copies/GAME", "")) == 2 && is_there("20270102-120000-10") && is_there("20270102-120000-11"),
          "-10 and -11 are newer than -9");

    /* what a stopped game left behind */
    start(argv[1], "left");
    kz_save_mkdir(at("-copies", "")); kz_save_mkdir(at("-copies/GAME", ""));
    kz_save_mkdir(at("-copies/GAME/20270101-120000.tmp", ""));
    put(at("-copies/GAME/20270101-120000.tmp/PROFILE.SAV", ""), profile(1, 0), KZ_PROFILE_SIZE);
    kz_save_mkdir(at("-copies/GAME/20270102-115959.tmp", ""));       /* just made: a second running game's, maybe */
    kz_save_mkdir(at("-copies/GAME/20270101-130000.tmp", ""));       /* not as ours are: a folder in it */
    kz_save_mkdir(at("-copies/GAME/20270101-130000.tmp/inside", ""));
    kz_save_mkdir(at("-copies/GAME/mine.tmp", ""));
    folder_time(at("-copies/GAME/20270101-120000.tmp", ""), T0 - 86400);
    folder_time(at("-copies/GAME/20270101-130000.tmp", ""), T0 - 86400);
    folder_time(at("-copies/GAME/mine.tmp", ""), T0 - 86400);
    folder_time(at("-copies/GAME/20270102-115959.tmp", ""), T0 - 1);
    CHECK(copy(T0, 1) == 1 && is_there("20270102-120000"), "a .tmp is no copy, although it holds the same profile: %s", made);
    CHECK(!is_there("20270101-120000.tmp"), "the old .tmp is removed");
    CHECK(is_there("20270102-115959.tmp") && is_there("20270101-130000.tmp/inside") && is_there("mine.tmp"), "the others stay");

    /* no copy can be made: the save folder keeps its bytes */
    start(argv[1], "blocked");
    put(at("-copies", ""), "a file", 6);
    CHECK(copy(T0, 20) == -1 && made[0], "a file where the copies go: %s", made);
    remove(at("-copies", ""));
    kz_save_room = ~(uint64_t)0;
    CHECK(copy(T0, 20) == -1 && strstr(made, "full") && entries(at("-copies/GAME", "")) == 0, "no room on the disk: %s", made);
    kz_save_room = 0;
    {   /* more than KZ_SAVE_BYTES_MAX: stopped, and the .tmp is gone */
        FILE* f = fopen(at("/GAME/BIG.BIN", ""), "wb");
        for (unsigned i = 0; f && i <= KZ_SAVE_BYTES_MAX / sizeof icon; i++) fwrite(icon, 1, sizeof icon, f);
        if (!f || fclose(f) != 0) { perror("BIG.BIN"); return 1; }
    }
    CHECK(copy(T0, 20) == -1 && strstr(made, "too big") && entries(at("-copies/GAME", "")) == 0, "a folder too big: %s", made);
    remove(at("/GAME/BIG.BIN", ""));
#ifndef _WIN32
    {   /* a write that fails in the middle, as on a full disk: no half copy stays */
        struct rlimit was, small;
        getrlimit(RLIMIT_FSIZE, &was);
        small = was;
        small.rlim_cur = 20000;   /* ICON0.PNG does not fit */
        signal(SIGXFSZ, SIG_IGN);
        setrlimit(RLIMIT_FSIZE, &small);
        const int r = copy(T0, 20);
        setrlimit(RLIMIT_FSIZE, &was);
        CHECK(r == -1 && entries(at("-copies/GAME", "")) == 0, "a write error: %s", made);
    }
#endif
    for (int i = 0; i < KZ_SAVE_FILES_MAX; i++) {
        char n[16];
        snprintf(n, sizeof n, "%d", i);
        put(at("/GAME/%s", n), "x", 1);
    }
    CHECK(copy(T0, 20) == -1 && strstr(made, "too many") && entries(at("-copies/GAME", "")) == 0, "too many files: %s", made);
    CHECK(holds(at("/GAME/PARAM.SFO", ""), sfo, sizeof sfo) && holds(at("/GAME/ICON0.PNG", ""), icon, sizeof icon) &&
          holds(at("/GAME/PROFILE.SAV", ""), profile(1, 0), KZ_PROFILE_SIZE) && entries(at("/GAME", "")) == 3 + KZ_SAVE_FILES_MAX,
          "the save is as it was");

    /* only the files of the save folder itself */
    start(argv[1], "nested");
    kz_save_mkdir(at("/GAME/sub", ""));
    put(at("/GAME/sub/x", ""), "x", 1);
#ifndef _WIN32
    CHECK(symlink("PARAM.SFO", at("/GAME/LINK", "")) == 0 && mkfifo(at("/GAME/PIPE", ""), 0600) == 0, "a link and a pipe");
#endif
    CHECK(copy(T0, 20) == 1 && entries(at("-copies/GAME/20270102-120000", "")) == 3, "no folder, link or pipe is copied: %s", made);
#ifndef _WIN32
    /* a copy's name on a link: neither counted nor followed when old copies are removed */
    CHECK(symlink("../../savedata/GAME", at("-copies/GAME/20200101-000000", "")) == 0, "a link among the copies");
    play(2);
    CHECK(copy(T0 + 1, 1) == 1 && entries(at("-copies/GAME", "")) == 2 && holds(at("/GAME/PROFILE.SAV", ""), profile(2, 0), KZ_PROFILE_SIZE),
          "the link and what it points to stay");
    /* a copies' folder that cannot be written (root can write everywhere) */
    play(3);
    chmod(at("-copies/GAME", ""), 0500);
    const int r = copy(T0 + 2, 1);
    chmod(at("-copies/GAME", ""), 0700);
    CHECK(geteuid() == 0 || (r == -1 && is_there("20270102-120001")), "a read-only copies folder: %s", made);
#endif

    /* names that are not one folder's */
    static const char* const bad[] = {"", ".", "..", ".hidden", "../GAME", "a/b", "a\\b", "a..b", "C:"};
    for (size_t i = 0; i < sizeof bad / sizeof *bad; i++)
        CHECK(kz_save_copy(root, bad[i], T0, 20, made, sizeof made) == -1, "'%s' is refused", bad[i]);
    static char deep[KZ_SAVE_PATH + 1];
    memset(deep, 'a', KZ_SAVE_PATH);
    CHECK(kz_save_copy(deep, "GAME", T0, 20, made, sizeof made) == -1, "a path that does not fit");
    CHECK(kz_save_copy(root, "GAME", (time_t)-1000000000000000ll, 20, made, sizeof made) != 1, "a date that has no name");

    if (!fails) puts("save_copies: OK");
    return fails != 0;
}
