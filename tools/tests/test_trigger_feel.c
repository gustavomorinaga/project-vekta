/* port/kz1hd/trigger_feel.h: which feel belongs to which weapon (the numbers are the ones the game ships with), and
 * the walk from the player's controller to it over a made-up guest image, with every pointer on the way broken once.
 * No game data. */
#include <stdio.h>
#include <stdlib.h>
#include "trigger_feel.h"

static int fails;
static void expect(const char* what, PadFeel f, int kind, int from, int to, int force, int rate, int counts)
{
    if (f.kind == kind && f.from == from && f.to == to && f.force == force && f.rate == rate && f.counts == counts) {
        printf("ok   %s\n", what);
        return;
    }
    fails++;
    fprintf(stderr, "FAIL %s: kind %d, %d to %d, force %d, rate %d, counts %d\n", what, f.kind, f.from, f.to, f.force, f.rate, f.counts);
}
#define LOOSE  PAD_FEEL_LOOSE, 0, 0, 0, 0, 0
#define THROWN PAD_FEEL_PEDAL, 1, 0, 4, 0, 0
#define ROCKET PAD_FEEL_SHOT, 3, 7, 8, 0, 1
#define M82    PAD_FEEL_BUZZ, 2, 0, 5, 6, 1
#define PISTOL PAD_FEEL_SHOT, 3, 5, 5, 0, 1

/* ---- the made-up image: 64 KB at BASE, and the game system's pointer ---- */
#define BASE 0x20000000u
static uint32_t s_words[0x4000], s_game;
static int s_stray;
static uint32_t rd(uint32_t ea)
{
    if (ea == 0x828734u) return s_game;
    if (ea < BASE || ea >= BASE + sizeof s_words || (ea & 3)) { s_stray++; return 0xFFFFFFFFu; }
    return s_words[(ea - BASE) / 4];
}
static void wr(uint32_t ea, uint32_t v) { s_words[(ea - BASE) / 4] = v; }
static void wrf(uint32_t ea, float f) { uint32_t v; memcpy(&v, &f, 4); wr(ea, v); }

enum {
    PAD1 = BASE + 0x100, PAD2 = BASE + 0x200, FP = BASE + 0x400, GAME = BASE + 0x800, MATCH = BASE + 0xC00,
    RECORDS = BASE + 0x1000, PROFILE = BASE + 0x1800, CELL = BASE + 0x1900, SETTINGS = BASE + 0x1A00,
    PROFILE2 = BASE + 0x1C00, CELL2 = BASE + 0x1D00, SETTINGS2 = BASE + 0x1E00, BODY = BASE + 0x2000,
    LIST = BASE + 0x2800, WEAPONS = BASE + 0x3000 /* 0x1000 each */
};
#define WEAPON(i)  (WEAPONS + 0x1000u * (uint32_t)(i))
#define FUNC(i, k) (WEAPON(i) + 0x100u + 0x200u * (uint32_t)(k))
#define RES(i, k)  (WEAPON(i) + 0x800u + 0x200u * (uint32_t)(k))
static void function(int i, int k, int primary, int type, int ammo, int pellets, int single, int projectile, float rate, int rounds)
{
    wr(WEAPON(i) + 0x10, (uint32_t)k + 1); wr(WEAPON(i) + 0x18, WEAPON(i) + 0x40); wr(WEAPON(i) + 0x40 + 4 * (uint32_t)k, FUNC(i, k));
    wr(FUNC(i, k) + 0x08, RES(i, k)); wr(FUNC(i, k) + 0xEC, FUNC(i, k) + 0x180); wr(FUNC(i, k) + 0x180, (uint32_t)rounds);
    wr(RES(i, k) + 0x14, (uint32_t)type); wr(RES(i, k) + 0x18, primary ? 0x01000000u : 0); wr(RES(i, k) + 0x40, (uint32_t)ammo);
    wr(RES(i, k) + 0x5C, (uint32_t)pellets); wr(RES(i, k) + 0x64, single ? 0x01010000u : 0x01000000u); wrf(RES(i, k) + 0x68, rate);
    wr(RES(i, k) + 0x1A0, projectile ? BASE + 0x3F00 : 0);
}
/* one player with a hand grenade, the M82 (in hand) and the pistol; fire on R1, second fire on L1, throw on R2 */
static void image(void)
{
    memset(s_words, 0, sizeof s_words);
    s_game = GAME;
    wr(PAD1 + 0x18, FP); wr(PAD1 + 0x1C, 0); wr(FP + 0x31C, BODY);
    wr(PAD2 + 0x18, FP); wr(PAD2 + 0x1C, 1);
    wr(GAME + 0x78, MATCH); wr(MATCH + 0x218, 2); wr(MATCH + 0x220, RECORDS);
    wr(RECORDS + 0x80, PROFILE); wr(PROFILE + 0x10, CELL); wr(CELL, SETTINGS);
    wr(RECORDS + 0x1E0 + 0x80, PROFILE2); wr(PROFILE2 + 0x10, CELL2); wr(CELL2, SETTINGS2);
    wr(SETTINGS + 0x10C, 9); wr(SETTINGS + 0x110, 8); wr(SETTINGS + 0x11C, 0xB);
    wr(SETTINGS2 + 0x10C, 0xA); wr(SETTINGS2 + 0x110, 9); wr(SETTINGS2 + 0x11C, 8);
    wr(BODY + 0x68, 0x01000000u); wr(BODY + 0x194, 3); wr(BODY + 0x19C, LIST); wr(BODY + 0x1AC, 1);
    for (int i = 0; i < 3; i++) wr(LIST + 4 * (uint32_t)i, WEAPON(i));
    function(0, 0, 1, 13, 3, 1, 0, 1, 1.0f, 5);
    function(1, 0, 1, 2, 1, 1, 0, 0, 6.5f, 30);
    function(1, 1, 0, 3, 3, 1, 0, 1, 10.0f, 1);
    function(2, 0, 1, 4, 1, 1, 1, 0, 2.0f, 7);
}
static PadFeel s_out[2];
static uint32_t s_hand;
static void walk(uint32_t pad) { memset(s_out, 0xCC, sizeof s_out); trigger_feels(rd, pad, s_out, &s_hand); }
/* fire on L2, throw on R2, and one word of the image changed: L2 is loose, R2 too or still the grenade, and nothing
 * outside the image is read */
static void broken(const char* what, uint32_t ea, uint32_t v, int grenade)
{
    char t[200];
    image(); wr(SETTINGS + 0x10C, 0xA); wr(ea, v);
    s_stray = 0;
    walk(PAD1);
    snprintf(t, sizeof t, "%s: L2", what); expect(t, s_out[0], LOOSE);
    snprintf(t, sizeof t, "%s: R2", what);
    if (grenade) expect(t, s_out[1], THROWN); else expect(t, s_out[1], LOOSE);
    if (s_stray) { fails++; fprintf(stderr, "FAIL %s: %d words read outside the image\n", what, s_stray); }
}

int main(void)
{
    /* type, ammo, pellets, single, projectile, rounds, rate */
#define W(...) trigger_feel(&(struct trigger_weapon){ __VA_ARGS__ })
    expect("an empty clip is loose", W(2, 1, 1, 0, 0, 0, 6.5f), LOOSE);
    expect("the knife", W(1, 7, 0, 1, 0, 1, 10.0f), PAD_FEEL_SHOT, 3, 5, 3, 0, 1);
    expect("the hand grenade", W(13, 3, 1, 0, 1, 5, 1.0f), THROWN);
    expect("no hand grenade left", W(13, 3, 1, 0, 1, 0, 1.0f), LOOSE);
    expect("the M82's grenade launcher", W(3, 3, 1, 0, 1, 1, 10.0f), ROCKET);
    expect("the missile launcher", W(12, 5, 1, 0, 1, 1, 6.0f), ROCKET);
    expect("the M82, 6.5 a second", W(2, 1, 1, 0, 0, 30, 6.5f), M82);
    expect("the light machine gun, 12 a second", W(18, 1, 1, 0, 0, 100, 12.0f), PAD_FEEL_BUZZ, 2, 0, 4, 12, 1);
    expect("the chain gun, 18 a second", W(9, 1, 1, 0, 0, 800, 18.0f), PAD_FEEL_BUZZ, 2, 0, 4, 18, 1);
    expect("automatic, 1 a second: shakes 4", W(7, 1, 1, 0, 0, 9, 1.0f), PAD_FEEL_BUZZ, 2, 0, 5, 4, 1);
    expect("automatic, 90 a second: shakes 30", W(7, 1, 1, 0, 0, 9, 90.0f), PAD_FEEL_BUZZ, 2, 0, 4, 30, 1);
    expect("automatic, no rate: shakes 10", W(7, 1, 1, 0, 0, 9, 0.0f), PAD_FEEL_BUZZ, 2, 0, 5, 10, 1);
    expect("the shotgun", W(8, 1, 8, 1, 0, 8, 1.66f), PAD_FEEL_SHOT, 3, 6, 8, 0, 1);
    expect("the sniper rifle", W(21, 1, 1, 1, 0, 6, 1.0f), PAD_FEEL_SHOT, 4, 6, 7, 0, 1);
    expect("the Helghast pistol's burst", W(16, 1, 1, 1, 0, 18, 1.5f), PAD_FEEL_SHOT, 4, 6, 7, 0, 1);
    expect("the pistol", W(4, 1, 1, 1, 0, 7, 2.0f), PISTOL);

    image(); walk(PAD1);
    expect("the game's own buttons: L2 is loose", s_out[0], LOOSE);
    expect("the game's own buttons: R2 throws", s_out[1], THROWN);
    wr(FUNC(0, 0) + 0x180, 0); walk(PAD1);
    expect("... and without a grenade it is loose", s_out[1], LOOSE);
    image(); wr(SETTINGS + 0x10C, 0xB); wr(SETTINGS + 0x110, 0xA); wr(SETTINGS + 0x11C, 9); walk(PAD1);
    expect("fire on R2: the M82", s_out[1], M82);
    expect("second fire on L2: its launcher", s_out[0], ROCKET);
    wr(FUNC(1, 1) + 0x180, 0); walk(PAD1);
    expect("the launcher fired: L2 is loose", s_out[0], LOOSE);
    expect("... and R2 still the M82", s_out[1], M82);
    wr(FUNC(1, 1) + 0xEC, FUNC(1, 0) + 0x180); walk(PAD1);
    expect("a second fire that shares the first one's clip", s_out[0], ROCKET);
    wr(BODY + 0x1AC, 2); walk(PAD1);
    expect("the pistol taken in hand", s_out[1], PISTOL);
    expect("... which has no second fire", s_out[0], LOOSE);
    wr(BODY + 0x1AC, 0); walk(PAD1);
    expect("the grenade taken in hand", s_out[1], THROWN);
    walk(PAD2);
    expect("player 2, fire on L2 in their own profile", s_out[0], THROWN);
    expect("... and nothing on R2", s_out[1], LOOSE);

    image(); wr(SETTINGS + 0x10C, 0xA); walk(PAD1);
    expect("fire on L2, before anything is broken", s_out[0], M82);
    broken("no first person", PAD1 + 0x18, 0, 0);
    broken("a player index out of range", PAD1 + 0x1C, 0xFFFFFFFFu, 0);
    broken("no body", FP + 0x31C, 0, 0);
    broken("a dead body", BODY + 0x68, 0x00010101u, 0);
    broken("on a ladder or a mounted gun", BODY + 0x45C, BASE + 0x3F00, 0);
    broken("no match", GAME + 0x78, 0, 0);
    broken("a match without records", MATCH + 0x218, 0, 0);
    broken("a match with too many records", MATCH + 0x218, 17, 0);
    broken("no profile", RECORDS + 0x80, 0, 0);
    broken("a profile pointer that is odd", RECORDS + 0x80, PROFILE + 1, 0);
    broken("a profile pointer behind the memory", RECORDS + 0x80, 0xE0000000u, 0);
    broken("no settings", CELL, 0, 0);
    broken("too many weapons", BODY + 0x194, 99, 0);
    broken("no weapon list", BODY + 0x19C, 0, 0);
    broken("nothing in hand", BODY + 0x1AC, 0xFFFFFFFFu, 1);
    broken("the weapon in hand is no pointer", LIST + 4, 3, 1);
    broken("... has too many functions", WEAPON(1) + 0x10, 9, 1);
    broken("... has no function list", WEAPON(1) + 0x18, 0, 1);
    broken("... has no resource", FUNC(1, 0) + 0x08, 0, 1);
    broken("... has no clip", FUNC(1, 0) + 0xEC, 0, 1);
    image(); s_game = 0; walk(PAD1);
    expect("no game system yet", s_out[1], LOOSE);
    if (fails) return 1;
    puts("test_trigger_feel: ok");
    return 0;
}
