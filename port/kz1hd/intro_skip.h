/* KZ_SKIP_INTRO: unset (default; intro = on in kz1hd_pc.ini) the start-up screens play; 1 (intro = off) the opening
 * movie plays blank; 2 (intro = skip) the start-up screens end once the profile is loaded, so the health notice, the
 * logos and the movie never come.
 *
 * 1: which opens of Movies/Intro/Intro.avi play blank.
 *
 * The game opens that file from two places: at start-up, after the logos (MenuScript.Intro,
 * gGameSystem:PlayMovieNormalAspect), and from Extras > Game Intro (MenuScript.FrontEnd,
 * gMenu:PlayMovie). The option is for the first one only, so only the first open of the file
 * is blank; Extras plays the whole movie. With 2 the first open is Extras', so none is blank.
 * Pure functions for tools/tests/test_intro_skip.c. */
#ifndef KZ_INTRO_SKIP_H
#define KZ_INTRO_SKIP_H

#include <string.h>

enum { KZ_INTRO_PLAY, KZ_INTRO_NO_MOVIE, KZ_INTRO_SKIP };

/* KZ_SKIP_INTRO's value; any other than 2 is the movie alone, as before there was a 2. */
static inline int kz_intro_mode(const char* env)
{
    return !env ? KZ_INTRO_PLAY : strcmp(env, "2") ? KZ_INTRO_NO_MOVIE : KZ_INTRO_SKIP;
}

/* ENHANCEMENT: KZ_INTRO_SKIP, for the script of the start-up screens (MenuScript.Intro, the US and EU editions). Its
 * MemoryCardTest loads the profile (or makes the first one), asks about a full or missing card, and goes to the logos
 * with Continue; here Continue ends the script instead, as the end of the opening movie does.
 * Run at each native call until it says Ready: the script's first ones come before it has made MemoryCardTest, and
 * gMainMenu is the front end, too late.
 * Not the game's own switch, the guest argument -intro=Skip: it never runs this script, and nothing else loads the
 * profile. Campaign then says "No profiles found" and offers to make a new one, Options saves nothing and Statistics
 * shows nothing (2026-12-30, with a save in place). */
#define KZ_INTRO_SKIP_LUA \
    "if MemoryCardTest then" \
    " MemoryCardTest.Continue = function() MemoryCardTest.Function = nil gIsFinished = TRUE end end" \
    " if MemoryCardTest or gMainMenu then gGameSystem:SetAttribute('PC settings.Ready', 'True') end"

/* skip: KZ_SKIP_INTRO is KZ_INTRO_NO_MOVIE; is_intro: this open is Intro.avi; opened: kept by the caller,
 * set once the file has been opened. Returns 1 when this open is to be blank. */
static inline int kz_intro_blank(int skip, int is_intro, int* opened)
{
    if (!is_intro) return 0;
    const int first = !*opened;
    *opened = 1;
    return skip && first;
}

#endif
