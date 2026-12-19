// The visible set's native rehash (port/kz1hd/native_ppu/visible_set.cpp, func_004751FC) against a model of the lifted
// guest code in fake guest memory: the set's insert func_00475470, its rehash func_004751FC and the move func_00474FC0,
// after their decompiled text (kb.py fn 0x475470, 0x4751FC, 0x474FC0). Two sets take the same inserts, frame after
// frame, each frame from an emptied 2-slot set as WorldRenderer::Draw leaves it (0x17FC14): A's inserts grow through
// the native rehash, B's through the model. After every insert both must hold the same capacity, count and used slots
// (hash word, object, hash, in slot order). Covers: plain host stores and vm_write ones (vm_block_plain); growth
// from 2 to 4096 slots; runs that wrap round the end of the table; same-home and equal-hash entries; KZ_NATIVE_VERIFY
// comparing each native rehash with the model; and KZ_VISIBLE_SET_NATIVE=0 (argument "off") running the model for
// every rehash.
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <map>
#include <vector>
uint8_t* vm_base;
static int g_bad, g_checked, g_fallback, g_model, g_grow_a;
int kz_native_verify;
void kz_native_check(const char*, const void* a, const void* b, size_t n) { g_checked++; if (memcmp(a, b, n)) g_bad++; }
void kz_native_fallback(const char*) { g_fallback++; }
static int g_plain;   // vm_block_plain's answer: both store paths are tested
extern "C" int vm_block_plain(uint32_t, uint32_t) { return g_plain; }
#include "visible_set.cpp"
PPU_THREAD_LOCAL void (*g_trampoline_fn)(void*);

static const uint32_t HEAP = 0x01000000u, HEAP_END = 0x08000000u, KEY = 0x00F00000u, SET_A = 0x00100000u,
                      SET_B = 0x00200000u;
static uint32_t g_brk = HEAP;
static std::map<uint32_t, uint32_t> g_size;
static int g_fail;
#define CHECK(c, ...) do { if (!(c)) { printf("FAIL %s:%d: ", __FILE__, __LINE__); printf(__VA_ARGS__); printf("\n"); g_fail++; } } while (0)

static uint32_t rd(uint32_t a) { return vm_read32(a); }
static void wr(uint32_t a, uint32_t v) { vm_write32(a, v); }
static uint32_t W0(uint32_t set, uint32_t i) { return rd(rd(set + 4) + i * 12); }
static uint32_t S(uint32_t set, uint32_t i) { return rd(set + 4) + i * 12; }
static void mv(uint32_t d, uint32_t s) { memmove(vm_base + d, vm_base + s, 12); }

// mem_realloc: a new block each time, the old contents copied
void func_000633B8(ppu_context* ctx)
{
    const uint32_t old = (uint32_t)ctx->gpr[3], n = (uint32_t)ctx->gpr[4];
    const uint32_t p = g_brk;
    g_brk = (g_brk + n + 15) & ~15u;
    if (g_brk > HEAP_END) { printf("FAIL: model heap full\n"); exit(1); }
    if (old) memcpy(vm_base + p, vm_base + old, g_size[old] < n ? g_size[old] : n);
    memset(vm_base + p + (g_size[old] < n ? g_size[old] : n), 0xA5, n - (g_size[old] < n ? g_size[old] : n));
    g_size[p] = n;
    ctx->gpr[3] = p;
}

static uint32_t find(uint32_t set, uint32_t obj, uint32_t hash)
{
    for (uint32_t i = 0; i <= rd(set + 0xC); i++)
        if (W0(set, i) == (hash | 0x80000000u) && rd(S(set, i) + 4) == obj) return i;
    return 0xFFFFFFFFu;
}

// func_00474FC0: puts the entry at p2 in its place for home p3 (mask p4)
static void replace(uint32_t set, uint32_t p2, uint32_t p3, uint32_t p4)
{
    const uint32_t mm = rd(set + 0xC);
    uint32_t prev = 0xFFFFFFFFu, u = p3;
    for (; p2 != u; u = (u + 1) & p4) {
        const uint32_t w = W0(set, u);
        if (!(w & 0x80000000u)) break;
        const uint32_t b = w & mm;
        if ((int32_t)p3 <= (int32_t)b || (int32_t)b < (int32_t)prev) break;
        prev = b;
    }
    if (p2 == u) return;
    do {
        const uint32_t w = W0(set, u);
        if (!(w & 0x80000000u) || (w & mm) != p3) break;
        u = (u + 1) & p4;
    } while (p2 != u);
    if (p2 == u) return;
    uint32_t v = u;
    if (W0(set, u) & 0x80000000u) {
        do v = (v + 1) & mm; while (W0(set, v) & 0x80000000u);
        while (u != v) { const uint32_t d = v; v = (v - 1) & mm; mv(S(set, d), S(set, v)); }
    }
    mv(S(set, u), S(set, p2));
    wr(S(set, p2), 0);
}

// func_004751FC (the model): the set to capacity newcap, its entries moved to their new homes
void func_004751FC_lifted(ppu_context* ctx)
{
    g_model++;
    const uint32_t set = (uint32_t)ctx->gpr[3], newcap = (uint32_t)ctx->gpr[4];
    const uint32_t oldm = rd(set + 0xC), oldcap = oldm + 1;
    uint32_t m2 = oldm;
    if (oldcap != newcap) {
        for (uint32_t i = newcap; i < oldcap; i++) if (W0(set, i) & 0x80000000u) wr(S(set, i), 0);
        ctx->gpr[3] = rd(set + 4); ctx->gpr[4] = newcap * 12;
        func_000633B8(ctx);
        wr(set + 4, (uint32_t)ctx->gpr[3]);
        if (oldcap < newcap) memset(vm_base + rd(set + 4) + oldcap * 12, 0, (newcap - oldcap) * 12);
        m2 = newcap - 1;
        wr(set + 0xC, m2);
    }
    int k = 0;
    while ((W0(set, k) & 0x80000000u) && (int32_t)(W0(set, k) & oldm) > k) k++;
    int i6 = k;
    while (!(W0(set, i6) & 0x80000000u) && i6 <= (int32_t)oldm) i6++;
    if (k > 0) {
        memcpy(vm_base + S(set, oldm + 1), vm_base + S(set, 0), k * 12);
        for (int j = k - 1; j >= 0; j--) wr(S(set, j), 0);
        m2 = rd(set + 0xC);
    }
    do {
        if (W0(set, i6) & 0x80000000u) replace(set, i6, W0(set, i6) & rd(set + 0xC), rd(set + 0xC));
        i6++;
    } while (i6 < (int32_t)(m2 + 1));
}

// func_00475470(set, key {object, hash}, 0, 0): insert unless present; grows after the insert through `grow`
static void insert(ppu_context* ctx, void (*grow)(ppu_context*))
{
    const uint32_t set = (uint32_t)ctx->gpr[3], key = (uint32_t)ctx->gpr[4];
    const uint32_t m = rd(set + 0xC), h = rd(key + 4) | 0x80000000u, obj = rd(key), home = h & m;
    uint32_t i = home, used;
    for (;;) {
        used = W0(set, i) & 0x80000000u;
        if (!used) break;
        const uint32_t b = W0(set, i) & m;
        if ((int32_t)b <= (int32_t)i || (int32_t)b <= (int32_t)home) break;
        i = (i + 1) & m;
    }
    uint32_t prev = used ? (W0(set, i) & m) : 0xFFFFFFFFu, k = i;
    for (;;) {
        if (!(W0(set, k) & 0x80000000u)) break;
        const uint32_t b = W0(set, k) & m;
        if ((int32_t)home <= (int32_t)b || (int32_t)b < (int32_t)prev) break;
        k = (k + 1) & m;
        prev = b;
    }
    for (;;) {
        const uint32_t w = W0(set, k);
        if (!(w & 0x80000000u) || (w & m) != home) break;
        if (w == h && rd(S(set, k) + 4) == obj) { ctx->gpr[3] = 0xFFFFFFFFu; return; }
        k = (k + 1) & m;
    }
    if (W0(set, k) & 0x80000000u) {
        uint32_t j = k;
        do j = (j + 1) & m; while (W0(set, j) & 0x80000000u);
        while (k != j) { const uint32_t d = j; j = (j - 1) & rd(set + 0xC); mv(S(set, d), S(set, j)); }
    }
    wr(S(set, k), h); wr(S(set, k) + 4, obj); wr(S(set, k) + 8, rd(key + 4));
    const uint32_t n = rd(set) + 1;
    wr(set, n);
    if ((int32_t)vm_read16(set + 10) <= (int32_t)(n * 100) / (int32_t)(rd(set + 0xC) + 1)) {
        const uint32_t obj_ = obj, hash = rd(key + 4);
        ctx->gpr[3] = set; ctx->gpr[4] = (rd(set + 0xC) + 1) * 2;
        if (grow == func_004751FC) g_grow_a++;
        grow(ctx);
        k = find(set, obj_, hash);
    }
    ctx->gpr[3] = k;
}

// WorldRenderer::Draw's 0x17FC14: used bits cleared, 2 slots, count 0
static void empty(uint32_t set)
{
    for (uint32_t i = 0; i <= rd(set + 0xC); i++) if (W0(set, i) & 0x80000000u) wr(S(set, i), 0);
    if (rd(set + 0xC) != 1) {
        ppu_context c{};
        c.gpr[3] = rd(set + 4); c.gpr[4] = 24;
        func_000633B8(&c);
        wr(set + 4, (uint32_t)c.gpr[3]);
        wr(set + 0xC, 1);
    }
    wr(set, 0);
}

static void init_set(uint32_t set, uint16_t lf)
{
    ppu_context c{};
    c.gpr[3] = 0; c.gpr[4] = 24;
    func_000633B8(&c);
    memset(vm_base + c.gpr[3], 0, 24);
    wr(set, 0); wr(set + 4, (uint32_t)c.gpr[3]); wr(set + 8, 0); vm_write16(set + 10, lf); wr(set + 0xC, 1);
}

static std::vector<uint32_t> state(uint32_t set)
{
    std::vector<uint32_t> v = {rd(set), rd(set + 0xC)};
    for (uint32_t i = 0; i <= rd(set + 0xC); i++)
        if (W0(set, i) & 0x80000000u) { v.push_back(i); v.push_back(W0(set, i)); v.push_back(rd(S(set, i) + 4)); v.push_back(rd(S(set, i) + 8)); }
    return v;
}

static uint32_t g_rng = 12345;
static uint32_t rnd() { g_rng = g_rng * 1103515245u + 12345u; return g_rng >> 8; }

// one frame: both sets emptied, then n objects of the pool inserted into each, compared after every insert
static int g_frames;
static void frame(uint32_t n, const std::vector<uint32_t>& pool_h)
{
    g_plain = g_frames & 1;
    empty(SET_A); empty(SET_B);
    const uint32_t first = rnd() % (uint32_t)pool_h.size();
    for (uint32_t i = 0; i < n; i++) {
        const uint32_t o = (first + i * 7) % (uint32_t)pool_h.size();
        wr(KEY, 0x20000000u + o * 0x40); wr(KEY + 4, pool_h[o]);
        ppu_context c{};
        c.gpr[3] = SET_A; c.gpr[4] = KEY; insert(&c, func_004751FC);
        c.gpr[3] = SET_B; c.gpr[4] = KEY; insert(&c, func_004751FC_lifted);
        if (state(SET_A) != state(SET_B)) {
            CHECK(false, "frame %d, insert %u of %u: sets differ (count %u/%u, capacity %u/%u)", g_frames, i, n,
                  rd(SET_A), rd(SET_B), rd(SET_A + 0xC) + 1, rd(SET_B + 0xC) + 1);
            // stop here: a damaged set can make the next rehash probe forever
            printf("%d failure(s)\n", g_fail);
            exit(1);
        }
    }
    g_frames++;
}

int main(int argc, char** argv)
{
    const bool off = argc > 1 && !strcmp(argv[1], "off");
    vm_base = (uint8_t*)calloc(1, HEAP_END + 0x1000);
    std::vector<uint32_t> pool_h(1500);
    for (size_t i = 0; i < pool_h.size(); i++) pool_h[i] = rnd() ^ (rnd() << 16);
    for (size_t i = 0; i < 60; i++) pool_h[300 + i] = pool_h[i % 4];                 // equal hashes, other objects
    for (size_t i = 0; i < 60; i++) pool_h[400 + i] = (pool_h[i] & ~0x3FFu) | 5;     // one home in tables up to 1024
    for (size_t i = 0; i < 60; i++) pool_h[500 + i] = (pool_h[i] & ~0x7FFu) | 0x7FE; // homes at the end: wrapped runs

    const uint16_t lfs[] = {50, 75, 100};
    for (uint16_t lf : lfs) {
        init_set(SET_A, lf); init_set(SET_B, lf);
        for (uint32_t n : {1u, 2u, 3u, 143u, 476u, 13u, 0u, 600u, 1000u, 1499u}) frame(n, pool_h);
        for (int f = 0; f < 40; f++) frame(rnd() % 1500, pool_h);
    }
    const int model_plain = g_model;

    if (!off) {
        kz_native_verify = 1;
        init_set(SET_A, 50); init_set(SET_B, 50);
        for (int f = 0; f < 30; f++) frame(rnd() % 1500, pool_h);
        CHECK(g_checked > 0 && g_bad == 0, "verify: %d checked, %d mismatched", g_checked, g_bad);
        kz_native_verify = 0;
        // B's model ran once per growth; A's growths never reached it before verify
        CHECK(model_plain > 0 && g_fallback == 0, "model rehashes %d, fallbacks %d", model_plain, g_fallback);
        CHECK(model_plain == g_grow_a - g_checked, "model ran %d times for %d growths of B", model_plain, g_grow_a - g_checked);
        printf("%d frames, %d rehashes each side, verify: %d checked, 0 mismatched\n", g_frames, model_plain, g_checked);
    } else {
        CHECK(model_plain == 2 * g_grow_a, "KZ_VISIBLE_SET_NATIVE=0: model ran %d times for %d growths a side", model_plain, g_grow_a);
        printf("off: %d frames, %d rehashes through the model (both sides)\n", g_frames, model_plain);
    }
    if (g_fail) { printf("%d failure(s)\n", g_fail); return 1; }
    printf("ok\n");
    return 0;
}
