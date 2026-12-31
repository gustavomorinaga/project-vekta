/*
 * ENHANCEMENT: what the Frame Rate Limit row of the PC page says next to its name (pcoptions.cpp): the monitor's rate
 * when the limit is above it, or the frame rate of recent play when that stayed well below the limit. Header-only,
 * plain C, so a host test can check it (tools/tests/test_fps_note.c).
 *
 * The monitor's rate has 2 Hz of room: SDL gives whole numbers, and Windows may round 59.94 down to 59 and 143.98 to
 * 143. The frame rate has 10 %: a PC that holds the limit is far closer than that, and NVIDIA Reflex with VRR keeps
 * itself a few per cent below the monitor.
 */
#ifndef KZ_FPS_NOTE_H
#define KZ_FPS_NOTE_H
#include <stdlib.h>
#include <string.h>

/* limit: frames a second, 0 = Unlimited; hz: the monitor's rate, below 24 = not known; play_fps: fps_play_get's.
 * Above 0: name the monitor's rate; below 0: minus the frame rate in play; 0: nothing to say. */
static inline int fps_note(int limit, int hz, int play_fps)
{
    if (limit <= 0) return 0;
    if (hz >= 24 && limit > hz + 2) return hz;
    return play_fps > 0 && play_fps * 10 < limit * 9 ? -play_fps : 0;
}

/* The frame rate of recent play: the median of the last 120 seconds of it, nothing before 60. The median, so a few
 * bad seconds never count, and the figure is one the player saw. */
enum { FPS_PLAY_SECS = 120, FPS_PLAY_MIN = 60 };
struct fps_play {
    double ms, flat_ms;        /* the second being filled; how long ago the last 3D picture was */
    int frames, n, at;
    unsigned view, settings;
    float fps[FPS_PLAY_SECS];
};

/* One interval between presents. in_play: the player ticked just now and no movie is open; view: a count of the 3D
 * pictures drawn; settings: a count of the changes to the settings, each of which empties the window. The game draws
 * on another thread than the one that presents, so two pictures may fall in one interval and none in the next: a
 * picture counts for 150 ms. Returns 1 when fps_play_get may have changed. */
static inline int fps_play_add(struct fps_play* p, double ms, int in_play, unsigned view, unsigned settings)
{
    int changed = 0;
    if (settings != p->settings) { memset(p, 0, sizeof *p); p->settings = settings; p->view = view; changed = 1; }
    p->flat_ms = view != p->view ? 0 : p->flat_ms + ms;
    p->view = view;
    if (!in_play || p->flat_ms > 150 || ms > 250) { p->ms = 0; p->frames = 0; return changed; }
    p->ms += ms;
    p->frames++;
    if (p->ms < 1000) return changed;
    p->fps[p->at] = (float)(p->frames * 1000.0 / p->ms);
    p->at = (p->at + 1) % FPS_PLAY_SECS;
    if (p->n < FPS_PLAY_SECS) p->n++;
    p->ms = 0;
    p->frames = 0;
    return 1;
}

static inline int fps_play_cmp(const void* a, const void* b)
{
    const float x = *(const float*)a, y = *(const float*)b;
    return (x > y) - (x < y);
}

static inline int fps_play_get(const struct fps_play* p)
{
    float s[FPS_PLAY_SECS];
    if (p->n < FPS_PLAY_MIN) return 0;
    memcpy(s, p->fps, sizeof s);
    qsort(s, (size_t)p->n, sizeof s[0], fps_play_cmp);
    return (int)(s[p->n / 2] + 0.5f);
}

#endif
