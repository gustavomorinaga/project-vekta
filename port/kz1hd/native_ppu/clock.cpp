/*
 * The game clock's frame step, for routes (../route.cpp). See native_ppu.h.
 *
 * func_0021C0F8(clock r3) starts each frame of the main loop: it waits until
 * at least one whole tick has passed since the last frame, then leaves the
 * ticks this frame advances (1 up to the cap at +0x74) at +0x68, the tick
 * count at +0x6C and the previous one at +0x70. Ticks are the millisecond
 * timer (func_0001CC20) times the double at 0x21C0F0. When +0x64 is 1 it then
 * calls func_0021BDF8(f1, f2, clock) with the floats at 0x544E90/0x544E94.
 *
 * While a route is replayed the frame takes the recorded ticks instead,
 * without waiting: the game advances the same game time per frame as when
 * it was recorded, however fast or slow the host draws.
 *
 * Either way the frame then arms the wait for jm_gfx's skinning jobs of the
 * frame before (kz_skin_frame_begin, native/jm.c and skin_sync.h), which the
 * frame's first palette build runs (pose.cpp): it rewrites the palettes they
 * read.
 */
#include "native_ppu.h"
#include "../route.h"
#include "frame_wait.h"
#include <stdlib.h>
#include <time.h>

extern volatile int g_kz_tick_hz, g_kz_tick_group;   /* main.cpp */
extern "C" PPU_THREAD_LOCAL void (*g_trampoline_fn)(void*);
/* native/jm.c: arms the wait for last frame's skinning jobs (pose.cpp runs it); weak, jm.c is built with the SPU lift */
extern "C" void kz_skin_frame_begin(void) __attribute__((weak));
#ifdef KZ_TRACY
#include "tracy/TracyC.h"
#endif

/* The wait for the next tick, slept instead of spun (frame_wait.h): sleeps of
 * at most 1 ms while more than 2 ms is left (one step of the game's 1 ms timer and the wake-up), the lifted loop then spins the
 * rest. KZ_FRAME_WAIT_SPIN=1 spins the whole wait (the old way).
 *
 * With more than one tick a frame at the limit (pc_rates.h, pc_clock_group) the lifted loop would let the frame go
 * at the next tick, so the wait up to the next whole group is all done here: slept, then spun on the game's timer as
 * the lifted loop does. The lifted function then finds the ticks passed, and counts and stores them as always. */
static void wait_for_tick(ppu_context* ctx, uint32_t clk)
{
    static const bool spin = getenv("KZ_FRAME_WAIT_SPIN") && atoi(getenv("KZ_FRAME_WAIT_SPIN"));
    uint64_t fbits = vm_read64(KZ_GA(0x0021C0F0));
    double factor;
    memcpy(&factor, &fbits, sizeof factor);
    /* the group only while the clock runs at the rate it belongs to (a change of limit reaches the clock a little
     * later, main.cpp kz_tick_rate) */
    const int hz = g_kz_tick_hz, want = g_kz_tick_group;
    const int group = want > 1 && factor * 1000.0 > hz - 0.5 && factor * 1000.0 < hz + 0.5 ? want : 1;
    if (spin && group == 1) return;
    const int32_t pass = kz_frame_wait_pass((int32_t)vm_read32(clk + 0x6C), group);
    const ppu_context saved = *ctx;   /* the timer calls may change LR, CTR, CR and volatile registers: put all back */
    static double rate = 1.0;   /* game ms per host ms (PS3_TIMEBASE_SCALE), learned from the sleeps */
    func_0001CC20(ctx);                                      /* the game's millisecond timer, as the loop reads it */
    int64_t g = (int64_t)ctx->gpr[3];
    for (int i = 0; i < 1000 && !spin; i++) {
        const double left = kz_frame_wait_left_ms(pass, factor, g);
        const uint32_t us = kz_frame_wait_sleep_us(left, 2.0, 1000, rate);
        if (!us) break;
        struct timespec a, b;
        clock_gettime(CLOCK_MONOTONIC, &a);
        const struct timespec ts = {0, (long)us * 1000L};
        nanosleep(&ts, nullptr);
        clock_gettime(CLOCK_MONOTONIC, &b);
        func_0001CC20(ctx);
        const int64_t g2 = (int64_t)ctx->gpr[3];
        rate = kz_frame_wait_rate(rate, (double)(g2 - g), (b.tv_sec - a.tv_sec) * 1e3 + (b.tv_nsec - a.tv_nsec) / 1e6);
        g = g2;
    }
    /* a group is at most 10 ms (the 120 limit's is 8.3): more left is a count of another clock, left to the lifted loop */
    if (group > 1 && kz_frame_wait_left_ms(pass, factor, g) <= 10.0)
        while ((int32_t)((double)g * factor) <= pass) { func_0001CC20(ctx); g = (int64_t)ctx->gpr[3]; }
    *ctx = saved;
}

void func_0021C0F8(ppu_context* ctx)
{
    const uint32_t clk = (uint32_t)ctx->gpr[3];
    int32_t n, now, prev;
#ifdef KZ_TRACY
    TracyCFrameMarkNamed("game frame");   /* the game's main loop starts a frame */
#endif
    if (!kz_route_clock(clk, &n, &now, &prev)) {
        wait_for_tick(ctx, clk);
#ifdef KZ_TRACY
        /* the game's own clock: waits for at least one whole tick */
        TracyCZoneN(tz, "frame clock", 1);
        func_0021C0F8_lifted(ctx);
        TracyCZoneEnd(tz);
#else
        func_0021C0F8_lifted(ctx);
#endif
        kz_route_clock_done(clk);
        if (kz_skin_frame_begin) kz_skin_frame_begin();
        return;
    }
    vm_write32(clk + 0x70, (uint32_t)prev);
    vm_write32(clk + 0x6C, (uint32_t)now);
    vm_write32(clk + 0x68, (uint32_t)n);
    if ((int32_t)vm_read32(clk + 0x64) == 1) {
        const uint64_t sp = ctx->gpr[1], lr = ctx->lr;
        vm_write64(sp - 0xA0, sp);
        ctx->gpr[1] = sp - 0xA0;
        const double a = ldf(KZ_GA(0x544E90)), b = ldf(KZ_GA(0x544E94));
        ctx->fpr[1] = a; ctx->fpr[3] = b; ctx->fpr[2] = S(a + b);
        ctx->gpr[3] = clk; ctx->gpr[4] = ctx->gpr[5] = 0x540000;
        ctx->lr = KZ_GA(0x0021C1B4); func_0021BDF8(ctx);
        while (g_trampoline_fn) { void (*t)(void*) = g_trampoline_fn; g_trampoline_fn = 0; t(ctx); }
        ctx->gpr[1] = sp; ctx->lr = lr;
    }
    if (kz_skin_frame_begin) kz_skin_frame_begin();
}
