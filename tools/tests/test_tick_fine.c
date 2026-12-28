/* The finer game clock from 100 fps up (pc_rates.h pc_clock_hz, native_ppu/frame_wait.h kz_frame_wait_pass), with the
 * game's own count (tick_rate.h: trunc(whole ms x factor)) on simulated frames: a PC that holds the limit gets the
 * frames and time steps of the one-tick clock, one that does not gets a time step within a tick or so of the real
 * one, where the one-tick clock was up to a whole frame at the limit off; no frame comes sooner than the limit. */
#include <math.h>
#include <stdio.h>
#include "pc_rates.h"
#include "tick_rate.h"
#include "frame_wait.h"

static int fails;
#define CHECK(c, ...) do { char w_[200]; snprintf(w_, sizeof w_, __VA_ARGS__); \
    if (!(c)) { fprintf(stderr, "FAIL: %s\n", w_); fails++; } else printf("ok   %s\n", w_); } while (0)

enum { N = 4000 };
struct run { double start[N]; int ticks[N]; double hz; };

/* Frames whose work takes work_ms (+- swing_ms, a slow wave): each starts at the first whole ms of the game's timer
 * whose count is past kz_frame_wait_pass, or at once when it already is, and takes the ticks since the last. */
static void play(struct run* r, int limit, int fine, double work_ms, double swing_ms)
{
    const int group = pc_clock_group(limit, fine), hz = pc_clock_hz(limit, fine);
    const double f = kz_tick_factor(hz);
    double t = 100000.3;
    int32_t last = (int32_t)((double)(int64_t)t * f);
    r->hz = hz;
    for (int i = 0; i < N; i++) {
        t += work_ms + swing_ms * sin(i * 0.7);
        const int32_t pass = kz_frame_wait_pass(last, group);
        while ((int32_t)((double)(int64_t)t * f) <= pass) t = (double)((int64_t)t + 1);
        const int32_t now = (int32_t)((double)(int64_t)t * f);
        r->start[i] = t; r->ticks[i] = now - last;
        last = now;
    }
}

/* the largest and the mean difference between a frame's time step and the time since the last frame, in ms */
static double error_ms(const struct run* r, double* mean)
{
    double worst = 0, sum = 0;
    for (int i = 1; i < N; i++) {
        const double e = fabs(r->ticks[i] * 1000.0 / r->hz - (r->start[i] - r->start[i - 1]));
        if (e > worst) worst = e;
        sum += e;
    }
    *mean = sum / (N - 1);
    return worst;
}

int main(void)
{
    CHECK(kz_frame_wait_pass(41, 1) == 41, "one tick a frame: past the last count, as the game waits");
    CHECK(kz_frame_wait_pass(12, 6) == 17 && kz_frame_wait_pass(17, 6) == 17 && kz_frame_wait_pass(14, 6) == 17,
          "six ticks a frame: the next frame starts at the next multiple of six");
    CHECK(kz_frame_wait_pass(-7, 6) == -7 && kz_frame_wait_pass(-6, 6) == -1, "a negative count: the same grid");

    static struct run a, b;
    static const int lim[] = { 120, 144, 165, 240 };
    for (int l = 0; l < 4; l++) {
        const double frame = 1000.0 / lim[l];
        double ma, mb;
        /* the limit held */
        play(&a, lim[l], 0, frame * 0.6, frame * 0.1);
        play(&b, lim[l], 1, frame * 0.6, frame * 0.1);
        int same = 1;
        for (int i = 0; i < N; i++) same &= a.start[i] == b.start[i] && a.ticks[i] == 1 && b.ticks[i] == pc_clock_group(lim[l], 1);
        CHECK(same, "limit %d held: every frame starts at the same ms and takes the same game time as with one tick", lim[l]);
        /* the limit not held: about 0.7 of it */
        play(&a, lim[l], 0, frame * 1.44, 0.2);
        play(&b, lim[l], 1, frame * 1.44, 0.2);
        const double wa = error_ms(&a, &ma), wb = error_ms(&b, &mb);
        CHECK(wa > 0.5 * frame && wb < 2.1 && mb < 0.5 * ma,
              "limit %d at about %.0f fps: the time step is off by %.2f ms at most, %.2f on average (one tick: %.2f, %.2f)",
              lim[l], lim[l] / 1.44, wb, mb, wa, ma);
        long ta = 0, tb = 0;
        for (int i = 1; i < N; i++) { ta += a.ticks[i]; tb += b.ticks[i]; }
        CHECK(fabs(tb / b.hz - (b.start[N - 1] - b.start[0]) / 1000.0) < 0.005 &&
              fabs(ta / a.hz - (a.start[N - 1] - a.start[0]) / 1000.0) < 0.02, "limit %d: game time keeps real time", lim[l]);
        /* around the limit */
        play(&b, lim[l], 1, frame, frame * 0.3);
        CHECK((b.start[N - 1] - b.start[0]) / (N - 1) > frame - 0.01, "limit %d around the limit: never faster than it", lim[l]);
    }
    if (fails) { fprintf(stderr, "%d check(s) failed\n", fails); return 1; }
    puts("test_tick_fine: ok");
    return 0;
}
