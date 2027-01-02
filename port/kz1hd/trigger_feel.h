/*
 * ENHANCEMENT: Adaptive Triggers (adaptive_triggers in kz1hd_pc.ini, off by default): what the weapon in hand feels
 * like in the L2 and R2 of a DualSense. The PS3 game has nothing like it; its weapons' own numbers choose the feel.
 *
 * After Simon3Sarkis' port/src/triggers.cpp (https://github.com/Simon3Sarkis/killzone-hd-pc-recomp), used here
 * with his permission (issue 16 there): which feel belongs to which weapon and every number
 * of the feels are his, and so is the walk below. Changed here: the rounds are read where the game's own code reads
 * them, a thrown grenade is known by its weapon type (the hand grenade's ammunition type is 3 like a launched one's;
 * 5, which his code asks for, is the missile launchers'), and a ladder or a mounted gun is loose.
 *
 * What is read, from the US EBOOT (the first actor fields are also read in pcoptions.cpp, in both editions):
 *   controller   +0x18 first person, +0x1C the player's index; first person +0x31C body
 *   body         +0x68 alive, +0x194 weapons, +0x19C their list, +0x1AC the one in hand, +0x45C what it is using (a
 *                ladder, a mounted gun: the weapon in hand does not fire then)
 *   weapon       +0x10 functions, +0x18 their list: the first two are what the player's two fire buttons do
 *   function     +0x08 resource, +0xEC -> rounds in the clip (func_002DE680; a second function that shares the first
 *                one's ammunition points at the same count, func_002DEC88)
 *   resource     +0x14 weapon type (13 the hand grenade), +0x18 primary or secondary fire (func_002000B8), +0x40
 *                ammunition type (7 a knife), +0x5C bullets a shot, +0x65 one shot a press, +0x68 shots a second,
 *                +0x1A0 projectile
 *   *0x828734    the game system, +0x78 the match, +0x218 and +0x220 the players' records (0x1E0 bytes), +0x80 of
 *                the record with the player's index the profile, **(profile +0x10) its settings: +0x10C the button of
 *                PrimaryFire, +0x110 SecondaryFire, +0x11C ThrowGrenade; 0xA is L2, 0xB is R2
 * As shipped the game fires with R1 and throws with R2, so only the grenade is felt until the player puts Fire on R2
 * on the game's own Controls page.
 * The European edition has the same layouts: the functions that read them (0x297730, 0x2000B8, 0x2DE680) are the same
 * code there (re/eu/address_map.tsv).
 *
 * Plain C, every guest word through a function: tools/tests/test_trigger_feel.c runs it on a made-up image.
 */
#ifndef KZ_TRIGGER_FEEL_H
#define KZ_TRIGGER_FEEL_H

#include <stdint.h>
#include <string.h>
#include "pad_triggers.h"   /* PadFeel (ps3recomp patch 4030) */

/* One way of firing, as the game's resource and its clip have it */
struct trigger_weapon {
    int type, ammo, pellets, single, projectile, rounds;
    float rate;   /* shots a second */
};

static inline PadFeel trigger_feel(const struct trigger_weapon* w)
{
    const PadFeel loose  = { PAD_FEEL_LOOSE, 0, 0, 0, 0, 0 };
    const PadFeel thrown = { PAD_FEEL_PEDAL, 1, 0, 4, 0, 0 };
    const PadFeel blow   = { PAD_FEEL_SHOT, 3, 5, 3, 0, 1 };
    const PadFeel rocket = { PAD_FEEL_SHOT, 3, 7, 8, 0, 1 };   /* and a launched grenade */
    const PadFeel shells = { PAD_FEEL_SHOT, 3, 6, 8, 0, 1 };   /* a shotgun */
    const PadFeel slow   = { PAD_FEEL_SHOT, 4, 6, 7, 0, 1 };   /* a sniper rifle, a burst */
    const PadFeel quick  = { PAD_FEEL_SHOT, 3, 5, 5, 0, 1 };   /* a pistol */
    if (w->rounds <= 0) return loose;
    if (w->type == 13) return thrown;
    if (w->ammo == 7) return blow;
    if (w->projectile) return rocket;
    if (!w->single) {   /* keeps firing: a kick for every shot */
        const float rate = !(w->rate > 0.0f) ? 10.0f : w->rate < 4.0f ? 4.0f : w->rate > 30.0f ? 30.0f : w->rate;
        PadFeel f = { PAD_FEEL_BUZZ, 2, 0, 5, 0, 1 };
        if (rate >= 12.0f) f.force = 4;
        f.rate = (unsigned char)rate;
        return f;
    }
    return w->pellets > 1 ? shells : w->rate <= 1.5f ? slow : quick;
}

typedef uint32_t (*trigger_rd32)(uint32_t ea);   /* a big-endian word of guest memory */

/* A guest pointer that can be followed: aligned, and far enough from both ends (main.cpp maps 0xE0000000 bytes). */
static inline int trigger_ptr(uint32_t p) { return p >= 0x10000u && p < 0xDFFF0000u && !(p & 3); }

/* Function k (0 or 1) of a weapon; 0 when it has none or anything on the way is odd. */
static inline uint32_t trigger_function(trigger_rd32 rd, uint32_t weapon, uint32_t k)
{
    if (!trigger_ptr(weapon) || rd(weapon + 0x10) <= k || rd(weapon + 0x10) > 8) return 0;
    const uint32_t list = rd(weapon + 0x18), f = trigger_ptr(list) ? rd(list + 4 * k) : 0;
    return trigger_ptr(f) && trigger_ptr(rd(f + 0x08)) ? f : 0;
}

static inline struct trigger_weapon trigger_read(trigger_rd32 rd, uint32_t f)
{
    const uint32_t res = rd(f + 0x08), clip = rd(f + 0xEC), rate = rd(res + 0x68);
    struct trigger_weapon w;
    w.type = (int)rd(res + 0x14);
    w.ammo = (int)rd(res + 0x40);
    w.pellets = (int)rd(res + 0x5C);
    w.single = (rd(res + 0x64) >> 16 & 0xFF) != 0;   /* the byte at +0x65 */
    w.projectile = rd(res + 0x1A0) != 0;
    w.rounds = trigger_ptr(clip) ? (int)rd(clip) : 0;
    memcpy(&w.rate, &rate, 4);
    return w;
}

/* What the triggers of the player of this controller (func_00291FA8's object) feel like now: out[0] L2, out[1] R2.
 * hand: the first function of the weapon in hand, 0 for none (the log's). */
static inline void trigger_feels(trigger_rd32 rd, uint32_t controller, PadFeel out[2], uint32_t* hand)
{
    memset(out, 0, 2 * sizeof *out);
    *hand = 0;
    const uint32_t index = rd(controller + 0x1C), fp = rd(controller + 0x18);
    const uint32_t body = trigger_ptr(fp) ? rd(fp + 0x31C) : 0;
    if (index > 3 || !trigger_ptr(body) || !(rd(body + 0x68) >> 24) || rd(body + 0x45C)) return;

    const uint32_t game = rd(0x00828734u), match = trigger_ptr(game) ? rd(game + 0x78) : 0;
    const uint32_t records = trigger_ptr(match) && rd(match + 0x218) > index && rd(match + 0x218) <= 16 ? rd(match + 0x220) : 0;
    const uint32_t profile = trigger_ptr(records) ? rd(records + index * 0x1E0 + 0x80) : 0;
    const uint32_t cell = trigger_ptr(profile) ? rd(profile + 0x10) : 0, settings = trigger_ptr(cell) ? rd(cell) : 0;
    const uint32_t count = rd(body + 0x194), list = rd(body + 0x19C), in_hand = rd(body + 0x1AC);
    if (!trigger_ptr(settings) || count > 16 || !trigger_ptr(list)) return;

    const uint32_t weapon = in_hand < count ? rd(list + 4 * in_hand) : 0;
    for (uint32_t k = 2; k-- > 0;) {   /* the first one last: it wins when both are on one trigger */
        const uint32_t f = trigger_function(rd, weapon, k);
        if (!f) continue;
        const int primary = (rd(rd(f + 0x08) + 0x18) >> 24) != 0;
        const uint32_t button = rd(settings + (primary ? 0x10C : 0x110));
        const struct trigger_weapon w = trigger_read(rd, f);
        if (button == 0xA || button == 0xB) out[button - 0xA] = trigger_feel(&w);
        if (k == 0) *hand = f;
    }
    const uint32_t throw_button = rd(settings + 0x11C);
    for (uint32_t i = 0; i < count && (throw_button == 0xA || throw_button == 0xB); i++) {
        const uint32_t f = trigger_function(rd, rd(list + 4 * i), 0);
        if (!f || rd(rd(f + 0x08) + 0x14) != 13) continue;
        const struct trigger_weapon w = trigger_read(rd, f);
        out[throw_button - 0xA] = trigger_feel(&w);
        break;
    }
}
#endif
