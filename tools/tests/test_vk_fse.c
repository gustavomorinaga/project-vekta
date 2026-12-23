/* Patch 2123: which display modes refuse exclusive fullscreen (rsx_vk_fse.h). SDL's flag values are written out, so
 * the test needs no SDL. */
#include <assert.h>
#include <stdio.h>
#include "rsx_vk_fse.h"

#define FULL    0x00000001u   /* SDL_WINDOW_FULLSCREEN */
#define DESKTOP 0x00001001u   /* SDL_WINDOW_FULLSCREEN_DESKTOP */
#define OTHER   0x10002224u   /* Vulkan, high DPI, shown, resizable, input focus */

int main(void)
{
    assert(rsx_vk_fse_refuse(DESKTOP | OTHER, FULL, DESKTOP));   /* borderless: the bug of #246's comment */
    assert(rsx_vk_fse_refuse(OTHER, FULL, DESKTOP));             /* a window */
    assert(!rsx_vk_fse_refuse(FULL | OTHER, FULL, DESKTOP));     /* fullscreen: the driver's choice, as before */

    assert(rsx_vk_fse_asked(NULL));
    assert(rsx_vk_fse_asked(""));
    assert(rsx_vk_fse_asked("1"));
    assert(!rsx_vk_fse_asked("driver"));
    puts("test_vk_fse: ok");
    return 0;
}
