/* The Cheats page's rules (port/kz1hd/cheats.h): which clips are filled, and by which cheat; how many weapons the
 * level-end save may see (the profile has room for four, and the game writes as many as are carried); which of the
 * game's own cheats count as one. */
#include <stdio.h>
#include <string.h>
#include "cheats.h"

static int fails;
#define EXPECT(c, what) do { if (!(c)) { fprintf(stderr, "FAIL: %s\n", what); fails++; } else printf("ok   %s\n", what); } while (0)

int main(void)
{
    const unsigned ammo = 1u << KZ_CHEAT_AMMO, gren = 1u << KZ_CHEAT_GRENADES;
    const struct kz_ammo rifle = { 1, 0, 0, 32, 0, 7 }, grenade = { KZ_WEAPON_HAND_GRENADE, 0, 0, 5, 0, 1 };
    struct kz_ammo a;
    EXPECT(kz_cheat_clip(&rifle, 0) == -1 && kz_cheat_clip(&grenade, 0) == -1, "all off: nothing is written");
    EXPECT(kz_cheat_clip(&rifle, ammo) == 32, "infinite ammo fills the clip");
    EXPECT(kz_cheat_clip(&rifle, gren) == -1, "infinite grenades leaves the guns alone");
    EXPECT(kz_cheat_clip(&grenade, gren) == 5 && kz_cheat_clip(&grenade, ammo) == -1, "grenades have their own cheat");
    a = rifle; a.clip = 32; EXPECT(kz_cheat_clip(&a, ammo) == -1, "a full clip is left alone");
    a = rifle; a.clip = 40; EXPECT(kz_cheat_clip(&a, ammo) == -1, "never lowered");
    a = rifle; a.reloading = 1; EXPECT(kz_cheat_clip(&a, ammo) == -1, "not during a reload");
    a = rifle; a.shared = 1; EXPECT(kz_cheat_clip(&a, ammo) == -1, "not twice where two functions share a clip");
    a = rifle; a.unlimited = 1; EXPECT(kz_cheat_clip(&a, ammo) == -1, "not where the game never spends");
    a = rifle; a.clip_size = 0; EXPECT(kz_cheat_clip(&a, ammo) == -1, "no clip, nothing to fill");

    EXPECT(kz_saved_weapons(0) == 0 && kz_saved_weapons(3) == 3 && kz_saved_weapons(4) == 4, "up to four weapons: the game's save as it is");
    EXPECT(kz_saved_weapons(5) == 4 && kz_saved_weapons(15) == 4, "more than four: four, the profile's room");

    EXPECT(kz_cheat_difficulty(0, 1, 0) == -1, "a level first won with a cheat counts for no difficulty");
    EXPECT(kz_cheat_difficulty(1, 2, 0) == 0, "won before without one: that win stays, the cheat's does not raise it");
    EXPECT(kz_cheat_difficulty(1, 2, -1) == -1, "won with a cheat twice: still none");
    EXPECT(kz_cheat_difficulty(0, 0, 0) == 0, "a level not won is left alone");
    int flags = 0;
    for (int i = 0; i < 4; i++) flags += kz_profile_characters[i].n > 0 && kz_profile_characters[i].n <= 0x24 &&
        (i == 3 || kz_profile_characters[i].at + kz_profile_characters[i].n <= kz_profile_characters[i + 1].at);
    EXPECT(flags == 4, "the characters' bytes: four spans, apart, each within the copy");
    EXPECT(KZ_PROFILE_DIFFICULTY + 4 * KZ_PROFILE_LEVELS == KZ_PROFILE_WON, "the two level tables lie side by side");
    EXPECT(kz_opened_by_name(1, 5, 0) && !kz_opened_by_name(1, 5, 1), "open with no win before it: the profile's name");
    EXPECT(!kz_opened_by_name(1, 1, 0) && !kz_opened_by_name(0, 5, 0), "the first level is always open");

    uint8_t b[5] = { 0 };
    EXPECT(kz_cheat_bytes(b) == 0, "none of the game's cheats on");
    b[3] = 1; EXPECT(kz_cheat_bytes(b) == 0, "the movies' cheat does not count");
    b[0] = 1; b[4] = 1; EXPECT(kz_cheat_bytes(b) == 0x11, "stronger shots and the level's end count");

    char lua[1024];
    const int n = snprintf(lua, sizeof lua, KZ_CHEAT_WEAPONS_LUA, 7u, 7u);
    EXPECT(n > 0 && n < (int)sizeof lua && strstr(lua, "KZCHW ~= 7") && strstr(lua, "KZCHW = 7 "), "the weapons' script, once per life");
    int names = 0;
    for (const char* p = strchr(lua, '{'), *e = strchr(lua, '}'); p < e; p++) names += *p == ',';
    EXPECT(names + 1 == 14 && strstr(lua, "1, 14 do"), "the loop covers the whole list");
    if (fails) return 1;
    puts("test_cheats: ok");
    return 0;
}
