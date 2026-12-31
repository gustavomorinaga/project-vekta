/*
 * A damaged PROFILE.SAV (or a save folder without it). The game checks the
 * loaded profile and, when it is bad, asks "The save data is corrupt. Do you
 * wish to retry loading the save data?" (SaveData::Run 0x2BC58, dialog type
 * 0x90, the one yes/no question in the EBOOT). The port has no system dialogs
 * and answers YES, so the game asked again about 11 times a second for ever, on
 * a black screen (2026-12-30, v0.9.0). Answered NO, the game makes a
 * new profile and saves it over the damaged file.
 *
 * So the port goes on answering YES, in case the file was only busy, and after
 * KZ_SAVE_RETRY_MS of it (KZ_SAVE_UNREAD_MS when the file cannot be read at all:
 * the game cannot tell that from a damaged one) renames the save folder to
 * <folder>.damaged-YYYYMMDD-HHMMSS. The game's next try finds no save and
 * starts as on a first run. Nothing is deleted or written over; when the rename
 * fails, the game keeps trying and the folder stays as it is. Header-only,
 * plain C, for a host test (tools/tests/test_save_damaged.c).
 */
#ifndef KZ_SAVE_DAMAGED_H
#define KZ_SAVE_DAMAGED_H
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <time.h>

#define KZ_SAVE_RETRY_MS 3000   /* how long the same load is tried again first */
#define KZ_SAVE_UNREAD_MS 15000  /* the same when the file could not be read: locked, or offline in a cloud folder */
#define KZ_SAVE_GAP_MS   5000   /* questions further apart than this belong to different loads */

#define KZ_SAVE_ACCESS_ERROR 0x8002B402u   /* CELL_SAVEDATA_ERROR_ACCESS_ERROR: the file could not be read */

typedef struct { uint64_t first, last; int asked; } kz_save_retry;

/* One "retry?" question at now_ms (a steady clock). 1 when the questions have gone on for wait_ms. */
static inline int kz_save_retry_over(kz_save_retry* r, uint64_t now_ms, uint64_t wait_ms)
{
    if (!r->asked || now_ms - r->last > KZ_SAVE_GAP_MS) r->first = now_ms;
    r->asked = 1;
    r->last = now_ms;
    return now_ms - r->first >= wait_ms;
}

/* Renames <root>/<name> to <root>/<name>.damaged-<now, local time>. The new path goes to `to`.
 * 0 when done; -1 when `name` is not one folder's name or the rename failed: nothing changed. */
static inline int kz_save_move_aside(const char* root, const char* name, time_t now, char* to, size_t size)
{
    char from[1200], stamp[32];
    const struct tm* t = localtime(&now);
    if (!name[0] || name[0] == '.' || strpbrk(name, "/\\:") || !t) return -1;
    strftime(stamp, sizeof stamp, "%Y%m%d-%H%M%S", t);
    const int n = snprintf(from, sizeof from, "%s/%s", root, name);
    const int m = snprintf(to, size, "%s/%s.damaged-%s", root, name, stamp);
    if (n < 0 || (size_t)n >= sizeof from || m < 0 || (size_t)m >= size) return -1;
    return rename(from, to) == 0 ? 0 : -1;
}

#endif
