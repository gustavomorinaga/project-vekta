/* The damage flash's strength (port/kz1hd/damage_flash.h): at 100 % the game's own bits, at 0 % the grade without the
 * flash, in between a straight blend; only the grade's words are touched (not the grain's inputs beside them); the
 * HUD's edge marks are found by their four call sites, cut to 1 before they are scaled, and never under 20 %, since
 * they also say where the hit came from. */
#include <stdio.h>
#include <string.h>
#include "damage_flash.h"

static int fails;
#define EXPECT(c, what) do { if (!(c)) { fprintf(stderr, "FAIL: %s\n", what); fails++; } else printf("ok   %s\n", what); } while (0)
static int same(float a, float b) { return !memcmp(&a, &b, sizeof a); }
static int near(double a, double b) { const double d = a - b; return d < 1e-6 && d > -1e-6; }

int main(void)
{
    EXPECT(same(kz_flash_blend(0.3f, 2.0f, 100), 2.0f), "100 %: the game's flash, bit for bit");
    EXPECT(same(kz_flash_blend(0.3f, 2.0f, 0), 0.3f), "0 %: the grade without the flash, bit for bit");
    EXPECT(near(kz_flash_blend(1.0f, 2.0f, 50), 1.5), "50 %: half way");
    EXPECT(near(kz_flash_blend(1.0f, 0.0f, 30), 0.7), "a value the flash lowers blends down");
    int prev_ok = 1; float prev = -1;
    for (int p = 0; p <= 100; p += 10) { const float v = kz_flash_blend(0.25f, 1.0f, p); prev_ok &= v > prev; prev = v; }
    EXPECT(prev_ok, "every step is brighter than the one before");

    int n = 0;
    for (int i = -1; i < 20; i++) n += kz_flash_is_grade(i);
    EXPECT(n == 12, "twelve words: contrast, brightness, mix and three colours");
    EXPECT(kz_flash_is_grade(0) && kz_flash_is_grade(1) && kz_flash_is_grade(2) && !kz_flash_is_grade(3), "+0x1B0..+0x1B8");
    EXPECT(kz_flash_is_grade(4) && kz_flash_is_grade(14) && !kz_flash_is_grade(15), "+0x1C0..+0x1E8, no padding");
    EXPECT(!kz_flash_is_grade(16) && !kz_flash_is_grade(17), "+0x1F0 and up, the grain's, left alone");

    EXPECT(kz_flash_mark_site(KZ_GA(0x004CE47C)) && kz_flash_mark_site(KZ_GA(0x004CD788)) &&
           kz_flash_mark_site(KZ_GA(0x004CD858)) && kz_flash_mark_site(KZ_GA(0x004CD930)), "the four edge marks");
    EXPECT(!kz_flash_mark_site(0x004CDB38) && !kz_flash_mark_site(0) && !kz_flash_mark_site(KZ_GA_NONE), "no other colour of the HUD");
    EXPECT(kz_flash_mark_alpha(1.5, 100) == 1.5, "100 %: the mark's alpha as the game gave it");
    EXPECT(near(kz_flash_mark_alpha(1.5, 50), 0.5), "50 %: half of what the game draws (1.5 is drawn as 1)");
    EXPECT(near(kz_flash_mark_alpha(0.4, 50), 0.2), "50 % of a fading mark");
    EXPECT(near(kz_flash_mark_alpha(1.0, 0), 0.2) && near(kz_flash_mark_alpha(1.0, 10), 0.2), "never under 20 %");
    EXPECT(kz_flash_mark_alpha(0.0, 0) == 0.0, "a mark that is off stays off");
    if (fails) return 1;
    puts("test_damage_flash: ok");
    return 0;
}
