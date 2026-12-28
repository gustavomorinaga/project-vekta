/* Text input off once the window exists (patch 2120, #240). SDL2 starts text input when its video starts and
 * sdl2-compat starts it on each window it creates; on Wayland that active text field let KDE Plasma's press-and-hold
 * input method open its accented-character popup over the game and hold the key back. This checks, on the SDL2 the
 * test is built against (real SDL2 or sdl2-compat), that text input is on after a window is created and that
 * SDL_StopTextInput, as vk_window_create calls it, turns it off, also for a window created after it. */
#include <SDL.h>
#include <stdio.h>

static int fails;
#define EXPECT(c) do { if (!(c)) { fprintf(stderr, "FAIL: %s\n", #c); fails++; } } while (0)

int main(void)
{
    if (SDL_InitSubSystem(SDL_INIT_VIDEO) != 0) {
        fprintf(stderr, "FAIL: SDL video (dummy driver) did not start: %s\n", SDL_GetError());
        return 1;
    }
    SDL_Window* w = SDL_CreateWindow("t", SDL_WINDOWPOS_CENTERED, SDL_WINDOWPOS_CENTERED, 320, 180, SDL_WINDOW_HIDDEN);
    EXPECT(w != NULL);
    EXPECT(SDL_IsTextInputActive());   /* the default the bug came from */
    SDL_StopTextInput();
    EXPECT(!SDL_IsTextInputActive());
    SDL_Window* w2 = SDL_CreateWindow("t2", 0, 0, 320, 180, SDL_WINDOW_HIDDEN);   /* the window thread's re-create */
    EXPECT(w2 != NULL);
    EXPECT(!SDL_IsTextInputActive());
    if (w2) SDL_DestroyWindow(w2);
    if (w) SDL_DestroyWindow(w);
    SDL_QuitSubSystem(SDL_INIT_VIDEO);
    if (fails) return 1;
    printf("text input: on after SDL's video starts, off after SDL_StopTextInput (SDL %d.%d.%d)\n",
           SDL_MAJOR_VERSION, SDL_MINOR_VERSION, SDL_PATCHLEVEL);
    return 0;
}
