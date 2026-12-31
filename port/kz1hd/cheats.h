/*
 * The Cheats page (cheats.cpp, pcoptions.cpp). Header-only, plain C, so a host
 * test can check the rules (tools/tests/test_cheats.c).
 *
 * ENHANCEMENT: the page. Everything is off at every start and nothing is kept
 * in kz1hd_pc.ini. Once a cheat has been on, no trophy is stored until the
 * game is started again (docs/dev/trophies.md). The page's cheats work in the
 * campaign only, never in Botzone or split screen.
 *
 *   Infinite Health    the game's own God mode (debug_god.h)
 *   Infinite Ammo      each clip filled up every tick, so nothing is reloaded
 *   Infinite Grenades  the same for the hand grenades
 *   All Weapons        the hand weapons the player lacks, given once per life
 *   All Levels         every level in the level select
 *
 * and three the game itself has, typed on the pad with L1 held in a menu
 * (func_002700FC flips a byte at KZ_CHEAT_BYTES + id). The page's rows are
 * those bytes, so the two ways always agree:
 *
 *   0  the player's shots do 100 times the damage
 *   1  the same for the player's companions
 *   2  big heads
 *   4  ends the level (no row; seen here so that it blocks the trophies)
 */
#ifndef KZ_CHEATS_H
#define KZ_CHEATS_H
#include <stdint.h>

enum { KZ_CHEAT_HEALTH, KZ_CHEAT_AMMO, KZ_CHEAT_GRENADES, KZ_CHEAT_WEAPONS, KZ_CHEAT_LEVELS, KZ_CHEAT_COUNT };

#define KZ_CHEAT_BYTES 0x01318968u
#define KZ_CHEAT_BYTE_MASK 0x17u   /* 0, 1, 2 and 4; 3 (movies) and 5 (a HUD line) change nothing in play */

/* One function of a weapon the player carries (WeaponFunctionInstance and its resource). */
struct kz_ammo {
    int type;        /* resource +0x14 */
    int unlimited;   /* resource +0x3C: never spends */
    int shared;      /* resource +0x6C: uses the first function's counters */
    int clip_size;   /* resource +0x54 */
    int reloading;   /* +0xE0, bit 0 */
    int clip;        /* *(+0xEC) */
};
#define KZ_WEAPON_HAND_GRENADE 0xD

/* The clip to write, or -1 to leave it: a reload in progress has moved the
 * clip into the reserve and must end by itself. */
static inline int kz_cheat_clip(const struct kz_ammo* a, unsigned on)
{
    const int cheat = a->type == KZ_WEAPON_HAND_GRENADE ? KZ_CHEAT_GRENADES : KZ_CHEAT_AMMO;
    if (!(on >> cheat & 1u) || a->unlimited || a->shared || a->reloading) return -1;
    return a->clip_size > 0 && a->clip < a->clip_size ? a->clip_size : -1;
}

/* The profile keeps four weapons (+0x444, then their ammo at +0x454), but the
 * game's level-end save (func_002956E0) writes one entry per weapon carried:
 * a fifth would land on the first one's ammo. The count the save may see. */
#define KZ_SAVED_WEAPONS 4
static inline int kz_saved_weapons(int carried) { return carried > KZ_SAVED_WEAPONS ? KZ_SAVED_WEAPONS : carried; }

/* What the profile keeps of a level won with a cheat. At each level's end the
 * game adds up the profile for the trophies of the whole campaign: the three
 * for its difficulty need 36 levels won (a count each, from +0x2DC) and count
 * the best difficulty of each (0 to 2, from +0x21C, only ever raised); one per
 * character needs a byte set for each of its levels. A session with a cheat
 * would leave its levels in there for a later one to be paid for. So:
 *
 *   the best difficulty stays as it was, and is -1 for a level not won before:
 *   the level is won and opens the next one, but none of the three counts it,
 *   until it is won without cheats, which raises -1 as the game always does;
 *   the characters' bytes stay as they were. */
#define KZ_PROFILE_LEVELS     48
#define KZ_PROFILE_DIFFICULTY 0x21Cu
#define KZ_PROFILE_WON        0x2DCu
static inline int kz_cheat_difficulty(int won_before, int won_now, int best_before)
{
    return won_before <= 0 && won_now > 0 ? -1 : best_before;
}
static const struct { uint32_t at, n; } kz_profile_characters[4] = { { 0x3B4, 0x24 }, { 0x3DC, 0x1C }, { 0x3FC, 0x15 }, { 0x418, 0x19 } };

/* 1 when the game says a level is open that no win opened: the two profile
 * names that open levels (func_00298578). `level` counts from 1, `won` is the
 * count of the level before it. */
static inline int kz_opened_by_name(int open, int level, int won) { return open && level > 1 && won <= 0; }

/* The bytes at KZ_CHEAT_BYTES as a mask, only those that change the play. */
static inline unsigned kz_cheat_bytes(const uint8_t* b)
{
    unsigned m = 0;
    for (int i = 0; i < 5; i++) if (b[i]) m |= 1u << i;
    return m & KZ_CHEAT_BYTE_MASK;
}

/* All Weapons through the script (debug_give.h has the call): the ones the
 * player lacks, once per life (`gen`). A name whose weapon the level has not
 * loaded gives nothing. The artillery designator is left out: scripts give it
 * and look for it. */
#define KZ_CHEAT_WEAPONS_LUA \
    "if PLAYER and KZCHW ~= %u then KZCHW = %u" \
    " local t = { 'Pistol', 'M82', 'SMG', 'ShotGun', 'ChainGun', 'SquadCannon', 'MissileLauncher', 'H_Pistol'," \
    " 'H_BattlePistol', 'H_LAR', 'H_LMG', 'H_SniperRifle', 'H_GrenadeLauncher', 'H_MRL' }" \
    " for i = 1, 14 do if not PLAYER:HasWeapon(t[i]) then PLAYER:AddWeapon(t[i], 999, 999) end end end"

#ifdef __cplusplus
extern "C" {
#endif
struct ppu_context;
void kz_cheats_register(void);          /* once at boot, before the game runs */
void kz_cheats_frame(void);             /* once a frame on the main loop */
int kz_cheat_get(int cheat);
void kz_cheat_set(int cheat, int on);
int kz_cheats_campaign(void);           /* 1 in a campaign level or the frontend, 0 in Botzone, split screen, online */
void kz_cheats_tick(unsigned index, uint32_t actor);   /* each local player's tick, before the game's */
unsigned kz_cheats_weapons_gen(void);   /* the life All Weapons is due for; 0: none */
#ifdef __cplusplus
}
#endif
#endif
