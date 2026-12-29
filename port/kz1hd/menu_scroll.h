/*
 * Where a list longer than its box stands while the mouse drives it
 * (pcoptions.cpp, menu_mouse and list_box_update). Header-only, plain C, so a
 * host test can check it (tools/tests/test_menu_scroll.c).
 *
 * The game scrolls such a list in proportion to the selected row (its update,
 * func_00263118): the first row at the top, the last at the foot, so each
 * step of the selection moves the list. That suits the pad. With the mouse,
 * which selects the row under the pointer, it moved the whole list under a
 * pointer that crossed a few rows (players, 2026-12: "scrolls by itself").
 *
 * ENHANCEMENT: once the mouse picks a row the list is held where it stands,
 * and only the wheel moves it, a row at a time. The hold ends by itself when
 * the selection changes any other way (the pad, the keys, the script): the
 * game's own scroll goes on from there.
 */
#ifndef KZ_MENU_SCROLL_H
#define KZ_MENU_SCROLL_H
#include <stdint.h>

struct menu_scroll {
    uint32_t box;   /* the list held, 0: none */
    int sel;        /* the row the mouse left selected */
    float y;        /* the scroll held, in layout units */
};

/* How far the list scrolls in all; 0: it fits its box. */
static inline float menu_scroll_max(int rows, int row_h, float box_h)
{
    const float over = (float)rows * (float)row_h - box_h;
    return rows > 1 && row_h > 0 && over > 0.0f ? over : 0.0f;
}

/* The row drawn at y (from the box's top) with the list at `scroll`, or -1. */
static inline int menu_scroll_row(float y, float scroll, int rows, int row_h, float box_h)
{
    if (y < 0.0f || y >= box_h || row_h <= 0 || rows <= 0) return -1;
    const int r = (int)((y + scroll) / (float)row_h);
    return r >= 0 && r < rows ? r : -1;
}

/* Whether any of a row is inside the box (the pointer can be on a row cut at
 * its edge). */
static inline int menu_scroll_visible(int row, float scroll, int row_h, float box_h)
{
    const float top = (float)row * (float)row_h - scroll;
    return top + (float)row_h > 0.0f && top < box_h;
}

/* The scroll after `steps` rows of the wheel (> 0: down the list): whole rows
 * from the top, but never short of either end. */
static inline float menu_scroll_step(float scroll, int steps, int rows, int row_h, float box_h)
{
    const float max = menu_scroll_max(rows, row_h, box_h);
    if (max <= 0.0f || !steps) return max <= 0.0f ? 0.0f : scroll;
    const float at = scroll / (float)row_h;
    int line = (int)at;                                       /* the whole rows above the box */
    if (steps < 0 && at - (float)line > 0.01f) line++;        /* a row cut at the top: up shows it whole */
    const float y = (float)(line + steps) * (float)row_h;
    return y < 0.0f ? 0.0f : y > max ? max : y;
}

/* The scroll to use for this list now: 1 and *y while the mouse holds it, 0
 * (and the hold ends) when the selection is no longer the mouse's. */
static inline int menu_scroll_held(struct menu_scroll* s, uint32_t box, int sel, int rows, int row_h, float box_h, float* y)
{
    if (!s->box || s->box != box) return 0;
    const float max = menu_scroll_max(rows, row_h, box_h);
    if (sel != s->sel || max <= 0.0f || s->y > max || !menu_scroll_visible(sel, s->y, row_h, box_h)) {
        s->box = 0;
        return 0;
    }
    *y = s->y;
    return 1;
}

/* Whether the hold ends with this look at the mouse: back in play it does (the
 * next menu starts with the game's scroll), with the pointer out of the window
 * it does not: let go there, the list ran to the game's place for the row, up
 * to four rows away (Options > PC and the pause menu, 2026-12-28). */
static inline int menu_scroll_ends(int in_menus, int pointer_in_window)
{
    (void)pointer_in_window;
    return !in_menus;
}
#endif
