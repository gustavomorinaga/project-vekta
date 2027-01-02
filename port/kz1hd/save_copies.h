/*
 * ENHANCEMENT: copies of the last saves (the PS3 game keeps one). The save is
 * written in place (ps3recomp's cellSaveData.c): when the game or the PC stops
 * in the middle, the old save is gone and the new one may be damaged. So the
 * save folder is copied just before an existing save is changed (patch 3055's
 * hook, set in main.cpp):
 *
 *   savedata/<DIR>/                                       the save
 *   savedata-copies/<DIR>/<YYYYMMDD-HHMMSS>[-n]/          one copy, every file of the save
 *   savedata-copies/<DIR>/<YYYYMMDD-HHMMSS>[-n].tmp/      a copy being made or removed
 *
 * savedata-copies is beside savedata, so the game never lists it. Only a save
 * whose PROFILE.SAV passes the game's own checksum is copied, and only when it
 * differs from the newest copy: a damaged save cannot push the good copies out.
 *
 * The save comes first. Nothing here writes to savedata/, no error stops the
 * save, and a save folder that is too big or a disk that is almost full gets no
 * copy. Of the old copies only folders are removed whose whole name is such a
 * stamp and that hold PROFILE.SAV and no folder or link: a renamed copy, and
 * anything else put there, stays for good.
 *
 * KZ_SAVE_COPIES is how many copies are kept (default 20, at most 200; 0: none
 * are made). Header-only, C and C++, for a host test
 * (tools/tests/test_save_copies.c), which also builds for Windows.
 */
#ifndef KZ_SAVE_COPIES_H
#define KZ_SAVE_COPIES_H
#include <errno.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <time.h>
#ifdef _WIN32
#include <windows.h>
#include <direct.h>
#include <io.h>
#else
#include <dirent.h>
#include <fcntl.h>
#include <sys/statvfs.h>
#include <unistd.h>
#endif

#define KZ_SAVE_COPIES_DEFAULT 20
#define KZ_SAVE_COPIES_MAX 200
#define KZ_SAVE_FILES_MAX 64                     /* a Killzone HD save is 3 small files; a folder with much more in */
#define KZ_SAVE_BYTES_MAX (16u * 1024 * 1024)    /* it is not copied, so that the save never waits long */
#define KZ_SAVE_TMP_AGE 60                       /* s: a younger .tmp may be a second running game's */
#define KZ_SAVE_PATH 1400

#define KZ_PROFILE_SIZE 2048      /* PROFILE.SAV */
#define KZ_PROFILE_SUMMED 0x640   /* the bytes its checksum covers (ProfileData::Reset 0x298D98 clears the same) */

/* Free space the disk must have before a copy is made: the save itself must never find it full because of one. */
static uint64_t kz_save_room = 64u * 1024 * 1024;

/* CRC-32 (reflected 0xEDB88320, as zlib's). */
static inline uint32_t kz_save_crc32(const unsigned char* p, size_t n)
{
    uint32_t c = 0xFFFFFFFFu;
    for (size_t i = 0; i < n; i++) {
        c ^= p[i];
        for (int k = 0; k < 8; k++) c = (c >> 1) ^ (0xEDB88320u & (0u - (c & 1u)));
    }
    return c ^ 0xFFFFFFFFu;
}

/* Is this a whole PROFILE.SAV? 2048 bytes, the magic, and the big-endian sum at +0x0C over the first 0x640 bytes with
 * the sum's own word as zero. The sum is the complement of the CRC-32 (checked on four saves of the US edition); the
 * CRC-32 itself is taken too. The version word is not looked at. The European edition has the same code for it
 * (SaveData::Run 0x2BC58 and ProfileData::Reset are in unchanged ranges of re/eu/address_map.tsv), but no save of it was
 * looked at: were it different, it would get no copy, and the log would say so. */
static inline int kz_profile_whole(const unsigned char* p, size_t n)
{
    unsigned char b[KZ_PROFILE_SUMMED];
    if (n != KZ_PROFILE_SIZE || memcmp(p, "KLZ_PP__", 8) != 0) return 0;
    const uint32_t sum = (uint32_t)p[12] << 24 | (uint32_t)p[13] << 16 | (uint32_t)p[14] << 8 | p[15];
    memcpy(b, p, sizeof b);
    memset(b + 12, 0, 4);
    const uint32_t c = kz_save_crc32(b, sizeof b);
    return sum == c || sum == ~c;
}

/* <a><sep><b> in out, with Windows' separators there (as cellSaveData.c). 0 when it does not fit. */
static inline int kz_save_join(char* out, size_t size, const char* a, const char* sep, const char* b)
{
    const size_t la = strlen(a), ls = strlen(sep), lb = strlen(b);
    if (la + ls + lb >= size) return 0;
    memcpy(out, a, la);
    memcpy(out + la, sep, ls);
    memcpy(out + la + ls, b, lb + 1);
#ifdef _WIN32
    for (char* p = out; *p; p++)
        if (*p == '/') *p = '\\';
#endif
    return 1;
}

static inline int kz_save_mkdir(const char* path)
{
#ifdef _WIN32
    return _mkdir(path);
#else
    return mkdir(path, 0755);
#endif
}

enum { KZ_SAVE_NONE, KZ_SAVE_FILE, KZ_SAVE_FOLDER, KZ_SAVE_OTHER };   /* OTHER: a link, a device, or not readable */

static inline int kz_save_kind(const char* path)
{
#ifdef _WIN32
    const DWORD a = GetFileAttributesA(path);
    if (a == INVALID_FILE_ATTRIBUTES) {
        const DWORD e = GetLastError();
        return e == ERROR_FILE_NOT_FOUND || e == ERROR_PATH_NOT_FOUND ? KZ_SAVE_NONE : KZ_SAVE_OTHER;
    }
    if (a & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_DEVICE)) return KZ_SAVE_OTHER;
    return a & FILE_ATTRIBUTE_DIRECTORY ? KZ_SAVE_FOLDER : KZ_SAVE_FILE;
#else
    struct stat st;
    if (lstat(path, &st) != 0) return errno == ENOENT ? KZ_SAVE_NONE : KZ_SAVE_OTHER;
    return S_ISREG(st.st_mode) ? KZ_SAVE_FILE : S_ISDIR(st.st_mode) ? KZ_SAVE_FOLDER : KZ_SAVE_OTHER;
#endif
}

/* Calls fn(ctx, name, path) for every entry of a folder until fn returns non-zero, and returns that; 0 when all were
 * seen, -1 when the folder could not be read to its end. */
typedef int (*kz_save_entry)(void* ctx, const char* name, const char* path);
static inline int kz_save_each(const char* folder, kz_save_entry fn, void* ctx)
{
    char path[KZ_SAVE_PATH];
    int r = 0;
#ifdef _WIN32
    WIN32_FIND_DATAA fd;
    if (!kz_save_join(path, sizeof path, folder, "/", "*")) return -1;
    HANDLE h = FindFirstFileA(path, &fd);
    if (h == INVALID_HANDLE_VALUE) return -1;
    do {
        if (!strcmp(fd.cFileName, ".") || !strcmp(fd.cFileName, "..")) continue;
        r = kz_save_join(path, sizeof path, folder, "/", fd.cFileName) ? fn(ctx, fd.cFileName, path) : -1;
    } while (!r && FindNextFileA(h, &fd));
    if (!r && GetLastError() != ERROR_NO_MORE_FILES) r = -1;
    FindClose(h);
#else
    DIR* d = opendir(folder);
    if (!d) return -1;
    while (!r) {
        errno = 0;
        const struct dirent* e = readdir(d);
        if (!e) { if (errno) r = -1; break; }
        if (!strcmp(e->d_name, ".") || !strcmp(e->d_name, "..")) continue;
        r = kz_save_join(path, sizeof path, folder, "/", e->d_name) ? fn(ctx, e->d_name, path) : -1;
    }
    closedir(d);
#endif
    return r;
}

/* ---- the copies' names ---- */

/* The length of a copy's name (YYYYMMDD-HHMMSS, or that and -2, -3, ...) at the start of s, or 0: a date and a time
 * that exist, so that no other name passes by chance. */
static inline size_t kz_save_stamp(const char* s)
{
    int v[6];
    static const int from[6] = {0, 4, 6, 9, 11, 13}, digits[6] = {4, 2, 2, 2, 2, 2};
    for (int i = 0; i < 15; i++)
        if (i == 8 ? s[i] != '-' : s[i] < '0' || s[i] > '9') return 0;   /* also ends at a short name's 0 */
    for (int i = 0; i < 6; i++) {
        v[i] = 0;
        for (int k = 0; k < digits[i]; k++) v[i] = v[i] * 10 + (s[from[i] + k] - '0');
    }
    if (v[1] < 1 || v[1] > 12 || v[2] < 1 || v[2] > 31 || v[3] > 23 || v[4] > 59 || v[5] > 60) return 0;
    size_t n = 15;
    if (s[n] == '-' && s[n + 1] >= '1' && s[n + 1] <= '9') {
        size_t m = n + 1;
        while (s[m] >= '0' && s[m] <= '9') m++;
        if (m - n <= 7) n = m;
    }
    return n;
}
static inline int kz_save_is_copy_name(const char* s) { const size_t n = kz_save_stamp(s); return n && !s[n]; }
static inline int kz_save_is_tmp_name(const char* s) { const size_t n = kz_save_stamp(s); return n && !strcmp(s + n, ".tmp"); }
static inline long kz_save_number(const char* s) { return s[15] == '-' ? strtol(s + 16, NULL, 10) : 1; }
/* qsort: the newest first */
static inline int kz_save_newer(const void* a, const void* b)
{
    const char *x = (const char*)a, *y = (const char*)b;
    const int c = strncmp(y, x, 15);
    const long m = kz_save_number(x), n = kz_save_number(y);
    return c ? c : (n > m) - (n < m);
}

typedef struct { char (*name)[32]; size_t n, cap; } kz_save_names;

static inline int kz_save_add_name(void* ctx, const char* name, const char* path)
{
    kz_save_names* l = (kz_save_names*)ctx;
    if (!kz_save_is_copy_name(name) && !kz_save_is_tmp_name(name)) return 0;
    if (kz_save_kind(path) != KZ_SAVE_FOLDER) return 0;
    if (l->n == l->cap) {
        const size_t cap = l->cap ? l->cap * 2 : 64;
        void* p = realloc(l->name, cap * sizeof *l->name);
        if (!p) return -1;
        l->name = (char (*)[32])p;
        l->cap = cap;
    }
    snprintf(l->name[l->n++], sizeof *l->name, "%s", name);
    return 0;
}

/* ---- removing ---- */

static inline int kz_save_not_a_file(void* ctx, const char* name, const char* path)
{
    (void)ctx; (void)name;
    return kz_save_kind(path) != KZ_SAVE_FILE;
}
static inline int kz_save_remove_file(void* ctx, const char* name, const char* path)
{
    (void)ctx; (void)name;
    return remove(path) != 0;
}
/* A folder of this header's own: nothing in it but files (each copy is made so). */
static inline int kz_save_only_files(const char* folder) { return kz_save_each(folder, kz_save_not_a_file, NULL) == 0; }

/* Removes a stamp-named .tmp folder. One that holds a folder or a link is somebody else's and stays. */
static inline void kz_save_remove_tmp(const char* folder)
{
    if (kz_save_kind(folder) != KZ_SAVE_FOLDER || !kz_save_only_files(folder)) return;
    if (kz_save_each(folder, kz_save_remove_file, NULL) != 0) return;
#ifdef _WIN32
    _rmdir(folder);
#else
    rmdir(folder);
#endif
}

static inline int kz_save_rename(const char* from, const char* to)
{
    if (kz_save_kind(to) != KZ_SAVE_NONE) return -1;
    if (rename(from, to) == 0) return 0;
#ifdef _WIN32
    for (int i = 0; i < 4; i++) {   /* an antivirus program may hold a new file for a moment */
        Sleep(20);
        if (rename(from, to) == 0) return 0;
    }
#endif
    return -1;
}

static inline int kz_save_is_copy(const char* folder)
{
    char profile[KZ_SAVE_PATH];
    return kz_save_join(profile, sizeof profile, folder, "/", "PROFILE.SAV") &&
           kz_save_kind(profile) == KZ_SAVE_FILE && kz_save_only_files(folder);
}

/* ---- copying ---- */

/* The bytes of a profile (at most KZ_PROFILE_SIZE + 1), or 0 when it cannot be read. */
static inline size_t kz_save_read_profile(const char* folder, unsigned char buf[KZ_PROFILE_SIZE + 1])
{
    char path[KZ_SAVE_PATH];
    if (!kz_save_join(path, sizeof path, folder, "/", "PROFILE.SAV") || kz_save_kind(path) != KZ_SAVE_FILE) return 0;
    FILE* f = fopen(path, "rb");
    if (!f) return 0;
    const size_t n = fread(buf, 1, KZ_PROFILE_SIZE + 1, f);
    const int bad = ferror(f);
    fclose(f);
    return bad ? 0 : n;
}

/* One new file, on the disk when this returns 0: a power cut during the save that follows must not take the copy too. */
static inline int kz_save_copy_file(const char* from, const char* to, uint64_t* left)
{
    unsigned char buf[16384];
    FILE* in = fopen(from, "rb");
    if (!in) return -1;
    FILE* out = fopen(to, "wb");
    if (!out) { fclose(in); return -1; }
    int bad = 0;
    for (size_t n; !bad && (n = fread(buf, 1, sizeof buf, in)) > 0;) {
        if (n > *left || fwrite(buf, 1, n, out) != n) bad = 1;
        else *left -= n;
    }
    if (ferror(in) || fflush(out) != 0) bad = 1;
#ifdef _WIN32
    if (!bad && _commit(_fileno(out)) != 0) bad = 1;
#else
    if (!bad && fsync(fileno(out)) != 0) bad = 1;
#endif
    if (fclose(out) != 0) bad = 1;
    fclose(in);
    return bad ? -1 : 0;
}

typedef struct { const char* to; int files; uint64_t left; } kz_save_job;

static inline int kz_save_copy_entry(void* ctx, const char* name, const char* path)
{
    kz_save_job* j = (kz_save_job*)ctx;
    char to[KZ_SAVE_PATH];
    if (kz_save_kind(path) != KZ_SAVE_FILE) return 0;
    if (++j->files > KZ_SAVE_FILES_MAX) return 1;
    return !kz_save_join(to, sizeof to, j->to, "/", name) || kz_save_copy_file(path, to, &j->left) != 0;
}

/* 0 when the disk is known to have less than kz_save_room free. */
static inline int kz_save_has_room(const char* folder)
{
#ifdef _WIN32
    ULARGE_INTEGER free_bytes;
    return !GetDiskFreeSpaceExA(folder, &free_bytes, NULL, NULL) || free_bytes.QuadPart >= kz_save_room;
#else
    struct statvfs v;
    return statvfs(folder, &v) != 0 || v.f_blocks == 0 || (uint64_t)v.f_bavail * v.f_frsize >= kz_save_room;
#endif
}

/* Copies <save_root>/<dir> when it is worth it and removes the copies older than the newest `keep`. 1: a copy was made,
 * its path is in `made`. 0: nothing to do (no save there, or the newest copy is the same). -1: no copy, the reason is
 * in `made`. Never writes into <save_root>. */
static inline int kz_save_copy(const char* save_root, const char* dir, time_t now, int keep, char* made, size_t size)
{
    unsigned char profile[KZ_PROFILE_SIZE + 1], other[KZ_PROFILE_SIZE + 1];
    char save[KZ_SAVE_PATH], root[KZ_SAVE_PATH], copies[KZ_SAVE_PATH], path[KZ_SAVE_PATH], tmp[KZ_SAVE_PATH];
    char stamp[16], name[48];
    kz_save_names l = {NULL, 0, 0};
    int r = -1;
    const char* why = NULL;

    snprintf(made, size, "%s", "");
    if (keep <= 0) return 0;
    if (!save_root[0] || !dir[0] || dir[0] == '.' || strpbrk(dir, "/\\:") || strstr(dir, "..")) {
        snprintf(made, size, "not a save folder's name");
        return -1;
    }
    if (!kz_save_join(save, sizeof save, save_root, "/", dir) || !kz_save_join(root, sizeof root, save_root, "-", "copies") ||
        !kz_save_join(copies, sizeof copies, root, "/", dir) || !kz_save_join(path, sizeof path, save, "/", "PROFILE.SAV")) {
        snprintf(made, size, "the path is too long");
        return -1;
    }
    if (kz_save_kind(path) == KZ_SAVE_NONE) return 0;
    const size_t got = kz_save_read_profile(save, profile);
    if (!got || !kz_profile_whole(profile, got)) {
        snprintf(made, size, got ? "its PROFILE.SAV is damaged" : "its PROFILE.SAV cannot be read");
        return -1;
    }

    kz_save_mkdir(root);     /* there already, or the next step fails */
    kz_save_mkdir(copies);
    if (kz_save_each(copies, kz_save_add_name, &l) != 0) { why = "the copies' folder cannot be made or read"; goto out; }
    if (l.n) qsort(l.name, l.n, sizeof *l.name, kz_save_newer);

    for (size_t i = 0; i < l.n; i++) {   /* the newest copy: the same save? */
        if (!kz_save_is_copy_name(l.name[i]) || !kz_save_join(path, sizeof path, copies, "/", l.name[i]) ||
            !kz_save_is_copy(path)) continue;
        if (kz_save_read_profile(path, other) == got && !memcmp(other, profile, got)) { r = 0; goto out; }
        break;
    }
    for (size_t i = 0; i < l.n; i++) {   /* what a stopped game left behind */
        struct stat st;
        if (kz_save_is_tmp_name(l.name[i]) && kz_save_join(path, sizeof path, copies, "/", l.name[i]) &&
            stat(path, &st) == 0 && (now - st.st_mtime > KZ_SAVE_TMP_AGE || st.st_mtime - now > KZ_SAVE_TMP_AGE))
            kz_save_remove_tmp(path);
    }
    if (!kz_save_has_room(copies)) { why = "the disk is almost full"; goto out; }

    {   /* the name: now, or right after the newest copy's when the clock is not past it (the same second, a clock set
         * back), so that the names' order is always the order the copies were made in */
        struct tm t;
        long n = 1;
#ifdef _WIN32
        const struct tm* p = localtime(&now);   /* a buffer of each thread there */
        if (p) t = *p;
#else
        const struct tm* p = localtime_r(&now, &t);
#endif
        if (!p || strftime(stamp, sizeof stamp, "%Y%m%d-%H%M%S", &t) != 15 || !kz_save_is_copy_name(stamp)) {
            why = "the PC's date cannot be used";
            goto out;
        }
        if (l.n && strncmp(l.name[0], stamp, 15) >= 0) {
            memcpy(stamp, l.name[0], 15);
            n = kz_save_number(l.name[0]) + 1;
        }
        int ready = 0;
        for (int i = 0; i < 100 && !ready; i++, n++) {   /* past a name a second running game took */
            if (n > 1) snprintf(name, sizeof name, "%s-%ld", stamp, n);
            else snprintf(name, sizeof name, "%s", stamp);
            if (!kz_save_is_copy_name(name) || !kz_save_join(path, sizeof path, copies, "/", name) ||
                !kz_save_join(tmp, sizeof tmp, path, "", ".tmp")) break;
            if (kz_save_kind(path) != KZ_SAVE_NONE) continue;
            if (kz_save_mkdir(tmp) == 0) ready = 1;
            else if (errno != EEXIST) break;
        }
        if (!ready) { why = "a folder for it cannot be made"; goto out; }
    }

    {
        kz_save_job j = {tmp, 0, KZ_SAVE_BYTES_MAX};
        if (kz_save_each(save, kz_save_copy_entry, &j) != 0)
            why = j.files > KZ_SAVE_FILES_MAX ? "the save folder holds too many files"
                                              : "a file cannot be copied, or the save folder is too big";
        else if (kz_save_read_profile(tmp, other) != got || memcmp(other, profile, got) != 0)
            why = "the copy does not read back the same";
        else if (kz_save_rename(tmp, path) != 0)
            why = "the copy cannot be renamed";
        if (why) { kz_save_remove_tmp(tmp); goto out; }
    }
#ifndef _WIN32
    {   /* the new name on the disk too */
        const int d = open(copies, O_RDONLY | O_CLOEXEC);
        if (d >= 0) { (void)fsync(d); close(d); }
    }
#endif
    snprintf(made, size, "%s", path);
    r = 1;

    /* The new copy is the first of `keep`. An old one is renamed to .tmp before its files go, so that a stop in the
     * middle leaves no half copy under a copy's name. */
    for (size_t i = 0, kept = 1; i < l.n; i++) {
        if (!kz_save_is_copy_name(l.name[i]) || !kz_save_join(path, sizeof path, copies, "/", l.name[i]) ||
            !kz_save_is_copy(path) || ++kept <= (size_t)keep) continue;
        if (kz_save_join(tmp, sizeof tmp, path, "", ".tmp") && kz_save_rename(path, tmp) == 0) kz_save_remove_tmp(tmp);
    }
out:
    if (why) snprintf(made, size, "%s", why);
    free(l.name);
    return r;
}

/* KZ_SAVE_COPIES's value: a whole number from 0, more than 200 is 200; not set, empty or anything else: 20. */
static inline int kz_save_keep(const char* v)
{
    if (!v || !*v || strspn(v, "0123456789") != strlen(v)) return KZ_SAVE_COPIES_DEFAULT;
    if (strlen(v) > 6) return KZ_SAVE_COPIES_MAX;
    const int n = atoi(v);
    return n > KZ_SAVE_COPIES_MAX ? KZ_SAVE_COPIES_MAX : n;
}

/* cellSaveData_set_before_write's hook (patch 3055): on the saving thread, before the save's first write. */
static inline void kz_save_copy_hook(const char* root, const char* dir)
{
    char made[KZ_SAVE_PATH];
    const int r = kz_save_copy(root, dir, time(NULL), kz_save_keep(getenv("KZ_SAVE_COPIES")), made, sizeof made);
    if (r > 0) fprintf(stderr, "[kz] save: the save before this one is kept in %s\n", made);
    if (r < 0) fprintf(stderr, "[kz] save: no copy of the save before this one (%s); the game saves as always\n", made);
}
#endif
