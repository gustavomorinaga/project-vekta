/* The stall log's line (port/kz1hd/stall_log.h): a long frame names the cause that took most of it (a new pipeline,
 * a burst of new textures), or the movie, the 2D screen or "unaccounted" when no measured cause took a quarter of it;
 * the line lists every measured cause and what is left. tools/triage.py parses this form. */
#include <stdio.h>
#include <string.h>
#include "stall_log.h"

static int fails;
static void expect_str(const char* what, const char* got, const char* want)
{
    printf("%-40s %s\n", what, got);
    if (strcmp(got, want)) { fprintf(stderr, "FAIL: %s: got \"%s\", want \"%s\"\n", what, got, want); fails++; }
}

int main(void)
{
    char line[320];
    /* a pipeline built by the driver mid-frame: 61 ms of a 73.4 ms frame */
    struct stall_frame f = { .ms = 73.4 };
    f.n[1] = 2; f.ns[1] = 61000000; f.n[0] = 1; f.ns[0] = 3200000;
    expect_str("pipeline", stall_cause(&f), "pipeline");
    stall_format(line, sizeof line, 812.345, 48211, &f);
    expect_str("line", line, "[kz-stall] 812.345 s, frame 48211: 73.4 ms, cause pipeline; program 1 in 3.2 ms,"
                             " pipeline 2 in 61.0 ms, unaccounted 9.2 ms");
    /* a burst of 48 new textures, 8 ms each in vkAllocateMemory (issue #121's stutter every 1.5 to 2 minutes) */
    struct stall_frame t = { .ms = 410 };
    t.n[2] = 48; t.ns[2] = 384000000;
    expect_str("texture burst", stall_cause(&t), "texture new");
    /* a little of everything, none a quarter: the frame is the game's own or the system's */
    struct stall_frame u = { .ms = 120 };
    u.n[2] = 1; u.ns[2] = 8000000; u.n[3] = 3; u.ns[3] = 2000000;
    expect_str("unaccounted", stall_cause(&u), "unaccounted");
    stall_format(line, sizeof line, 1.0, 2, &u);
    expect_str("unaccounted line", line, "[kz-stall] 1.000 s, frame 2: 120.0 ms, cause unaccounted; texture new 1 in"
                                         " 8.0 ms, texture update 3 in 2.0 ms, unaccounted 110.0 ms");
    u.movie = 1;
    expect_str("movie open", stall_cause(&u), "movie");
    u.movie = 0; u.no_3d = 1;
    expect_str("no 3D: menu or loading", stall_cause(&u), "2D screen");
    stall_format(line, sizeof line, 1.0, 2, &u);
    if (!strstr(line, "cause 2D screen, no 3D;")) { fprintf(stderr, "FAIL: no 3D flag: %s\n", line); fails++; }
    /* measured time over the interval (work begun before the last present) leaves 0, never a negative */
    struct stall_frame o = { .ms = 50 };
    o.n[1] = 1; o.ns[1] = 70000000;
    stall_format(line, sizeof line, 1.0, 3, &o);
    if (!strstr(line, "unaccounted 0.0 ms")) { fprintf(stderr, "FAIL: clamp: %s\n", line); fails++; }
    /* a short buffer is cut, not overrun */
    char small[24];
    memset(small, 'x', sizeof small);
    stall_format(small, 16, 1.0, 3, &f);
    if (small[15] != 0 || small[16] != 'x') { fprintf(stderr, "FAIL: short buffer\n"); fails++; }
    printf("test_stall_log: %s\n", fails ? "FAIL" : "ok");
    return fails != 0;
}
