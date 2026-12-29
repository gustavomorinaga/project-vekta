/* The list held under the mouse (port/kz1hd/menu_scroll.h): sweeping the pointer over a list longer than its box
 * selects the rows on screen and never moves the list; only the wheel does, by whole rows and never past an end; the
 * pad's next step gives the scroll back to the game. The sizes are the pause menu's PC page (10 rows of 30 shown). */
#include <stdio.h>
#include "menu_scroll.h"

int main(void)
{
    int fails = 0;
#define EXPECT(c, what) do { if (!(c)) { fprintf(stderr, "FAIL: %s\n", what); fails++; } else printf("ok   %s\n", what); } while (0)
    enum { N = 42, IH = 30 };
    const float H = 300.0f, MAX = N * IH - H;
    float y = -1.0f;
    EXPECT(menu_scroll_max(N, IH, H) == MAX, "a long list scrolls by what does not fit");
    EXPECT(menu_scroll_max(7, IH, H) == 0.0f && menu_scroll_max(10, IH, H) == 0.0f, "a list that fits does not scroll");

    /* The game's scroll with row 20 selected; the pointer crosses the box from top to foot and back. */
    const float start = MAX * 20 / (N - 1);
    struct menu_scroll s = { 0, 0, 0 };
    int steady = 1, seen = 0, last = -1;
    for (int i = 0; i < 600; i++) {
        const float py = i < 300 ? (float)i : (float)(599 - i);
        const float now = s.box ? s.y : start;
        const int r = menu_scroll_row(py, now, N, IH, H);
        if (r < 0) { steady = 0; break; }
        s = (struct menu_scroll){ 0x1000, r, now };
        if (!menu_scroll_held(&s, 0x1000, s.sel, N, IH, H, &y) || y != start) steady = 0;
        if (s.sel != last) { seen++; last = s.sel; }
    }
    EXPECT(steady, "the pointer from end to end: the list stands still");
    EXPECT(seen >= 18 && seen <= 21, "and only the rows on screen are selected");
    EXPECT(menu_scroll_row(-1, 0, N, IH, H) == -1 && menu_scroll_row(H, 0, N, IH, H) == -1, "outside the box: no row");
    EXPECT(menu_scroll_row(200, 0, 3, IH, H) == -1, "under a short list's last row: no row");

    /* The wheel. */
    EXPECT(menu_scroll_step(0, 1, N, IH, H) == 30, "one notch down: one row");
    EXPECT(menu_scroll_step(45, 1, N, IH, H) == 60, "from between two rows: down to a whole row");
    EXPECT(menu_scroll_step(45, -1, N, IH, H) == 30, "from between two rows: up to a whole row");
    EXPECT(menu_scroll_step(0, -1, N, IH, H) == 0, "at the top: stays");
    EXPECT(menu_scroll_step(MAX - 10, 3, N, IH, H) == MAX && menu_scroll_step(MAX, 1, N, IH, H) == MAX, "at the foot: stays");
    EXPECT(menu_scroll_step(0, 1, 7, IH, H) == 0, "a list that fits: no scroll");
    float a = 0; int n = 0;
    while (a < MAX && n < 100) { a = menu_scroll_step(a, 1, N, IH, H); n++; }
    EXPECT(n == N - 10, "the wheel reaches the last row, a row a notch");

    /* Giving the list back. */
    s = (struct menu_scroll){ 0x1000, 5, 60 };
    EXPECT(!menu_scroll_held(&s, 0x2000, 5, N, IH, H, &y) && s.box, "another list: not held, this one stays so");
    EXPECT(menu_scroll_held(&s, 0x1000, 5, N, IH, H, &y) && y == 60, "the mouse's row still selected: held");
    EXPECT(!menu_scroll_held(&s, 0x1000, 6, N, IH, H, &y), "the pad's step: the game's scroll again");
    EXPECT(!menu_scroll_held(&s, 0x1000, 5, N, IH, H, &y), "and it stays the game's");
    s = (struct menu_scroll){ 0x1000, 0, 60 };
    EXPECT(!menu_scroll_held(&s, 0x1000, 0, N, IH, H, &y), "a list made again with a row out of sight selected: let go");
    s = (struct menu_scroll){ 0x1000, 5, 60 };
    EXPECT(!menu_scroll_held(&s, 0x1000, 5, 8, IH, H, &y), "a list made again shorter than its box: let go");
    EXPECT(!menu_scroll_ends(1, 1) && !menu_scroll_ends(1, 0), "in the menus, the pointer in the window or out of it: held");
    EXPECT(menu_scroll_ends(0, 1) && menu_scroll_ends(0, 0), "back in play: let go");
    if (fails) return 1;
    puts("test_menu_scroll: ok");
    return 0;
}
