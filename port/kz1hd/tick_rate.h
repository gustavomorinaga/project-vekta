/*
 * The game clock's ticks per millisecond for a tick rate (main.cpp, kz_tick_rate).
 * Header-only, plain C, so a host test can check it (tools/tests/test_tick_rate.c).
 *
 * func_0021C0F8 counts ticks as trunc(ms x factor), ms being the game's whole-millisecond timer (func_0001CC20)
 * and factor the double at 0x21C0F0. The game's own 30 Hz factor is 0.03000000003 (0x3F9EB851EC090FB8), a hair
 * above 0.03: 0.03 itself is stored just below, and the product at an exact boundary (ms = 100, 200, ...) would
 * then truncate one tick short. Written as hz / 1000.0, 144 Hz has that problem (0.144 is stored just below):
 * 15 boundaries in every 5000 ms (ms = 375, 750, 875, ...) came 1 ms late, a frame of 8 ms between two of 6 or 7.
 * The factor is therefore raised by one part in 10^12: enough to clear the double's rounding (about one part in
 * 10^16), too little to move a boundary early before the timer passes 5 x 10^10 ms.
 */
#ifndef KZ_TICK_RATE_H
#define KZ_TICK_RATE_H
#include <stdint.h>
#include <string.h>
#include "edition.h"

static inline double kz_tick_factor(int hz)
{
    return hz / 1000.0 * (1.0 + 1e-12);
}

/* Every function that turns the millisecond timer into ticks loads its own copy of the factor (lis/addi/lfd just
 * before it): the GameSystem constructor func_00212508, ResetClock func_00219320 (each level or match start),
 * FlushStreaming func_0021BDF8 (first frame after a reset, queued in-game menus, checkpoints), WaitForTick
 * func_0021C0F8 and the resync after a modal menu func_0021C1D8. All five store the tick count at clock + 0x6C, so a
 * rate set in one copy only leaves the others counting 30 Hz ticks, and the next WaitForTick advances the whole cap
 * (+0x74) in one frame. US and EU (KZ_GA) both hold the game's value at all five (checked against both EBOOTs). */
static const uint32_t kz_tick_sites[5] = {KZ_GA(0x00212500u), KZ_GA(0x00219318u), KZ_GA(0x0021BDF0u),
                                          KZ_GA(0x0021C0F0u), KZ_GA(0x0021C1D0u)};
#define KZ_TICK_FACTOR_30_BITS 0x3F9EB851EC090FB8ull   /* the game's own 0.03000000003 */

static inline uint64_t kz_tick_be64(const uint8_t* p)
{
    uint64_t v = 0;
    for (int i = 0; i < 8; i++) v = v << 8 | p[i];
    return v;
}

/* 1 when every site of guest memory vm holds the game's own factor: the EBOOT is one whose addresses we know. */
static inline int kz_tick_sites_ok(const uint8_t* vm)
{
    for (unsigned i = 0; i < 5; i++)
        if (kz_tick_be64(vm + kz_tick_sites[i]) != KZ_TICK_FACTOR_30_BITS) return 0;
    return 1;
}

/* The factor for hz at every site, big-endian; 30 writes the game's own bits back. */
static inline void kz_tick_sites_set(uint8_t* vm, int hz)
{
    const double d = kz_tick_factor(hz);
    uint64_t u = KZ_TICK_FACTOR_30_BITS;
    if (hz != 30) memcpy(&u, &d, 8);
    for (unsigned i = 0; i < 5; i++)
        for (int b = 0; b < 8; b++) vm[kz_tick_sites[i] + b] = (uint8_t)(u >> (56 - 8 * b));
}

#endif
