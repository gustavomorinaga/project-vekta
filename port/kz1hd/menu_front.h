/*
 * What is in front in the game's menus, so the mouse drives only that
 * (pcoptions.cpp, menu_mouse). Header-only, plain C, so a host test can check
 * it (tools/tests/test_menu_front.c).
 *
 * The game draws its dialogs over a menu that stays shown: the pause menu's
 * list keeps +0x38 = 1.0 and +0x41 = 1 (menu_box.h) under "Quit this game?".
 * The pad cannot move that list, because each of these natives of the menu
 * object runs a loop of its own inside the script's call, and the menu reads
 * no input until it returns:
 *   DialogBox                 func_00272670   buttons
 *   DialogBoxOnTimer          func_00273114   closes by itself, with or without buttons
 *   DialogBoxOnHold           func_00273140   a notice while a save or load runs
 *   InvisibleDialogBoxOnHold  func_00273588   the same wait with nothing drawn
 *   EndDialogBoxScope         func_002722F0   the closing animation
 * The mouse writes the list's selection itself, so it has to stop by itself.
 * menu_mouse counts the natives running (`blocking`). The dialog object at
 * menu +0x19C is not the test for that: a script may leave it there between
 * two dialogs (BeginDialogBoxScope).
 *
 * The dialog: +0x34 is 0 while it takes an answer and 1 while it only shows
 * or closes, +0x58 the answer (-2: none yet), +0x120 the number of buttons.
 * func_001E2A70 ends the closing animation by a timeout that counts only
 * while there is no answer, so an answer written while it closes would keep
 * EndDialogBoxScope waiting for good: a click counts only while +0x34 is 0.
 *
 * A widget can also take the pad for itself: text entry (func_00265C00) and
 * the button remap (func_002524A4) put themselves at menu +0xAC, and the menu
 * (func_00270874) then sends them every press and keeps none for its lists.
 */
#ifndef KZ_MENU_FRONT_H
#define KZ_MENU_FRONT_H
#include <stdint.h>

#define MENU_CURRENT      0x012D330Cu   /* the running menu object, 0 with none */
#define MENU_FOCUS        0xACu         /* the widget that holds the pad, or 0 */
#define MENU_DIALOG       0x19Cu        /* the dialog object, or 0 */
#define DIALOG_CLOSING    0x34u         /* a byte */
#define DIALOG_ANSWER     0x58u
#define DIALOG_NO_ANSWER  0xFFFFFFFEu   /* -2 */
#define DIALOG_BUTTONS    0x120u

enum menu_front {
    MENU_FRONT_MENU,     /* the lists and selections */
    MENU_FRONT_WIDGET,   /* a widget that holds the pad: presses go to it, no list moves */
    MENU_FRONT_DIALOG,   /* a dialog waiting for an answer: its buttons only */
    MENU_FRONT_WAIT      /* a notice, or a dialog opening or closing: nothing to press */
};

static inline uint32_t menu_front_be32(const uint8_t* p)
{
    return (uint32_t)p[0] << 24 | (uint32_t)p[1] << 16 | (uint32_t)p[2] << 8 | p[3];
}

/* mem: the guest memory (big-endian); menu: the word at MENU_CURRENT;
 * blocking: how many of the natives above are running. */
static inline enum menu_front menu_front_now(const uint8_t* mem, uint32_t menu, int blocking)
{
    if (blocking > 0) {
        const uint32_t dlg = menu ? menu_front_be32(mem + menu + MENU_DIALOG) : 0;
        return dlg && mem[dlg + DIALOG_CLOSING] == 0 && menu_front_be32(mem + dlg + DIALOG_ANSWER) == DIALOG_NO_ANSWER
                   && menu_front_be32(mem + dlg + DIALOG_BUTTONS) != 0 ? MENU_FRONT_DIALOG : MENU_FRONT_WAIT;
    }
    return menu && menu_front_be32(mem + menu + MENU_FOCUS) ? MENU_FRONT_WIDGET : MENU_FRONT_MENU;
}
#endif
