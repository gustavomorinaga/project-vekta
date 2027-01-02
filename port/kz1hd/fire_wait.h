/*
 * The wait between two shots, the same at every frame rate (native_ppu/fire_wait.cpp).
 * Header-only, plain C, so a host test can check it (tools/tests/test_fire_wait.cpp).
 *
 * A weapon's update (func_002DF058) stores 1 / "Ammo.Rate of fire" seconds after a shot and takes the frame's time off
 * it every frame; the next shot leaves on the first frame at or below 0, and what the wait overran by is lost. On the
 * PS3 a frame is 1/30 s, so every wait is a whole number of those: the M82's 1/6.5 s takes 5 frames, 6 shots a second,
 * the SMG's 1/9 s takes 4, 7.5 a second. With shorter frames less is lost and weapons fired faster: the SMG 8.6 a second
 * at 60 fps. The wait between the shots of a burst (0.1 s, 3 frames) went the other way, 7 frames at 60 fps.
 *
 * Here the wait is the PS3's whole number of 1/30 s, and the shot leaves on the frame nearest to its end. What that
 * frame was early or late by goes to the next wait, so held fire keeps the PS3's rate at any frame rate.
 */
#ifndef KZ_FIRE_WAIT_H
#define KZ_FIRE_WAIT_H

#define FIRE_WAIT_TICK (1.0f / 30.0f)   /* the game's seconds per tick, 0x3D088889 */

/* Whether a frame of `dt` seconds is shorter than the PS3's (not at the 30 fps limit, nor on a frame of 1/30 s or more). */
static inline int fire_wait_on(float dt) { return dt > 0.0f && dt < FIRE_WAIT_TICK * 0.999f; }

/* The seconds `wait` lasts on the PS3: the game's own countdown, in its single precision. */
static inline float fire_wait_ps3(float wait)
{
    if (!(wait > 0.0f && wait < 60.0f)) return wait;
    int n = 0;
    for (volatile float t = wait; t > 0.0f; t = t - FIRE_WAIT_TICK) n++;
    return (float)n / 30.0f;
}
#endif
