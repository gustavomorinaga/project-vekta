/*
 * ENHANCEMENT: aim while the button is held (aim = hold in kz1hd_pc.ini). The PS3 game only toggles: a press aims, the
 * next one stops. (Crouching has both in the game itself: Advanced Settings, ControllerConfig.CrouchToggle.)
 *
 * From the US EBOOT (2026-12-29). The player's controller tick, func_00291FA8, leaves the zoom button in the controller
 * at +0x5C (now) and +0x5D (the tick before). func_001FF240 (func_002000B8, the weapon's update) reads them: a press,
 * +0x5C without +0x5D, aims when the actor's zoom factor (+0x430) is 1 and stops otherwise; +0x438 is the state, 0 not
 * aiming, 1 aiming, 2 a sniper scope. It also stops by itself on a reload, a sprint, a weapon without a zoom, and in a
 * scope on walking; other code clears both fields on a new body, on death and out of the first person.
 *
 * Holding is made of the same presses: one while the button is down and the player does not aim, one when it is up and
 * the player still does. So the game's own rules stay, and a button still down after a reload aims again.
 * Except in a scope on walking: the game closes it (state 2, the moving byte +0x2C and |+0x30| >= 0.1) but a press while
 * walking opens it for a tick, so holding would open and close it every other tick. The press waits for the player to
 * stand still.
 * Between them +0x5C is 0: in a scope it would run the zoom to its end while the button is down (+0x3C, the zoom
 * in/out buttons, does it as before).
 * Header-only so a host test can check it (tools/tests/test_aim_hold.c).
 */
#ifndef KZ_AIM_HOLD_H
#define KZ_AIM_HOLD_H

#include <math.h>

/* The button of a tick that did not read it: put in +0x5C before the game's tick, still there after it on Start or with
 * the pad gone; and the first ticks after a pause or a hitch, when the mouse was the menus' (s_resumed_ms) and its
 * buttons read as let go. Such a tick changes nothing. */
#define AIM_UNREAD 0xFF

/* 1 when the game would close a scope: `type` = the weapon's (6 SniperRifle, 21 H_SniperRifle), `moving` = +0x2C,
 * `speed` = +0x30. */
static inline int aim_scope_walk(int type, int moving, float speed)
{
    return (type == 6 || type == 21) && moving && fabsf(speed) >= 0.1f;
}

/* 1 when the weapon's update must see a press. `button` = +0x5C after the tick, or AIM_UNREAD. `body` = actor +0x68: out
 * of the first person the camera (func_001FD9C0) clears the zoom every frame, and a press each tick would flicker.
 * Factor 1 with a state is an aim on its first frame (a weapon whose zoom starts at 1): a press would start it again, so
 * the stop waits a tick. */
static inline int aim_press(int button, int state, float factor, int body, int scope_walk)
{
    if (button == AIM_UNREAD) return 0;
    return button ? state == 0 && body && !scope_walk : state != 0 && factor != 1.0f;
}
#endif
