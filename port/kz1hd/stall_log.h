/*
 * The stall log's line (perf.cpp): one "[kz-stall]" line in play.log for each
 * frame of KZ_STALL_MS or more, saying what the port was doing meanwhile. The
 * causes the RSX side measures (patch 2110, rsx_stall_read: new programs, new
 * pipelines, new textures, textures uploaded again) are each frame's share of
 * running totals; the port adds whether a movie was open and whether the game
 * drew any 3D picture (none: a menu, loading or movie screen). The cause named
 * is the measured one that took the most time, when it took at least a quarter
 * of the frame; otherwise the movie, the 2D screen, or "unaccounted" (game code,
 * a file read, the driver or the system: nothing here measures those).
 * Header-only, plain C, so a host test can feed it made-up frames
 * (tools/tests/test_stall_log.c). tools/triage.py reads the line: keep its form.
 */
#ifndef KZ_STALL_LOG_H
#define KZ_STALL_LOG_H

#include <stdint.h>
#include <stdio.h>

#define STALL_CAUSES 4   /* RSX_STALL_N of patch 2110, in its order */

struct stall_frame {
    double ms;                       /* the interval between this present and the last */
    uint64_t ns[STALL_CAUSES];       /* each cause's time in that interval */
    uint32_t n[STALL_CAUSES];        /* and how many objects */
    int movie;                       /* a movie was open */
    int no_3d;                       /* the game drew no 3D picture in the interval */
};

static const char* const stall_cause_name[STALL_CAUSES] = { "program", "pipeline", "texture new", "texture update" };

/* The cause's name: one of stall_cause_name, "movie", "2D screen" or "unaccounted". */
static inline const char* stall_cause(const struct stall_frame* f)
{
    int best = -1;
    for (int i = 0; i < STALL_CAUSES; i++)
        if (f->n[i] && (best < 0 || f->ns[i] > f->ns[best])) best = i;
    /* ASSUMPTION: a quarter of the frame is enough to name a cause; a tuning choice, not a measured one */
    if (best >= 0 && f->ns[best] / 1e6 >= f->ms / 4) return stall_cause_name[best];
    if (f->movie) return "movie";
    if (f->no_3d) return "2D screen";
    return "unaccounted";
}

/* "[kz-stall] 812.345 s, frame 48211: 73.4 ms, cause pipeline; pipeline 2 in 61.0 ms, program 1 in 3.2 ms,
 * unaccounted 9.2 ms" -- the measured causes with time, then what is left. Returns snprintf's count. */
static inline int stall_format(char* buf, size_t cap, double t_s, unsigned frame, const struct stall_frame* f)
{
    int k = snprintf(buf, cap, "[kz-stall] %.3f s, frame %u: %.1f ms, cause %s%s%s;", t_s, frame, f->ms,
                     stall_cause(f), f->movie ? ", movie open" : "", f->no_3d ? ", no 3D" : "");
    double left = f->ms;
    for (int i = 0; i < STALL_CAUSES; i++) {
        if (!f->n[i]) continue;
        const double ms = f->ns[i] / 1e6;
        left -= ms;
        if (k >= 0 && (size_t)k < cap) k += snprintf(buf + k, cap - k, " %s %u in %.1f ms,", stall_cause_name[i], f->n[i], ms);
    }
    if (k >= 0 && (size_t)k < cap) k += snprintf(buf + k, cap - k, " unaccounted %.1f ms", left > 0 ? left : 0.0);
    return k;
}

#endif
