/* Patch 2123: what a swapchain says about exclusive fullscreen (rsx_vk_fse.h). SDL's flag values are written out, so
 * the test needs no SDL. */
#include <assert.h>
#include <stdio.h>
#include "rsx_vk_fse.h"

#define FULL    0x00000001u   /* SDL_WINDOW_FULLSCREEN */
#define DESKTOP 0x00001001u   /* SDL_WINDOW_FULLSCREEN_DESKTOP */
#define OTHER   0x10002224u   /* Vulkan, high DPI, shown, resizable, input focus */

static int pick(const char* env, unsigned flags, int supported, int monitor, int lost)
{
    const rsx_vk_fse_in in = { env, flags | OTHER, FULL, DESKTOP, supported, monitor, lost };
    return rsx_vk_fse_pick(&in);
}

int main(void)
{
    /* borderless (#246) and a window: only the program may ask */
    assert(pick(NULL, DESKTOP, 1, 1, 0) == RSX_VK_FSE_APP);
    assert(pick(NULL, 0, 1, 1, 0) == RSX_VK_FSE_APP);
    assert(pick("", DESKTOP, 1, 1, 0) == RSX_VK_FSE_APP);

    /* fullscreen: the driver's, whatever else is true */
    assert(pick(NULL, FULL, 1, 1, 0) == RSX_VK_FSE_DRIVER);
    assert(pick(NULL, FULL, 1, 1, 1) == RSX_VK_FSE_DRIVER);
    assert(pick("refuse", FULL, 1, 1, 0) == RSX_VK_FSE_DRIVER);

    /* a driver that failed a present for it, or no monitor to name: refused */
    assert(pick(NULL, DESKTOP, 1, 1, 1) == RSX_VK_FSE_REFUSE);
    assert(pick(NULL, DESKTOP, 1, 0, 0) == RSX_VK_FSE_REFUSE);

    /* the specification forbids APPLICATION_CONTROLLED where the surface cannot be exclusive */
    assert(pick(NULL, DESKTOP, 0, 1, 0) == RSX_VK_FSE_DRIVER);

    /* the switch */
    assert(pick("driver", DESKTOP, 1, 1, 1) == RSX_VK_FSE_DRIVER);
    assert(pick("refuse", DESKTOP, 1, 1, 0) == RSX_VK_FSE_REFUSE);
    puts("test_vk_fse: ok");
    return 0;
}
