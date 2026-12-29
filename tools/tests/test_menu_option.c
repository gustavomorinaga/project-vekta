/* The parts of an option row under the mouse (port/kz1hd/menu_option.h): a click changes a value only on its two
 * arrows, and the wheel moves a slider under the pointer or else the list, without a list's scrolling ever changing a
 * slider it passes. The row is made up; the
 * gap (8) and the arrow's width (11) are the game's. */
#include <stdio.h>
#include "menu_option.h"

int main(void)
{
    int fails = 0;
#define EXPECT(c, what) do { if (!(c)) { fprintf(stderr, "FAIL: %s\n", what); fails++; } else printf("ok   %s\n", what); } while (0)
    /* A row from 60 to 450, values 80 wide: at the right edge, the column is 370..450. */
#define AT(x, align) menu_arrow_at(x, 60, 450, 80, align, 8, 11)
    EXPECT(AT(355, 1) == -1 && AT(351, 1) == -1 && AT(361.9f, 1) == -1, "the left arrow (351..362): back");
    EXPECT(AT(460, 1) == 1 && AT(458, 1) == 1 && AT(468.9f, 1) == 1, "the right arrow (458..469), past the row's side: on");
    EXPECT(AT(410, 1) == 0 && AT(370, 1) == 0 && AT(449, 1) == 0, "the value between them: nothing");
    EXPECT(AT(100, 1) == 0 && AT(300, 1) == 0, "the title and the space after it: nothing");
    EXPECT(AT(344, 1) == 0 && AT(476, 1) == 0, "beyond the arrows and their margin: nothing");
    EXPECT(AT(50, -1) == -1 && AT(150, -1) == 1 && AT(100, -1) == 0, "no title, at the left");
    EXPECT(AT(205, 0) == -1 && AT(305, 0) == 1 && AT(255, 0) == 0, "no title, in the middle");

    EXPECT(menu_wheel_moves(1, 1, 1, 100000, 0) == MENU_WHEEL_SLIDER, "on a slider: the slider");
    EXPECT(menu_wheel_moves(0, 1, 1, 100000, 0) == MENU_WHEEL_LIST, "on another option of a long list: the list");
    EXPECT(menu_wheel_moves(0, 0, 1, 100000, 0) == MENU_WHEEL_LIST, "beside a long list's options: the list");
    EXPECT(menu_wheel_moves(1, 1, 1, 60, 3) == MENU_WHEEL_LIST, "a slider that the same turn brought under the pointer: still the list");
    EXPECT(menu_wheel_moves(1, 1, 1, MENU_WHEEL_GESTURE_MS, 0) == MENU_WHEEL_SLIDER, "after a pause: the slider");
    EXPECT(menu_wheel_moves(1, 1, 1, 60, 40) == MENU_WHEEL_SLIDER, "the pointer moved onto a slider: the slider at once");
    EXPECT(menu_wheel_moves(1, 1, 0, 0, 0) == MENU_WHEEL_SLIDER, "a slider in a short list: the slider");
    EXPECT(menu_wheel_moves(0, 1, 0, 100000, 0) == MENU_WHEEL_NOTHING, "a value in a short list: left alone");
    EXPECT(menu_wheel_moves(0, 0, 0, 100000, 0) == MENU_WHEEL_KEYS, "no option: the menu's keys");
    if (fails) return 1;
    puts("test_menu_option: ok");
    return 0;
}
