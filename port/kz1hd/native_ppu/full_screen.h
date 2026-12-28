/*
 * The 2D drawing that covers the whole picture, told by the guest's return
 * addresses up the stack (hud.cpp, func_0005C498). It keeps the game's own
 * 0..1280 projection, which the frame stretches to the window; all other 2D is
 * widened around the 16:9 middle. Header-only, plain C, so a host test can
 * check it (tools/tests/test_full_screen.c).
 *
 *  - the screen effects, func_0029BDC8 and func_0029C030: the colours, the
 *    blend of the previous frame, film grain;
 *  - the HUD's damage overlays, one per side (four sites);
 *  - the menus' blur of the picture behind them. func_0004D6CC (pause, the
 *    status screen, Victory and Failed, through func_00273F00) and its sibling
 *    func_0004D138 (the confirmation and message dialogs, func_001E31E0; the
 *    character screen, func_0024DA00; the credits, func_00269878) copy the
 *    frame into a 640x360 target, blur it there and draw it back over the
 *    frame, each time from (0, 0) to the target's size. func_0026D0D0 does the
 *    same between a menu's two passes of widgets. Widened, the draw back put
 *    the whole blurred picture in the middle 16:9 part of a wider frame, with
 *    the sharp one left at both sides, and func_00273F00 then kept that as the
 *    menu's background (a 3440x1440 report, 2026-12-23: the blur over 74 % of
 *    the background, 16:9 over 21.5:9). func_0004CB60, the blur pass itself, is
 *    called from those two and draws to the 640x360 targets only.
 */
#ifndef KZ_FULL_SCREEN_H
#define KZ_FULL_SCREEN_H
#include <stdint.h>
#include "../edition.h"   /* KZ_GA */

/* How far up the stack to look: these are the 5th or 6th address. */
#define FULL_SCREEN_CHAIN 8

/* ch: the return addresses up the stack, nearest first; n of them. */
static inline int full_screen_chain(const uint32_t* ch, int n)
{
    for (int i = 0; i < n; i++) {
        const uint32_t a = ch[i];
        if (a >= KZ_GA(0x0029BDC8) && a < KZ_GA(0x0029C444)) return 1;   /* the screen effects */
        if (a == KZ_GA(0x004CD834) || a == KZ_GA(0x004CD90C) || a == KZ_GA(0x004CD9D4) || a == KZ_GA(0x004CE4BC))
            return 1;                                                    /* the damage overlays */
        if (a >= KZ_GA(0x0004D138) && a < KZ_GA(0x0004DD14)) return 1;   /* func_0004D138, func_0004D6CC */
        if (a >= KZ_GA(0x0026D0D0) && a < KZ_GA(0x0026D6C4)) return 1;   /* func_0026D0D0 */
    }
    return 0;
}
#endif
