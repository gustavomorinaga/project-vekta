/* Patch 2125 (#323): when the mouse pointer shows over the window (libs/video/rsx_vk_pointer.h). */
#include <assert.h>
#include <stdio.h>
#include "rsx_vk_pointer.h"

int main(void)
{
    rsx_vk_pointer p = {0};
#define AT(ms, captured, mouse, pad) rsx_vk_pointer_shows(&p, captured, mouse, pad, 100000u + (ms), 3000)
    /* The start (logos, the opening movie): hidden until the mouse is used, then for 3 s. */
    assert(!AT(0, 0, 0, 0));
    assert(!AT(1000, 0, 0, 0));
    assert(AT(2000, 0, 1, 0));
    assert(AT(4900, 0, 0, 0));
    assert(!AT(5000, 0, 0, 0));
    assert(AT(6000, 0, 1, 0));
    assert(AT(8000, 0, 1, 0));    /* still in use: the 3 s start again */
    assert(AT(10900, 0, 0, 0));
    /* A controller takes over: gone at once. The mouse brings it back, and the controller still
     * counted as the last device does not hide it again. */
    assert(!AT(10910, 0, 0, 1));
    assert(AT(12000, 0, 1, 1));
    assert(AT(12010, 0, 0, 1));
    /* Play captures the mouse: never shown, whatever moves. */
    assert(!AT(13000, 1, 1, 0));
    /* A cutscene frees it: SDL's own move back is not the player's hand. */
    assert(!AT(14000, 0, 0, 0));
    assert(!AT(14050, 0, 1, 0));
    assert(!AT(14150, 0, 0, 0));
    assert(AT(14300, 0, 1, 0));
    /* 0: as before, always shown while free. */
    assert(rsx_vk_pointer_shows(&p, 0, 0, 1, 200000, 0) == 1);
    assert(rsx_vk_pointer_shows(&p, 1, 0, 1, 200000, 0) == 0);
    puts("pointer: ok");
    return 0;
}
