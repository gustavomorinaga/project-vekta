/* save_damaged.h: the game's "retry loading?" question about a damaged save is answered YES for KZ_SAVE_RETRY_MS, then
 * the save folder is renamed, with every file in it unchanged; a later load starts its own wait; a name that is not one
 * folder's, or a rename that fails, changes nothing. */
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include "save_damaged.h"

static int fails;
#define CHECK(c, ...) do { if (!(c)) { fprintf(stderr, "FAIL: " __VA_ARGS__); fputc('\n', stderr); fails++; } } while (0)

static int holds(const char* dir, const char* name, const char* text)
{
    char p[1400], b[64] = "";
    snprintf(p, sizeof p, "%s/%s", dir, name);
    FILE* f = fopen(p, "rb");
    if (!f) return 0;
    const size_t n = fread(b, 1, sizeof b - 1, f);
    fclose(f);
    return n == strlen(text) && !memcmp(b, text, n);
}

int main(int argc, char** argv)
{
    if (argc < 2) return 2;
    const char* root = argv[1];   /* holds SAVE/PROFILE.SAV ("damaged") and SAVE/PARAM.SFO ("sfo") */
    char save[1200], to[1200], again[1200], tiny[8];
    struct stat st;
    snprintf(save, sizeof save, "%s/SAVE", root);

    kz_save_retry r = {0};
    const uint64_t t = 5000000;
    int early = 0;
    for (uint64_t ms = 0; ms < KZ_SAVE_RETRY_MS; ms += 90) early += kz_save_retry_over(&r, t + ms, KZ_SAVE_RETRY_MS);
    CHECK(!early, "the load is tried again until the wait is over");
    CHECK(kz_save_retry_over(&r, t + KZ_SAVE_RETRY_MS, KZ_SAVE_RETRY_MS), "the wait ends after %d ms", KZ_SAVE_RETRY_MS);
    CHECK(!kz_save_retry_over(&r, t + 600000, KZ_SAVE_RETRY_MS), "a question ten minutes later starts a wait of its own");
    kz_save_retry zero = {0};
    CHECK(!kz_save_retry_over(&zero, t, KZ_SAVE_RETRY_MS), "the first question never ends the wait, whatever the clock says");

    CHECK(!kz_save_retry_over(&zero, t + KZ_SAVE_RETRY_MS, KZ_SAVE_UNREAD_MS), "a file that cannot be read gets longer");

    const time_t now = 1767100000;
    CHECK(kz_save_move_aside(root, "", now, to, sizeof to) < 0, "an empty name is refused");
    CHECK(kz_save_move_aside(root, "..", now, to, sizeof to) < 0, ".. is refused");
    CHECK(kz_save_move_aside(root, "../SAVE", now, to, sizeof to) < 0, "a path is refused");
    CHECK(kz_save_move_aside(root, "SAVE", now, tiny, sizeof tiny) < 0, "a path that does not fit is refused");
    CHECK(kz_save_move_aside(root, "NONE", now, to, sizeof to) < 0, "a folder that is not there fails");
    CHECK(holds(save, "PROFILE.SAV", "damaged"), "none of those touched the save");

    CHECK(kz_save_move_aside(root, "SAVE", now, to, sizeof to) == 0, "the folder is renamed");
    CHECK(strstr(to, "/SAVE.damaged-20") && strlen(strstr(to, "/SAVE")) == strlen("/SAVE.damaged-YYYYMMDD-HHMMSS"),
          "its new name says when: %s", to);
    CHECK(stat(save, &st) != 0, "the game finds no save");
    CHECK(holds(to, "PROFILE.SAV", "damaged") && holds(to, "PARAM.SFO", "sfo"), "every file is kept as it was");
    CHECK(kz_save_move_aside(root, "SAVE", now, again, sizeof again) < 0 && holds(to, "PROFILE.SAV", "damaged"),
          "a second call has nothing to move and leaves the kept folder alone");
    if (!fails) puts("save_damaged: OK");
    return fails != 0;
}
