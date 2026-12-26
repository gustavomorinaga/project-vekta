/* Which 2D drawing covers the whole picture (port/kz1hd/native_ppu/full_screen.h). On a screen wider than 16:9 the
 * rest of the 2D is widened around the 16:9 middle; the menus' blur of the picture behind them was too, so the pause
 * menu's background was blurred in the middle only, with sharp strips at both sides. The chains are the return
 * addresses up the guest stack: the first four of a blit as [kz-ortho-chain] logs them (KZ_CAM_LOG=1), then the
 * return addresses of the calls named. */
#include <stdio.h>
#include "full_screen.h"

#define BLIT 0x00058548, 0x00055174, 0x000547D0, 0x0004C4B8   /* up to func_0004BF70, the textured quad */
static int fails;
static void expect(const char* what, const uint32_t* ch, int n, int want)
{
    if (full_screen_chain(ch, n) != want) { fprintf(stderr, "FAIL: %s: expected %d\n", what, want); fails++; }
}
#define CHAIN(what, want, ...) \
    do { const uint32_t ch[] = { __VA_ARGS__ }; expect(what, ch, (int)(sizeof ch / sizeof *ch), want); } while (0)

int main(void)
{
    /* the blur drawn back over the frame */
    CHAIN("pause, Victory, Failed: func_0004D6CC's last blit", 1, BLIT, 0x0004DCE4, 0x00273FC4);
    CHAIN("a dialog: func_0004D138's last blit", 1, BLIT, 0x0004D694, 0x001E3304);
    CHAIN("the character screen", 1, BLIT, 0x0004D694, 0x0024DAD4);
    CHAIN("the credits", 1, BLIT, 0x0004D694, 0x00269954);
    CHAIN("between a menu's widgets, 1st", 1, BLIT, 0x0026D64C, 0x0026E258, 0x0026EBD4, 0x0024BAA0);
    CHAIN("between a menu's widgets, 3rd", 1, BLIT, 0x0026D66C, 0x0026E258, 0x0026EBD4, 0x0024BAA0);
    /* as before */
    CHAIN("the blend of the previous frame", 1, BLIT, 0x0004CB58, 0x0029C088, 0x0021B85C, 0x00010820);
    CHAIN("film grain", 1, 0x00058548, 0x00055174, 0x000547D0, 0x00044404, 0x000446F8, 0x0029C390, 0x0021B85C, 0x00010820);
    CHAIN("a damage overlay", 1, 0x00058548, 0x00055174, 0x000547D0, 0x00044404, 0x004CD834, 0x002270E0, 0x0021B934, 0x00010820);
    /* the 2D that keeps its shape in the middle */
    CHAIN("a menu's quad", 0, 0x00058548, 0x00055174, 0x000547D0, 0x00044404, 0x000446F8, 0x0026E1CC, 0x0026EBD4, 0x0024BAA0);
    CHAIN("a list's quad", 0, 0x00058548, 0x00055174, 0x000547D0, 0x00044404, 0x000447C8, 0x002CB2C0, 0x00252DB4, 0x0026DEC0);
    CHAIN("a movie's quad", 0, 0x00058548, 0x00055174, 0x000547D0, 0x00044404, 0x000446F8, 0x002793A0, 0x00215A9C, 0x002AC17C);
    CHAIN("the HUD's text", 0, 0x00058548, 0x00055174, 0x000501BC, 0x0005052C, 0x00048D20, 0x00044158, 0x004C8E2C, 0x004CE068);
    CHAIN("no chain", 0, 0);
    /* the functions next to the blur's are not in it */
    CHAIN("func_0004DD18, the sprint's field", 0, BLIT, 0x0004E3F4);
    CHAIN("func_0026D6F0, a menu's drawing", 0, 0x0026E258);
    if (fails) return 1;
    puts("test_full_screen: ok");
    return 0;
}
