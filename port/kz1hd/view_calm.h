/*
 * A calmer first-person view: the arithmetic of the View Shake, Camera Bob and Weapon Sway options (pcoptions.cpp),
 * applied by native_ppu/fp_camera.cpp. Header-only, plain C, so a host test can check it
 * (tools/tests/test_view_calm.c).
 *
 * ENHANCEMENT: the PS3 game has no such settings. Shots leave from the view and the gun, so each option also changes
 * where a shot goes while the view would have moved; the defaults are the game's, untouched bit for bit.
 *
 *   view_shake  = 0-100   what an explosion or a script shakes the view with (amplitude fp+0x2D4, up to 10 degrees)
 *                         and the short turn of the view at each hit (the list fp+0x2BC, +0x2C4)
 *   camera_bob  = 0-100   how far the camera's place swings with the arms' animation: running, sprinting, walking
 *                         crouched. Its turn (1.2 degrees at most, docs/dev/weapon-skin-sync.md) stays
 *   weapon_sway = on | off   the weapon's lag behind the view and its slow sway (switch fp+0x16C, func_001F9B30)
 *
 * The idea of a calm camera that takes the hands and the weapon along is after Simon3Sarkis's killzone-hd-pc-recomp;
 * the code here is the port's own.
 */
#ifndef KZ_VIEW_CALM_H
#define KZ_VIEW_CALM_H
#include <math.h>

#define VIEW_CALM_FULL 100

/* The amplitude to shake with: at most pct of the game's largest turn. The game clamps the turn to 10 degrees, which
 * amplitude 1 reaches, so a stronger shake counts as 1 here. Never 0 while the game shakes: the game then draws its
 * two random numbers, and the generator is the one the gameplay uses. */
static inline float view_calm_shake(float amp, int pct)
{
    float a;
    if (pct >= VIEW_CALM_FULL || !(amp > 0.0f)) return amp;
    a = (amp > 1.0f ? 1.0f : amp) * (float)(pct < 0 ? 0 : pct) / 100.0f;
    return a > 1e-6f ? a : 1e-6f;
}

/* A hit turns the view by (1 - s(x)) of its angle, s(x) = x^2 (3 - 2x), x the part of its time that has passed.
 * Returns the x at which that is pct of what it is at `x`. Below 1, so the entry is not taken as over. */
static inline double view_calm_hit_x(double x, int pct)
{
    double s, y;
    if (x < 0.0) x = 0.0;
    if (x > 1.0) x = 1.0;
    s = x * x * (3.0 - 2.0 * x);
    s = 1.0 - (1.0 - s) * (double)(pct < 0 ? 0 : pct) / 100.0;
    y = 0.5 - sin(asin(1.0 - 2.0 * s) / 3.0);   /* the inverse of s on 0..1 */
    return y > 0.999 ? 0.999 : y < 0.0 ? 0.0 : y;
}

/* The camera's place in the body's frame, held near its own slow average. The average follows within VIEW_CALM_TAU
 * seconds; the correction is at most VIEW_CALM_REACH (game units; the measured bob is 0.08 at most), so crouching or
 * a change of weapon moves the camera as fast as the game does, that far behind at most. */
#define VIEW_CALM_TAU   0.6
#define VIEW_CALM_REACH 0.1
struct view_calm_bob { double mean[3]; int have; };

static inline void view_calm_bob_step(struct view_calm_bob* b, const double p[3], double dt, int pct, double out[3])
{
    double d[3], len = 0.0, k;
    int i;
    if (!b->have) { for (i = 0; i < 3; i++) b->mean[i] = p[i]; b->have = 1; }
    k = dt > 0.0 ? 1.0 - exp(-dt / VIEW_CALM_TAU) : 0.0;
    for (i = 0; i < 3; i++) {
        b->mean[i] += (p[i] - b->mean[i]) * k;
        d[i] = b->mean[i] - p[i];
        len += d[i] * d[i];
    }
    len = sqrt(len);
    if (len > VIEW_CALM_REACH)
        for (i = 0; i < 3; i++) { d[i] *= VIEW_CALM_REACH / len; b->mean[i] = p[i] + d[i]; }
    for (i = 0; i < 3; i++) out[i] = d[i] * (double)(VIEW_CALM_FULL - (pct < 0 ? 0 : pct)) / 100.0;
}

#ifdef __cplusplus
extern "C" {
#endif
extern volatile int kz_view_shake_pct, kz_camera_bob_pct, kz_weapon_sway_on;   /* native_ppu/fp_camera.cpp */
#ifdef __cplusplus
}
#endif
#endif
