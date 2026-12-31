/* focus_pause.h: one pause for each time the focus goes, none for a blink, none before the window had it. */
#include <stdio.h>
#include "focus_pause.h"
static int fails;
#define EXPECT(c) do { if (!(c)) { fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); fails++; } } while (0)
int main(void)
{
    struct focus_pause f = { 0, 0, 0 };
    for (long long t = 0; t < 1000; t += 16) EXPECT(focus_pause_step(&f, 1, 0, t) == -1);   /* never had it */
    EXPECT(focus_pause_step(&f, 1, 1, 1000) == -1);
    EXPECT(focus_pause_step(&f, 1, 0, 1016) == -1);   /* a blink: a mode change */
    EXPECT(focus_pause_step(&f, 1, 0, 1200) == -1);
    EXPECT(focus_pause_step(&f, 1, 1, 1216) == -1);
    int set = 0, clear = 0;
    for (long long t = 2000; t < 5000; t += 16) {     /* away: once, and it stays set */
        const int r = focus_pause_step(&f, 1, 0, t);
        set += r == 1; clear += r == 0;
        EXPECT(r != 1 || t >= 2000 + KZ_FOCUS_AWAY_MS);
    }
    EXPECT(set == 1 && clear == 0);
    EXPECT(focus_pause_step(&f, 1, 1, 5000) == 0);    /* back: cleared once */
    EXPECT(focus_pause_step(&f, 1, 1, 5016) == -1);
    EXPECT(focus_pause_step(&f, 1, 0, 6000) == -1 && focus_pause_step(&f, 1, 0, 6300) == 1);   /* again */
    EXPECT(focus_pause_step(&f, 0, 0, 6316) == 0);    /* turned off meanwhile */
    for (long long t = 7000; t < 9000; t += 16) EXPECT(focus_pause_step(&f, 0, (t / 500) & 1, t) == -1);   /* off */
    if (fails) return 1;
    puts("test_focus_pause: ok");
    return 0;
}
