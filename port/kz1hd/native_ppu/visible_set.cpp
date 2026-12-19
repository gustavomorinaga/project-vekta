/*
 * The visible set's rehash, func_004751FC (with the entry move func_00474FC0 it calls), in native code. See
 * native_ppu.h.
 *
 * WorldRenderer::Draw (func_0017FB14) empties its visible set (this+0x54: count, +0x58 slots of 12 bytes {used bit 31
 * | hash, object, hash}, +0x5E load factor in %, +0x60 capacity - 1) and shrinks it to 2 slots on every call
 * (0x17FC14); the inserts (func_00475470) then double it back, rehashing everything each time: 7 times for 143
 * objects on the light multiplayer map, 9 for about 500 on Canyon Crossing, where the rehashes took 0.078 ms a frame
 * with one player and 0.108 with two (profiles of 2026-12-11, docs/dev/performance.md). Keeping the capacity instead
 * would change the order of the slots whenever the set ends smaller than it was (the table is an ordered linear-probe
 * hash: the order follows the capacity), and that order is the order the objects are drawn in; so the shrink stays
 * and only the rehash is made cheaper. This is the lifted body's work in the same order: mem_realloc (the guest's,
 * func_000633B8), the new slots cleared (its memset), the run that wrapped round the end copied past the old end, and
 * each used slot moved to its place for the new capacity, run by run as func_00474FC0 does; only the guest calls to
 * memcpy and memset are host copies of the same bytes, with plain host stores when vm_block_plain allows them
 * (2026-12-18, Canyon Crossing, one view: 0.019 ms a frame against 0.077 lifted; a first build through vm_write32
 * only: 0.045 against 0.067 in its own pairs).
 *
 * Only growth is native (the only use, from func_00475470: twice the capacity); any other call runs the lifted body.
 * KZ_VISIBLE_SET_NATIVE=0 runs the lifted body on every call (default 1, native).
 * KZ_NATIVE_VERIFY=1: the native moves run on a host copy of the slots, the lifted body runs on the game's, and the
 * two are compared slot by slot (each used slot's three words, the used bit of the others) with the capacity
 * (kz_native_check, "func_004751FC"); the lifted result stays.
 *
 * EU: func_004751FC, func_00474FC0 and their caller are the same code (re/eu/address_map.tsv); this file names only
 * data offsets.
 */
#include "native_ppu.h"
#include <stdio.h>
#include <stdlib.h>
#include <vector>

extern "C" PPU_THREAD_LOCAL void (*g_trampoline_fn)(void*);
extern "C" int vm_block_plain(uint32_t ea, uint32_t n);

namespace {

/* The slots in guest memory (through vm_read/vm_write, or with plain host loads and stores when vm_block_plain says
 * they take the fast path anyway), or a host copy (verify) */
struct guest_slots {
    uint32_t base;
    uint32_t w0(uint32_t i) const { return vm_read32(base + i * 12); }
    void clear(uint32_t i) const { vm_write32(base + i * 12, 0); }
    void move(uint32_t d, uint32_t s) const
    {
        const uint32_t a = vm_read32(base + s * 12), b = vm_read32(base + s * 12 + 4), c = vm_read32(base + s * 12 + 8);
        vm_write32(base + d * 12, a); vm_write32(base + d * 12 + 4, b); vm_write32(base + d * 12 + 8, c);
    }
};
struct plain_slots {
    uint8_t* p;
    uint32_t w0(uint32_t i) const { uint32_t v; memcpy(&v, p + i * 12, 4); return __builtin_bswap32(v); }
    void clear(uint32_t i) const { memset(p + i * 12, 0, 4); }
    void move(uint32_t d, uint32_t s) const { memcpy(p + d * 12, p + s * 12, 12); }
};
struct host_slots {
    uint32_t* p;
    uint32_t w0(uint32_t i) const { return p[i * 3]; }
    void clear(uint32_t i) const { p[i * 3] = 0; }
    void move(uint32_t d, uint32_t s) const { memcpy(p + d * 3, p + s * 3, 12); }
};

inline bool used(uint32_t w) { return (w & 0x80000000u) != 0; }

/* func_00474FC0(set, from p2, new home p3, mask m) */
template <class T> void place(const T& s, uint32_t p2, uint32_t p3, uint32_t m)
{
    uint32_t prev = 0xFFFFFFFFu, u = p3;
    for (; p2 != u; u = (u + 1) & m) {
        const uint32_t w = s.w0(u);
        if (!used(w)) break;
        const uint32_t b = w & m;
        if ((int32_t)p3 <= (int32_t)b || (int32_t)b < (int32_t)prev) break;
        prev = b;
    }
    if (p2 == u) return;
    do {
        const uint32_t w = s.w0(u);
        if (!used(w) || (w & m) != p3) break;
        u = (u + 1) & m;
    } while (p2 != u);
    if (p2 == u) return;
    if (used(s.w0(u))) {   /* the run from u moves up one slot, to the first free one */
        uint32_t v = u;
        do v = (v + 1) & m; while (used(s.w0(v)));
        while (u != v) { const uint32_t d = v; v = (v - 1) & m; s.move(d, v); }
    }
    s.move(u, p2);
    s.clear(p2);
}

/* func_004751FC after the resize: old mask oldm, new mask m (> oldm) */
template <class T> void rehash_moves(const T& s, uint32_t oldm, uint32_t m)
{
    uint32_t k = 0;   /* the run that wrapped round the old end: its entries' homes are past their slots */
    while (used(s.w0(k)) && (int32_t)(s.w0(k) & oldm) > (int32_t)k) k++;
    uint32_t i = k;
    while (!used(s.w0(i)) && (int32_t)i <= (int32_t)oldm) i++;
    if (k > 0) {
        for (uint32_t j = 0; j < k; j++) s.move(oldm + 1 + j, j);
        for (uint32_t j = k; j-- > 0;) s.clear(j);
    }
    do {
        const uint32_t w = s.w0(i);
        if (used(w)) place(s, i, w & m, m);
        i++;
    } while ((int32_t)i < (int32_t)(m + 1));
}

bool enabled()
{
    static const bool on = !(getenv("KZ_VISIBLE_SET_NATIVE") && atoi(getenv("KZ_VISIBLE_SET_NATIVE")) == 0);
    return on;
}

}  // namespace

void func_004751FC(ppu_context* ctx)
{
    const uint32_t set = (uint32_t)ctx->gpr[3], newcap = (uint32_t)ctx->gpr[4], oldm = vm_read32(set + 0xC);
    const uint32_t oldcap = oldm + 1;
    /* growth by a power of two, as func_00475470 asks; a capacity past 1 << 20 slots is not the visible set */
    if (!enabled() || newcap <= oldcap || (newcap & (newcap - 1)) || newcap > (1u << 20)) {
        if (__builtin_expect(kz_native_verify, 0) && enabled()) kz_native_fallback("func_004751FC");
        func_004751FC_lifted(ctx);
        return;
    }
    const uint32_t m = newcap - 1;

    if (__builtin_expect(kz_native_verify, 0)) {
        std::vector<uint32_t> mine(newcap * 3, 0), lifted(newcap * 3, 0);
        const uint32_t old = vm_read32(set + 4);
        for (uint32_t i = 0; i < oldcap * 3; i++) mine[i] = vm_read32(old + i * 4);
        rehash_moves(host_slots{mine.data()}, oldm, m);
        func_004751FC_lifted(ctx);
        const uint32_t now = vm_read32(set + 4), nm = vm_read32(set + 0xC);
        for (uint32_t i = 0; i < newcap; i++) {
            const uint32_t w = vm_read32(now + i * 12);
            if (used(w))
                for (uint32_t k = 0; k < 3; k++) lifted[i * 3 + k] = vm_read32(now + i * 12 + k * 4);
            if (!used(mine[i * 3])) mine[i * 3] = mine[i * 3 + 1] = mine[i * 3 + 2] = 0;
        }
        mine.push_back(m); lifted.push_back(nm);
        kz_native_check("func_004751FC", mine.data(), lifted.data(), mine.size() * 4);
        return;
    }

    const uint64_t lr = ctx->lr;
    ctx->gpr[3] = vm_read32(set + 4);
    ctx->gpr[4] = newcap * 12;
    ctx->lr = KZ_GA(0x004751FC);   /* any guest address: the body returns to the host */
    func_000633B8(ctx);            /* mem_realloc */
    while (g_trampoline_fn) { void (*t)(void*) = g_trampoline_fn; g_trampoline_fn = 0; t(ctx); }
    ctx->lr = lr;
    const uint32_t slots = (uint32_t)ctx->gpr[3];
    vm_write32(set + 4, slots);
    vm_write32(set + 0xC, m);
    if (vm_block_plain(slots, newcap * 12)) {
        memset(vm_base + slots + oldcap * 12, 0, (newcap - oldcap) * 12);
        rehash_moves(plain_slots{vm_base + slots}, oldm, m);
        return;
    }
    for (uint32_t i = oldcap * 3; i < newcap * 3; i++) vm_write32(slots + i * 4, 0);
    rehash_moves(guest_slots{slots}, oldm, m);
}
