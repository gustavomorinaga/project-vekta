/*
 * The debug switches that change what the player can do, and the scripted
 * inputs (a run driven by a control script is not the player's): with any of
 * them on, no trophy is stored (trophies.cpp; docs/dev/trophies.md, "Debug
 * options that block trophies").
 *
 * One rule for "on", shared by the code that turns a switch's feature on and
 * by the trophy block, so the two never disagree: set and not empty. Before
 * 0.8.2, KZ_DEBUG_MENU= and KZ_UNLOCK_LEVELS= (set, empty) turned the debug
 * menu or every level on in stubs.cpp, while the block (non-empty only) let
 * the session store trophies. Header-only so a host test can check it
 * (tools/tests/test_debug_switches.c).
 */
#ifndef KZ_DEBUG_SWITCHES_H
#define KZ_DEBUG_SWITCHES_H
#include <stddef.h>

/* A switch's value: on when set and not empty */
static inline int kz_switch_on(const char* v) { return v && *v; }

static const char* const kz_blocking_switches[] = {
    "KZ_UNLOCK_LEVELS", "KZ_DEBUG_MENU", "KZ_DEBUG_GOD", "KZ_DEBUG_GIVE", "KZ_POKE",
    "PAD_SCRIPT", "PAD_FILE", "PAD_STICK", "PAD_STICK_FILE", "PAD_SWEEP", "PAD_AUTOPRESS",
    "PAD_VIRTUAL_FILE", "PAD_MOUSE_FAKE", "PAD_MOUSE_POS", "PAD_MOUSE_POS_FILE", "KZ_ROUTE_PLAY",
};

/* The first blocking switch that is on, or NULL; get is getenv (a stand-in in the host test) */
static inline const char* kz_blocking_switch(const char* (*get)(const char*))
{
    for (size_t i = 0; i < sizeof kz_blocking_switches / sizeof kz_blocking_switches[0]; i++)
        if (kz_switch_on(get(kz_blocking_switches[i]))) return kz_blocking_switches[i];
    return NULL;
}
#endif
