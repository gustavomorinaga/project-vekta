/* View Shake and Camera Bob (port/kz1hd/view_calm.h): the game's values untouched at 100 %, a strength that only ever
 * lessens the movement, and a bob correction that stays within its reach. */
#include <assert.h>
#include <stdio.h>
#include "view_calm.h"

static double s_of(double x) { return x * x * (3.0 - 2.0 * x); }

int main(void)
{
    /* the shake: the same bits at 100 %, never more than pct of the largest, never 0 while the game shakes */
    assert(view_calm_shake(1.7f, 100) == 1.7f && view_calm_shake(0.0f, 0) == 0.0f);
    assert(view_calm_shake(2.0f, 50) == 0.5f && fabsf(view_calm_shake(0.4f, 50) - 0.2f) < 1e-6f);
    assert(view_calm_shake(2.0f, 0) > 0.0f && view_calm_shake(2.0f, 0) < 1e-5f);

    /* a hit: what is left of the turn is pct of the game's, at every moment */
    for (int pct = 10; pct <= 100; pct += 10)
        for (double x = 0.0; x < 0.99; x += 0.01) {
            const double y = view_calm_hit_x(x, pct);
            assert(y >= 0.0 && y <= 0.999);
            assert(fabs((1.0 - s_of(y)) - (1.0 - s_of(x)) * pct / 100.0) < 4e-6);
        }
    assert(1.0 - s_of(view_calm_hit_x(0.0, 0)) < 4e-6);

    /* the bob: a run's swing (2.1 Hz, 0.069 units) at 60 and 144 frames a second, about a standing place */
    for (int fps = 60; fps <= 144; fps += 84) {
        struct view_calm_bob b = { { 0, 0, 0 }, 0 };
        double most = 0, off[3] = { 0, 0, 0 }, half[3];
        for (int i = 0; i < 10 * fps; i++) {
            const double t = (double)i / fps, p[3] = { 0.0, 0.0, 1.6 + 0.069 * sin(6.2831853 * 2.1 * t) };
            struct view_calm_bob c = b;
            view_calm_bob_step(&b, p, 1.0 / fps, 0, off);
            view_calm_bob_step(&c, p, 1.0 / fps, 50, half);
            assert(fabs(half[2] - off[2] / 2) < 1e-12);
            if (t > 4 && fabs(p[2] + off[2] - 1.6) > most) most = fabs(p[2] + off[2] - 1.6);
        }
        assert(most < 0.069 * 0.2);   /* less than a fifth of it is left */
        /* crouching: 0.7 units down at once; never further behind than the reach, and there in the end */
        for (int i = 0; i < 5 * fps; i++) {
            const double p[3] = { 0.0, 0.0, 0.9 };
            view_calm_bob_step(&b, p, 1.0 / fps, 0, off);
            assert(sqrt(off[0] * off[0] + off[1] * off[1] + off[2] * off[2]) <= VIEW_CALM_REACH + 1e-9);
        }
        assert(fabs(off[2]) < 1e-3);
        /* 100 %, and a paused game (dt 0): nothing moves */
        const double p[3] = { 0.0, 0.0, 0.95 };
        view_calm_bob_step(&b, p, 0.0, 100, off);
        assert(off[0] == 0 && off[1] == 0 && off[2] == 0);
    }
    printf("ok\n");
    return 0;
}
