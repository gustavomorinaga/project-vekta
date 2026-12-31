/* What the Frame Rate Limit row says next to its name (port/kz1hd/fps_note.h): the monitor's rate when the limit is
 * above it, the frame rate of recent play when that stayed well below the limit, else nothing. */
#include <stdio.h>
#include "fps_note.h"

static int fails;
#define EXPECT(c, what) do { if (!(c)) { fprintf(stderr, "FAIL: %s\n", what); fails++; } else printf("ok   %s\n", what); } while (0)

static unsigned view;
/* `secs` seconds of play at `fps`, each frame with its 3D picture */
static void play(struct fps_play* p, int secs, int fps)
{
    for (int i = 0; i < secs * fps; i++) fps_play_add(p, 1000.0 / fps + 1e-6, 1, ++view, p->settings);
}

int main(void)
{
    {
        static const int own[][2] = { { 60, 59 }, { 60, 60 }, { 120, 119 }, { 144, 143 }, { 144, 144 }, { 165, 164 }, { 240, 239 } };
        int silent = 1;
        for (int i = 0; i < 7; i++) silent &= fps_note(own[i][0], own[i][1], 0) == 0 && fps_note(30, own[i][1], 0) == 0;
        EXPECT(silent, "a limit at the monitor's rate, as SDL rounds it, and 30 on every monitor: nothing");
    }
    EXPECT(fps_note(144, 60, 0) == 60 && fps_note(165, 144, 0) == 144 && fps_note(60, 50, 0) == 50, "a limit above the monitor: its rate");
    EXPECT(fps_note(144, 0, 0) == 0 && fps_note(144, 1, 0) == 0, "a rate not known (0, 1): nothing");
    EXPECT(fps_note(0, 60, 40) == 0 && fps_note(0, 0, 40) == 0, "Unlimited: nothing");
    EXPECT(fps_note(144, 60, 40) == 60 && fps_note(144, 0, 40) == -40, "both: the monitor's; its rate not known: the play's");
    EXPECT(fps_note(144, 144, 130) == 0 && fps_note(144, 144, 129) == -129 && fps_note(60, 60, 54) == 0 && fps_note(60, 60, 53) == -53,
           "10 % below the limit is the edge");

    struct fps_play p = { 0 };
    play(&p, 59, 72);
    EXPECT(fps_play_get(&p) == 0, "59 s of play: no figure");
    play(&p, 1, 72);
    EXPECT(fps_play_get(&p) == 72, "60 s of play: 72 fps");

    /* what is not play, between seconds of it */
    for (int i = 0; i < 1000; i++) fps_play_add(&p, 5, 0, ++view, 0);      /* a pause, a cutscene, a movie */
    for (int i = 0; i < 1000; i++) fps_play_add(&p, 5, 1, view, 0);        /* no 3D picture */
    for (int i = 0; i < 1000; i++) fps_play_add(&p, 260, 1, ++view, 0);    /* loads, the window in the background */
    EXPECT(p.n == 60 && fps_play_get(&p) == 72, "menus, movies, frames without 3D and hitches count for nothing");
    {
        const int n = p.n;
        for (int i = 0; i < 720; i++) { view += i & 1 ? 2 : 0; fps_play_add(&p, 1000.0 / 72 + 1e-6, 1, view, 0); }
        EXPECT(p.n == n + 10, "two 3D pictures in one interval and none in the next still count");
    }

    EXPECT(fps_play_add(&p, 5, 0, view, 1) == 1 && fps_play_get(&p) == 0, "a changed setting empties the window");
    play(&p, 70, 144); play(&p, 50, 50);
    EXPECT(fps_play_get(&p) == 144, "50 s of 120 at 50 fps: 144, so nothing is said");
    play(&p, 20, 50);
    EXPECT(fps_play_get(&p) == 50, "70 s of 120 at 50 fps: 50");
    play(&p, 120, 144);
    EXPECT(p.n == FPS_PLAY_SECS && fps_play_get(&p) == 144, "old seconds leave the window");
    return fails != 0;
}
