/*
 * The mouse while zoomed and with each weapon (pcoptions.cpp, player_look). Header-only, plain C, so a host test can check it
 * (tools/tests/test_look_zoom.c).
 *
 * The game divides its turn speeds by the zoom factor z (actor +0x430, 1 = no zoom; func_004D00BC, func_004D00CC,
 * func_004D0100), for the mouse as for the stick, and the view camera's FOV angle by the same z (func_001FD9C0:
 * 56.25 degrees vertical at 16:9). On the screen an angle near the crosshair moves as angle / tan(half the FOV), so
 * with the angle alone divided the picture goes further under the hand zoomed than not: 6.7 % at 2x, 8.8 % at 9x.
 * look_zoom_match takes that out: with t half the FOV without the zoom,
 *     m(z) = z x tan(t / z) / tan(t)
 * and a count of the mouse moves the crosshair as far through a scope as without one. The FOV setting scales both
 * tangents alike (fov.h) and cancels; a narrow window and split screen change t, which the caller gives.
 * ASSUMPTION: a sniper scope (actor +0x438 = 2) needs nothing else. There func_001FA698 also reads the same rates as an
 * offset of the aim inside the scope; what the mouse does to it has not been tried in the game.
 *
 * ENHANCEMENT: Zoom Sensitivity (zoom_sensitivity in kz1hd_pc.ini, percent) multiplies it, 100 = matched: an idea from
 * Simon3Sarkis's Killzone HD port. It comes in over the zoom's first half step, so a zoom that opens slowly has no jump.
 *
 * Up and down the game turns at the aim pitch speed of the weapon in hand (func_001B400C: weapon +0x28, its
 * MaxAimPitchSpeed; the actor's own, +0x22C, with none), left and right always at the body's. The mouse's scale for up
 * and down (pc_rates.h, KZ_LOOK_PITCH_SCALE) was measured with the M82, 70 degrees/s. A hand grenade has 90, so the
 * mouse went up and down 29 % faster with one in hand than left and right; empty hands have 180. look_pitch_equal
 * takes the weapon's speed out. The stick keeps the game's.
 */
#ifndef KZ_LOOK_ZOOM_H
#define KZ_LOOK_ZOOM_H
#include <math.h>
#include <stdlib.h>

#define LOOK_ZOOM_MIN 25    /* zoom_sensitivity's limits in the ini; the row offers 50 to 200 */
#define LOOK_ZOOM_MAX 300

/* A zoom to correct for: not 1 (the game's "none"), and a number a scope can have (the game's own go to 9). */
static inline int look_zoom_open(float z) { return z > 1.001f && z <= 64.0f; }

/* half_fov_deg: half the vertical FOV without the zoom, in degrees */
static inline float look_zoom_match(float z, float half_fov_deg)
{
    if (!look_zoom_open(z)) return 1.0f;
    const float deg = half_fov_deg < 5.0f ? 5.0f : half_fov_deg > 75.0f ? 75.0f : half_fov_deg;
    const float t = deg * (3.14159265f / 180.0f);
    return z * tanf(t / z) / tanf(t);
}

/* What the mouse's rates are multiplied by; 1 exactly without a zoom */
static inline float look_zoom_factor(float z, float half_fov_deg, int percent)
{
    if (!look_zoom_open(z)) return 1.0f;
    const float w = z < 1.5f ? (z - 1.0f) / 0.5f : 1.0f;
    return look_zoom_match(z, half_fov_deg) * (1.0f + ((float)percent / 100.0f - 1.0f) * w);
}

#define LOOK_PITCH_REF 1.2217305f   /* rad/s, 70 degrees/s: the M82's, which KZ_LOOK_PITCH_SCALE was measured with */

/* What the mouse's up and down rate is multiplied by for a weapon's aim pitch speed, in rad/s: 1 exactly at the M82's,
 * and for no speed */
static inline float look_pitch_equal(float speed)
{
    if (!(speed > 0.0f) || isinf(speed) || fabsf(speed - LOOK_PITCH_REF) <= 1e-4f * speed) return 1.0f;
    const float k = LOOK_PITCH_REF / speed;
    return k < 0.25f ? 0.25f : k > 4.0f ? 4.0f : k;
}

/* The ini's text as a percentage: any whole number within the limits, 100 for no number */
static inline int look_zoom_percent(const char* s)
{
    const int v = atoi(s);
    return v <= 0 ? 100 : v < LOOK_ZOOM_MIN ? LOOK_ZOOM_MIN : v > LOOK_ZOOM_MAX ? LOOK_ZOOM_MAX : v;
}

#endif
