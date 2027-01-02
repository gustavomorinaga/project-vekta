/* Patch 4029, pad_deadzone.h: a stick reads centred up to the zone, starts from the game's own zone at its edge and
 * still reaches full tilt, in the same direction; a trigger's press point only moves up.
 * Built by test_pad_deadzone.sh against the patched tree. */
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include "pad_deadzone.h"

static int fails;
static void check(int ok, const char* what)
{
    printf("%s %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok) fails++;
}

static int stick(int pct, int x, int y, int wx, int wy, int tol)
{
    int gx = x, gy = y;
    pad_dz_stick(&gx, &gy, pct);
    const int ok = abs(gx - wx) <= tol && abs(gy - wy) <= tol;
    if (!ok) printf("     %d %%: (%d, %d) -> (%d, %d), want (%d, %d)\n", pct, x, y, gx, gy, wx, wy);
    return ok;
}

int main(void)
{
    check(stick(0, 1, -1, 1, -1, 0) && stick(0, 6000, -32768, 6000, -32768, 0), "off: nothing changes");
    check(stick(20, 0, 0, 0, 0, 0) && stick(20, 6000, 0, 0, 0, 0) && stick(20, 0, -6553, 0, 0, 0), "20 %: centred inside the zone");
    check(stick(20, 4700, 4700, 3160, 3160, 2) && stick(20, 4600, 4600, 0, 0, 0), "20 %: the zone is round");
    check(stick(20, 6600, 0, 4418, 0, 2), "20 %: just outside, the game's own zone");
    check(stick(20, 32767, 0, 32767, 0, 0) && stick(20, -32768, 0, -32768, 0, 0) && stick(20, 32767, 32767, 32767, 32767, 0),
          "20 %: full tilt stays full, also in the corner");
    check(stick(30, 12000, 9000, 8615, 6461, 2), "30 %: the same direction");

    static const int pcts[] = { 14, 15, 20, 25, 30, 35, 40, 60 };
    for (unsigned k = 0; k < sizeof pcts / sizeof *pcts; k++) {
        const int pct = pcts[k];
        const double zone = pct / 100.0;
        int prev = 0, ok = 1;
        for (int i = 1; i <= 1000; i++) {
            const int in = (int)lround(32767.0 * (zone + (1.0 - zone) * i / 1000.0));
            int x = in, y = 0;
            pad_dz_stick(&x, &y, pct);
            if (x < prev || x > in || y) ok = 0;
            if (i == 1 && (x < 32767 * PAD_DZ_GAME - 1 || x > 32767 * (PAD_DZ_GAME + 0.002))) ok = 0;
            if (i == 1000 && x != in) ok = 0;
            prev = x;
        }
        char what[96];
        snprintf(what, sizeof what, "%d %%: from the game's zone to full tilt, never falling, never more than the stick", pct);
        check(ok, what);
    }

    check(pad_dz_stick_pct(0) == 0 && pad_dz_stick_pct(13) == 0 && pad_dz_stick_pct(-5) == 0 && pad_dz_stick_pct(14) == 14 &&
          pad_dz_stick_pct(99) == 60, "stick percent: off below 14, 60 at most");
    check(pad_dz_trigger_pct(0) == 0 && pad_dz_trigger_pct(9) == 0 && pad_dz_trigger_pct(-5) == 0 && pad_dz_trigger_pct(10) == 10 &&
          pad_dz_trigger_pct(100) == 90, "trigger percent: off below 10, 90 at most");
    check(pad_dz_trigger_min(0) == 3000 && pad_dz_trigger_min(30) == 9830 && pad_dz_trigger_min(50) == 16383, "the press point");
    int up = 1;
    for (int p = 10; p <= 90; p++) up &= pad_dz_trigger_min(p) > pad_dz_trigger_min(p == 10 ? 0 : p - 1);
    check(up, "the press point only moves up");
    printf("test_pad_deadzone: %s\n", fails ? "FAIL" : "ok");
    return fails != 0;
}
