/* look_zoom.h: the mouse goes as far on the screen zoomed as not, at every zoom, FOV setting, window and in split
 * screen; the option's percentage; nothing changed without a zoom; and the same up and down with every weapon. */
#include <stdio.h>
#include "fov.h"
#include "look_zoom.h"
#include "pc_rates.h"
static int fails;
#define EXPECT(c) do { if (!(c)) { fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); fails++; } } while (0)
#define NEAR(a, b) do { const double a_ = (a), b_ = (b); if (!(fabs(a_ - b_) <= 5e-4)) { \
    fprintf(stderr, "FAIL %s:%d: %s = %.6f, not %.6f\n", __FILE__, __LINE__, #a, a_, b_); fails++; } } while (0)

/* how far on the screen (half its height = 1) a small turn of the mouse goes: the game's angle divided by the zoom,
 * in a camera whose FOV is the game's over the zoom, a narrow window's rule and the FOV setting after it (camera.cpp) */
static double travel(double z, double full, double aspect, double setting, double m)
{
    const double fov = fov_apply(fov_narrow(full / z, aspect), fov_scale(fov_setting(setting)));
    return m / z / tan(fov * 0.5 * FOV_DEG);
}

int main(void)
{
    /* no zoom, or no number a scope has: exactly 1, whatever the option */
    const float none[] = { 1.0f, 1.001f, 0.0f, -2.0f, NAN, INFINITY, -INFINITY, 65.0f };
    for (unsigned i = 0; i < sizeof none / sizeof *none; i++) {
        EXPECT(look_zoom_match(none[i], 28.125f) == 1.0f);
        EXPECT(look_zoom_factor(none[i], 28.125f, 50) == 1.0f);
        EXPECT(look_zoom_factor(none[i], 14.0625f, 200) == 1.0f);
    }
    NEAR(look_zoom_match(2.0f, 28.125f), 0.93726);
    NEAR(look_zoom_match(2.5f, 28.125f), 0.93035);
    NEAR(look_zoom_match(3.0f, 28.125f), 0.92665);
    NEAR(look_zoom_match(9.0f, 28.125f), 0.91928);
    NEAR(look_zoom_match(2.0f, 31.25f), 0.92180);     /* 16:10 */
    NEAR(look_zoom_match(2.0f, 37.5f), 0.88477);      /* 4:3 */
    NEAR(look_zoom_match(2.0f, 14.0625f), 0.98479);   /* split screen */
    float last = 1.0f;
    for (float z = 1.01f; z <= 64.0f; z *= 1.05f) {
        const float m = look_zoom_match(z, 28.125f);
        EXPECT(m < last && m > 0.9183f);
        last = m;
    }
    EXPECT(look_zoom_match(2.0f, 0.0f) == look_zoom_match(2.0f, 5.0f));   /* clamped: no division by 0 */
    EXPECT(look_zoom_match(2.0f, 200.0f) == look_zoom_match(2.0f, 75.0f));

    /* the picture under the hand, zoomed against not: every window, FOV setting, and split screen */
    static const double zooms[] = { 1.5, 2.0, 2.5, 3.0, 9.0 }, aspects[] = { 4.0 / 3, 1.6, 16.0 / 9, 21.0 / 9, 32.0 / 9 },
                        settings[] = { 0.0, 70.0, 87.0, 120.0 };
    for (int z = 0; z < 5; z++)
        for (int s = 0; s < 4; s++) {
            for (int a = 0; a < 5; a++) {
                const double half = fov_narrow(FOV_GAME_V, aspects[a]) / 2;
                NEAR(travel(zooms[z], FOV_GAME_V, aspects[a], settings[s], look_zoom_match((float)zooms[z], (float)half)) /
                     travel(1.0, FOV_GAME_V, aspects[a], settings[s], 1.0), 1.0);
            }
            NEAR(travel(zooms[z], FOV_GAME_V / 2, 0.0, settings[s], look_zoom_match((float)zooms[z], 14.0625f)) /
                 travel(1.0, FOV_GAME_V / 2, 0.0, settings[s], 1.0), 1.0);
        }

    /* the option: 100 is the match itself, the others a multiple of it that comes in with the zoom */
    EXPECT(look_zoom_factor(2.0f, 28.125f, 100) == look_zoom_match(2.0f, 28.125f));
    NEAR(look_zoom_factor(2.0f, 28.125f, 150), 1.40589);
    NEAR(look_zoom_factor(9.0f, 28.125f, 50), 0.5 * 0.91928);
    NEAR(look_zoom_factor(1.25f, 28.125f, 200), 1.5 * look_zoom_match(1.25f, 28.125f));
    NEAR(look_zoom_factor(1.002f, 28.125f, 200), 1.0 + 0.004);   /* no jump as the zoom starts */
    NEAR(look_zoom_factor(1.4999f, 28.125f, 200), look_zoom_factor(1.5f, 28.125f, 200));

    EXPECT(look_zoom_percent("100") == 100 && look_zoom_percent("107") == 107 && look_zoom_percent("50") == 50);
    EXPECT(look_zoom_percent("1") == 25 && look_zoom_percent("25") == 25 && look_zoom_percent("300") == 300 && look_zoom_percent("999") == 300);
    EXPECT(look_zoom_percent("") == 100 && look_zoom_percent("x") == 100 && look_zoom_percent("0") == 100 && look_zoom_percent("-50") == 100);
    /* the weapon's aim pitch speed: none, or the M82's, leaves the mouse exactly as it was */
    const float same[] = { LOOK_PITCH_REF, 1.2217f, 0.0f, -1.0f, NAN, INFINITY };
    for (unsigned i = 0; i < sizeof same / sizeof *same; i++) EXPECT(look_pitch_equal(same[i]) == 1.0f);
    NEAR(look_pitch_equal(1.5708f), 0.77778);    /* hand grenade, 90 degrees/s */
    NEAR(look_pitch_equal(3.14159f), 0.38889);   /* empty hands, 180 */
    EXPECT(look_pitch_equal(0.1f) == 4.0f && look_pitch_equal(100.0f) == 0.25f);
    /* degrees per count up and down, against the 0.04365 left and right (pc_rates.h) */
    for (float v = 0.4f; v < 4.5f; v += 0.1f)
        NEAR(KZ_LOOK_PITCH_DEG_PER_COUNT * KZ_LOOK_PITCH_SCALE * v / LOOK_PITCH_REF * look_pitch_equal(v), KZ_LOOK_YAW_DEG_PER_COUNT);

    if (fails) return 1;
    puts("test_look_zoom: ok");
    return 0;
}
