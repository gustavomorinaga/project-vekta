/*
 * Which part of an option row the mouse is on, and what its wheel moves
 * (pcoptions.cpp, menu_mouse). Header-only, plain C, so a host test can check
 * it (tools/tests/test_menu_option.c).
 *
 * A value that cycles (MenuAttributeEdit) is drawn between two arrows
 * (func_0025B480): the values' column is as wide as the widest label (+0x23C)
 * and stands at the right edge of the row when the option has a title, else
 * where the text's alignment (+0x80: -1 left, 0 middle, 1 right) puts it; an
 * arrow stands on each side of it, a gap away. The gap and the arrow's width
 * are constants of that function. All in the menus' layout units, across.
 *
 * ENHANCEMENT: a click changes such a value only on an arrow: the left one
 * goes back, the right one goes on. A click anywhere on the row went on, and
 * there was no way back.
 */
#ifndef KZ_MENU_OPTION_H
#define KZ_MENU_OPTION_H

#define MENU_ARROW_MARGIN 6.0f     /* taken past an arrow's outer side: it is small */
#define MENU_WHEEL_GESTURE_MS 1000 /* notches closer than this are one turn of the wheel */
#define MENU_WHEEL_STILL 8.0f      /* a hand on the wheel moves the pointer less than this */

/* -1 on the left arrow, 1 on the right one, 0 on neither. x0, x1: the row's
 * sides; width: the values' column. */
static inline int menu_arrow_at(float x, float x0, float x1, float width, int align, float gap, float arrow)
{
    const float left = align > 0 ? x1 - width : align < 0 ? x0 : (x0 + x1 - width) * 0.5f;
    const float right = left + width, reach = gap + arrow + MENU_ARROW_MARGIN;
    if (x >= left - reach && x < left) return -1;
    if (x >= right && x < right + reach) return 1;
    return 0;
}

enum menu_wheel {
    MENU_WHEEL_LIST,     /* scroll the list */
    MENU_WHEEL_SLIDER,   /* move the slider under the pointer */
    MENU_WHEEL_NOTHING,  /* an option of a list that does not scroll */
    MENU_WHEEL_KEYS      /* no option there: the menu's own keys */
};

/* What a notch of the wheel moves. slider: the pointer is on a slider in use;
 * option: on any option; scrolls: the list is longer than its box; since_ms,
 * dist: the time since the wheel last scrolled it, and how far the pointer
 * has gone from there. A turn that began on the list goes on with the list
 * when it brings a slider under the pointer, until the wheel rests or the
 * pointer is moved: else scrolling past one changed its value. */
static inline enum menu_wheel menu_wheel_moves(int slider, int option, int scrolls, long long since_ms, float dist)
{
    if (scrolls && (!slider || (since_ms < MENU_WHEEL_GESTURE_MS && dist < MENU_WHEEL_STILL))) return MENU_WHEEL_LIST;
    if (slider) return MENU_WHEEL_SLIDER;
    return option ? MENU_WHEEL_NOTHING : MENU_WHEEL_KEYS;
}
#endif
