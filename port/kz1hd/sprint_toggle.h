/*
 * ENHANCEMENT: sprint with one press (sprint = toggle in kz1hd_pc.ini). The PS3 game only sprints while the button is
 * down.
 *
 * From the US EBOOT, and watched in Level 1 (2026-12-29). On a tick where the player moves, func_002919C8 (called by the
 * controller's tick, func_00291FA8) puts the sprint button in the controller at +0x64 and the byte before it in +0x65.
 * The tick clears a new press while the stamina (player +0x30C, 0 to 100) is under 30, and both bytes at 0. With the byte
 * set func_001FA698 sprints, bit 4 of player +0x30, in every frame where the player goes forward, stands (actor +0x354
 * is 4) and moves, and the weapon neither fires nor reloads. That bit goes off for 50 to 400 ms on every step, jump and
 * bump into something, so its going off does not say that the player stopped.
 *
 * Toggling keeps the byte set after a press, until:
 *   - the next press;
 *   - the player lets go of the stick or keys, goes backward, crouches or takes a ladder or a mounted gun, or the
 *     stamina is 0;
 *   - a press of fire, reload, grenade or aim: the game holds these back or drops them in a sprint, so a player who holds
 *     the button lets go of it first;
 *   - a weapon change, by its button (Triangle, controller +0xEA) or by a number key (weapon_keys.h). The game refuses
 *     one while bit 0x4 of actor +0x248 is set, and func_00229ED0 sets that bit in every frame with the byte set. It
 *     changes when the button is let go, and the bit goes off only with the actor's next update or the one after, so a
 *     short tap or a key is kept until then, for 0.1 s at most (sprint_change, weapon_key_step);
 *   - half a second without the game's sprint bit: a wall, a reload, going sideways.
 * After that only a new press starts it again. The game's stamina, speeds and rules stay.
 * Header-only so a host test can check it (tools/tests/test_sprint_toggle.c).
 */
#ifndef KZ_SPRINT_TOGGLE_H
#define KZ_SPRINT_TOGGLE_H

/* Put in +0x64 before the game's tick: still there after it when the tick did not read the button, and in +0x65 when it
 * did, unless the game cleared both. */
#define SPRINT_UNREAD 0xFF

/* off: seconds without the sprint bit; change: seconds left for the weapon change that ended the run */
struct sprint_toggle { int on, button; float off, change; };
#define SPRINT_CHANGE_WAIT 0.1f

/* What one tick saw. `button`: down, or SPRINT_UNREAD. `run`: the game's sprint bit, of the frame before. `forward`:
 * +0x30, negative backward. `stance`: 4 standing. `other`: a new press of fire, reload, grenade, aim or weapon change.
 * `dt`: the game time since the tick before, in seconds (the clock can count several ticks between two of these). */
struct sprint_seen { int button, moving, stance, run, other; float forward, stamina, dt; };

/* 1 when +0x64 must say that the button is down. */
static inline int sprint_step(struct sprint_toggle* t, struct sprint_seen s)
{
    if (!s.moving) s.button = 0;   /* the game does not read it: a button still down when the player walks is a press */
    const int press = s.button == 1 && !t->button;
    if (s.button != SPRINT_UNREAD) t->button = s.button;
    if (press) { t->on = !t->on && s.stamina >= 30.0f; t->off = 0.0f; }
    t->off = s.run ? 0.0f : t->off + s.dt;
    if (!s.moving || s.forward < 0.0f || s.stance != 4 || s.stamina <= 0.0f || s.other || t->off > 0.5f) t->on = 0;
    return t->on;
}

/* Before sprint_step, the weapon-change button of the same tick: down now and the tick before, and the actor's bit
 * 0x4. 1 when the game must see the button let go again on the next tick: it was, too soon after the press that ended
 * the run. */
static inline int sprint_change(struct sprint_toggle* t, int down, int before, int refused, float dt)
{
    t->change = down && !before && t->on ? SPRINT_CHANGE_WAIT : t->change > dt ? t->change - dt : 0.0f;
    return !down && before && refused && t->change > 0.0f;
}
#endif
