/* The game clock's tick factor (port/kz1hd/tick_rate.h): trunc(ms x factor), as func_0021C0F8 counts ticks, gives
 * exactly ms x hz / 1000 whole ticks at every millisecond of a long session, at every rate the port uses; and the
 * plain hz / 1000.0 the port wrote before does not at 144 Hz (its boundaries at 375, 750, 875 ms came 1 ms late).
 * And the factor goes to all five copies the game's clock functions read (kz_tick_sites_set), at this edition's
 * addresses (built once as US and once with KZ_EDITION_EU=1, test_tick_rate.sh), and to nothing else. */
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "tick_rate.h"

static int fails;
#define CHECK(c, what) do { if (!(c)) { fprintf(stderr, "FAIL: %s\n", what); fails++; } else printf("ok   %s\n", what); } while (0)

/* milliseconds in [from, from + n) at which trunc(ms x f) is not the exact tick count; the first in *first */
static long misses(int hz, double f, int64_t from, int64_t n, int64_t* first)
{
    long bad = 0;
    *first = -1;
    for (int64_t ms = from; ms < from + n; ms++) {
        const int64_t got = (int64_t)((double)ms * f), want = ms * hz / 1000;
        if (got != want) { if (*first < 0) *first = ms; bad++; }
    }
    return bad;
}

int main(void)
{
    static const int rates[] = {30, 60, 120, 144, 165, 240, 1000,   /* every Frame Rate Limit (pc_rates.h; 0 = 1000) */
                                864, 960, 990};   /* and the finer clocks from 100 up (pc_clock_hz) */
    char what[160];
    int64_t first;
    for (unsigned i = 0; i < sizeof rates / sizeof rates[0]; i++) {
        const int hz = rates[i];
        const double f = kz_tick_factor(hz);
        long bad = misses(hz, f, 0, 10LL * 3600 * 1000, &first);   /* every ms of the first 10 hours */
        snprintf(what, sizeof what, "%d Hz: every ms of 10 hours gives the exact tick (%ld off, first at %lld)", hz, bad,
                 (long long)first);
        CHECK(bad == 0, what);
        bad = misses(hz, f, 30LL * 24 * 3600 * 1000, 10LL * 1000 * 1000, &first);   /* 10 000 s after 30 days */
        snprintf(what, sizeof what, "%d Hz: still exact after 30 days of uptime (%ld off)", hz, bad);
        CHECK(bad == 0, what);
    }
    long bad = misses(144, 144 / 1000.0, 0, 5000, &first);
    snprintf(what, sizeof what, "the old 144 / 1000.0: %ld late boundaries in 5000 ms, the first at %lld", bad,
             (long long)first);
    CHECK(bad == 15 && first == 375, what);
    CHECK(kz_tick_factor(30) > 0.03 && kz_tick_factor(30) < 0.0300000001, "30 Hz: just above 0.03, as the game's own");

    /* the five copies, in a fake guest image filled with a pattern and the game's factor at each site */
#if KZ_EDITION_EU
    static const uint32_t want_sites[5] = {0x2124B0u, 0x2192C8u, 0x21BDA0u, 0x21C0A0u, 0x21C180u};   /* EU EBOOT, read */
#else
    static const uint32_t want_sites[5] = {0x212500u, 0x219318u, 0x21BDF0u, 0x21C0F0u, 0x21C1D0u};
#endif
    CHECK(memcmp(kz_tick_sites, want_sites, sizeof want_sites) == 0, KZ_EDITION_EU ? "EU: the five sites" : "US: the five sites");
    enum { N = 0x220000 };
    uint8_t* img = malloc(N), *ref = malloc(N);
    for (uint32_t i = 0; i < N; i++) ref[i] = (uint8_t)(i * 7 + 3);
    for (unsigned i = 0; i < 5; i++)
        for (int b = 0; b < 8; b++) ref[want_sites[i] + b] = (uint8_t)(KZ_TICK_FACTOR_30_BITS >> (56 - 8 * b));
    memcpy(img, ref, N);
    CHECK(kz_tick_sites_ok(img), "the game's image holds the game's factor at every site");
    static const int set_rates[] = {30, 60, 120, 144, 165, 240, 1000, 30};
    for (unsigned r = 0; r < sizeof set_rates / sizeof set_rates[0]; r++) {
        const int hz = set_rates[r];
        kz_tick_sites_set(img, hz);
        const double f = kz_tick_factor(hz);
        uint64_t fb; memcpy(&fb, &f, 8);
        int good = 1;
        for (unsigned i = 0; i < 5; i++) {
            const uint64_t got = kz_tick_be64(img + want_sites[i]);
            if (got != (hz == 30 ? KZ_TICK_FACTOR_30_BITS : fb)) good = 0;
            memcpy(img + want_sites[i], ref + want_sites[i], 8);   /* compare the rest below */
        }
        const int rest = memcmp(img, ref, N) == 0;
        for (unsigned i = 0; i < 5; i++)   /* back to what was set, for the next rate */
            for (int b = 0; b < 8; b++)
                img[want_sites[i] + b] = (uint8_t)((hz == 30 ? KZ_TICK_FACTOR_30_BITS : fb) >> (56 - 8 * b));
        snprintf(what, sizeof what, "%d Hz: all five sites hold its factor (big-endian), no other byte changed", hz);
        CHECK(good && rest, what);
    }
    CHECK(memcmp(img, ref, N) == 0, "back at 30 Hz the image is byte for byte the game's");
    img[want_sites[2] + 7] ^= 1;
    CHECK(!kz_tick_sites_ok(img), "one site that differs: refused");
    free(img); free(ref);

    /* The frame after a menu resync (func_0021C1D8): it stores now = trunc(ms x K') at +0x6C and now - 1 at +0x70,
     * and the next WaitForTick advances min(trunc(ms' x K) - now, cap), the cap being the game's 4 ticks scaled to the
     * rate (kz_tick_rate). With K' left at 30 Hz the step is the whole cap; with every site set it is one tick. */
    for (unsigned i = 0; i < sizeof rates / sizeof rates[0]; i++) {
        const int hz = rates[i];
        const int64_t cap = 4 * hz / 30, t = 10LL * 60 * 1000 + 7;   /* 10 minutes into the session */
        const double k = kz_tick_factor(hz), k30 = kz_tick_factor(30);
        int64_t ms = t;
        const int64_t now_before = (int64_t)((double)ms * k30), now_after = (int64_t)((double)ms * k);
        while ((int64_t)((double)ms * k) <= now_after) ms++;   /* the next frame: at least one whole tick later */
        const int64_t d_before = (int64_t)((double)ms * k) - now_before, d_after = (int64_t)((double)ms * k) - now_after;
        const int64_t n_before = d_before < cap ? d_before : cap, n_after = d_after < cap ? d_after : cap;
        snprintf(what, sizeof what, "%d Hz: the frame after a menu advances %lld tick(s) with every site set (%lld = the "
                 "cap %lld with one site, %.3f s)", hz, (long long)n_after, (long long)n_before, (long long)cap,
                 (double)n_before / hz);
        CHECK(n_after == 1 && (hz == 30 ? n_before == 1 : n_before == cap), what);
    }

    if (fails) { fprintf(stderr, "%d check(s) failed\n", fails); return 1; }
    puts("all passed");
    return 0;
}
