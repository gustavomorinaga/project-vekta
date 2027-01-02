/*
 * func_002DF058, the update of a weapon's function (WeaponFunctionInstance, message MsgUpdate): the lifted body, then
 * the wait it stored after a shot replaced by the PS3's (fire_wait.h). It serves every weapon: the player's, the
 * bots', the mounted guns'. See native_ppu.h.
 *
 * r3 the function: +0x08 its resource (+0x68 "Ammo.Rate of fire", +0x80 "Burst.Delay"), +0x0C its owner, +0x100 the
 * shots left in the burst, +0x104 the time to the next of them, +0x138 the time until ready again. r4 the message:
 * +0x1C the frame's time in seconds.
 *
 * KZ_FIRE_WAIT=0 leaves the game's own wait (default 1). A route replay sets it to what the route was recorded with.
 */
#include "native_ppu.h"
#include "../fire_wait.h"
#include <stdlib.h>

extern "C" PPU_THREAD_LOCAL void (*g_trampoline_fn)(void*);

static int fire_wait_env()
{
    const char* e = getenv("KZ_FIRE_WAIT");
    return !e || atoi(e) != 0;
}
extern "C" { int g_kz_fire_wait = fire_wait_env(); }

void func_002DF058(ppu_context* ctx)
{
    const uint32_t f = (uint32_t)ctx->gpr[3];
    const float dt = (float)ldf((uint32_t)ctx->gpr[4] + 0x1Cu);
    const float before = (float)ldf(f + 0x138u);
    func_002DF058_lifted(ctx);
    if (!g_kz_fire_wait || !fire_wait_on(dt)) return;
    while (g_trampoline_fn) { void (*t)(void*) = g_trampoline_fn; g_trampoline_fn = 0; t(ctx); }

    /* a shot stores 1 / rate; without one the wait only ran down */
    const float ran = before > 0.0f ? before - dt : before, wait = (float)ldf(f + 0x138u);
    if (!vm_read32(f + 0x0Cu) || wait == ran || !(wait > 0.0f)) return;
    /* half a frame less: the shot leaves on the nearest frame. A wait that ended on this frame ended at `ran`, not at
     * half a frame below 0: the difference is what this shot was early or late by, and the next wait makes up for it. */
    stf(f + 0x138u, fire_wait_ps3(wait) + (before > 0.0f && ran <= 0.0f ? ran : -0.5f * dt));
    const float delay = (float)ldf(f + 0x104u);
    if ((int32_t)vm_read32(f + 0x100u) > 0 && delay > 0.0f) stf(f + 0x104u, fire_wait_ps3(delay) - 0.5f * dt);
}
