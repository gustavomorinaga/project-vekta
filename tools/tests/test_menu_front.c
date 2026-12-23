/* What the mouse drives in the menus (port/kz1hd/menu_front.h): only what is in front. Under the pause menu's "Quit
 * this game?" hover moved the list behind the dialog (seen 2026-12-23 on Windows), because only a click asked whether
 * a dialog was open. */
#include <stdio.h>
#include "menu_front.h"

static uint8_t mem[0x1000];
static void be32(uint32_t ea, uint32_t v) { mem[ea] = v >> 24; mem[ea + 1] = v >> 16; mem[ea + 2] = v >> 8; mem[ea + 3] = v; }

int main(void)
{
    int fails = 0;
#define EXPECT(c, what) do { if (!(c)) { fprintf(stderr, "FAIL: %s\n", what); fails++; } else printf("ok   %s\n", what); } while (0)
    enum { MENU = 0x100, DLG = 0x600 };
    EXPECT(menu_front_now(mem, 0, 0) == MENU_FRONT_MENU, "no menu object");
    EXPECT(menu_front_now(mem, MENU, 0) == MENU_FRONT_MENU, "the pause menu alone");

    /* DialogBox: "Quit this game?" with Quit and Cancel */
    be32(MENU + MENU_DIALOG, DLG);
    be32(DLG + DIALOG_ANSWER, DIALOG_NO_ANSWER);
    be32(DLG + DIALOG_BUTTONS, 2);
    EXPECT(menu_front_now(mem, MENU, 1) == MENU_FRONT_DIALOG, "a dialog waiting for an answer");
    be32(DLG + DIALOG_ANSWER, 201);
    EXPECT(menu_front_now(mem, MENU, 1) == MENU_FRONT_WAIT, "answered: a second click changes nothing");
    be32(DLG + DIALOG_ANSWER, DIALOG_NO_ANSWER);
    mem[DLG + DIALOG_CLOSING] = 1;
    EXPECT(menu_front_now(mem, MENU, 1) == MENU_FRONT_WAIT, "closing: no answer may be written (the close would never end)");

    /* DialogBoxOnTimer without buttons, DialogBoxOnHold while saving, and the invisible hold (no dialog object) */
    mem[DLG + DIALOG_CLOSING] = 0;
    be32(DLG + DIALOG_BUTTONS, 0);
    EXPECT(menu_front_now(mem, MENU, 1) == MENU_FRONT_WAIT, "a notice with no button");
    be32(MENU + MENU_DIALOG, 0);
    EXPECT(menu_front_now(mem, MENU, 1) == MENU_FRONT_WAIT, "an invisible wait: the menu shown is not driven");
    EXPECT(menu_front_now(mem, 0, 1) == MENU_FRONT_WAIT, "a wait with no menu object");

    /* a dialog object left between two dialogs, with none running: the pad drives the menu, so does the mouse */
    be32(MENU + MENU_DIALOG, DLG);
    EXPECT(menu_front_now(mem, MENU, 0) == MENU_FRONT_MENU, "a dialog object with no dialog running");

    /* text entry and the button remap hold the pad */
    be32(MENU + MENU_FOCUS, 0x900);
    EXPECT(menu_front_now(mem, MENU, 0) == MENU_FRONT_WIDGET, "a widget that holds the pad");
    be32(DLG + DIALOG_BUTTONS, 1);
    EXPECT(menu_front_now(mem, MENU, 1) == MENU_FRONT_DIALOG, "a dialog over such a widget");
    if (fails) return 1;
    puts("test_menu_front: ok");
    return 0;
}
