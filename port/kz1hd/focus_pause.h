/* ENHANCEMENT: Pause in Background (focus_pause in kz1hd_pc.ini, off by default). When the window loses the focus
 * the game opens its own pause menu, as it does when the PS3's system menu comes up: RunSession (0x1087C) asks for
 * the menu once when the byte 0x7E31A8 is set, which the game's system callback (func_00067F70) sets on
 * CELL_SYSUTIL_SYSTEM_MENU_OPEN and clears on its CLOSE. The port sets it when the focus goes and clears it when it
 * comes back; the menu stays until the player closes it. In a menu, a movie or a load nothing asks for a pause, so
 * nothing happens there unless the focus is still away when play starts.
 *
 * Plain C, no SDL: tools/tests/test_focus_pause.c. */
#ifndef KZ_FOCUS_PAUSE_H
#define KZ_FOCUS_PAUSE_H

#define KZ_SYSTEM_MENU_OPEN 0x007E31A8u   /* u8, bss: the same address in the European edition */
/* The focus must be away this long: a display mode change takes it for a moment. */
#define KZ_FOCUS_AWAY_MS 250

struct focus_pause { int had, raised; long long away; };

/* One frame at now (ms): 1 set the byte, 0 clear it, -1 leave it. The window must have had the focus once: a game
 * started behind another window, or without one, is not paused. */
static inline int focus_pause_step(struct focus_pause* f, int on, int focused, long long now)
{
    if (focused) { f->had = 1; f->away = 0; }
    else if (!f->away) f->away = now ? now : 1;
    if (f->raised && (focused || !on)) { f->raised = 0; return 0; }
    if (on && !focused && f->had && !f->raised && now - f->away >= KZ_FOCUS_AWAY_MS) { f->raised = 1; return 1; }
    return -1;
}

#endif
