/*
 * The damage flash's strength (native_ppu/post.cpp, the PC screen). Header-only,
 * plain C, so a host test can check it (tools/tests/test_damage_flash.c).
 *
 *   damage_flash = 0-100   in steps of 10, 100 the game's (post.h)
 *
 * Three things flash when the player is hit (all per player):
 *
 *   the white-out   the screen-effects object's timer +0x40 (kind +0x24): 1 s
 *                   when a flash-bang explosion, the hand grenade's too, goes
 *                   off in view (func_00201680), 0.25 s at death
 *                   (func_001FD9C0). While it runs the grade's colours are
 *                   white and brightness, contrast and mix rise
 *   the hit's kick  the timer +0x20 (kind +0x04): one update at mix 0.8
 *   the edge marks  the HUD's four edges, lit on the side the hit came from
 *                   (Hud_DrawPlayerElements, 0x4CB798)
 *
 * The first two are blended between the grade func_0029B9A8 makes with the
 * timers and the one it makes without them: shortening the timer would leave
 * the first frame as white. The marks also say where the hit came from, so
 * they never go under KZ_FLASH_MARK_MIN.
 *
 * ENHANCEMENT: the PS3 game has no such setting.
 */
#ifndef KZ_DAMAGE_FLASH_H
#define KZ_DAMAGE_FLASH_H
#include <stdint.h>
#include "edition.h"   /* KZ_GA */
#include "post.h"

#define KZ_FLASH_MARK_MIN 20   /* %: the edge marks stay readable at 0 */

/* The grade's outputs in the effects object that the flash changes, as word
 * offsets from +0x1B0: contrast, brightness, mix, then the three colours. Not
 * +0x1F0 and up: the grain's, whose pass draws from the game's random numbers. */
#define KZ_FLASH_OUT 0x1B0
#define KZ_FLASH_OUT_WORDS 16
static inline int kz_flash_is_grade(int word) { return word >= 0 && word < KZ_FLASH_OUT_WORDS && (word & 3) != 3; }

/* The grade between the one without the flash and the game's. */
static inline float kz_flash_blend(float clean, float flash, int pct)
{
    if (pct >= KZ_POST_FULL) return flash;
    if (pct <= 0) return clean;
    return (float)((double)clean + ((double)flash - (double)clean) * (double)pct / (double)KZ_POST_FULL);
}

/* func_000669A8's return addresses for the four edge marks: top, right, bottom, left. */
static inline int kz_flash_mark_site(uint32_t ret)
{
    switch (ret) {
    case KZ_GA(0x004CE47C): case KZ_GA(0x004CD788): case KZ_GA(0x004CD858): case KZ_GA(0x004CD930): return 1;
    default: return 0;
    }
}

/* A mark's alpha: the game's runs from 1.5 down and is drawn as 1 above 1, so
 * it is cut to 1 before it is scaled. */
static inline double kz_flash_mark_alpha(double a, int pct)
{
    if (pct >= KZ_POST_FULL) return a;
    if (pct < KZ_FLASH_MARK_MIN) pct = KZ_FLASH_MARK_MIN;
    return (double)(float)((a > 1.0 ? 1.0 : a) * pct / KZ_POST_FULL);
}
#endif
