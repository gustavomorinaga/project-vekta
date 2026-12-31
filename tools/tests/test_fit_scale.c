/* The frame's render scale and the forced aspect's box (patches 2068 and 2069, rsx_fit_scale.h). "fill" scales each axis to the
 * window for a frame rendered anamorphic to the window's aspect, now also for a window taller than 16:9 (before, fill
 * only widened, and a 4:3 or 16:10 window got the 16:9 frame with bars); a forced aspect fits its box in the window. */
#include <math.h>
#include <stdio.h>
#include "rsx_fit_scale.h"

static int fails;
#define EXPECT(c) do { if (!(c)) { fprintf(stderr, "FAIL: %s\n", #c); fails++; } } while (0)
#define NEAR(a, b) (fabsf((a) - (b)) < 1e-4f)

int main(void)
{
    float sx, sy;
    /* 16:9 window: the same scale on both axes, fill or fit */
    rsx_fit_axes(1920, 1080, 1280, 720, 1.0f, 1, &sx, &sy); EXPECT(sx == 1.5f && sy == 1.5f);
    rsx_fit_axes(1920, 1080, 1280, 720, 1.0f, 0, &sx, &sy); EXPECT(sx == 1.5f && sy == 1.5f);
    /* wider: fill widens */
    rsx_fit_axes(3440, 1440, 1280, 720, 1.0f, 1, &sx, &sy); EXPECT(NEAR(sx, 2.6875f) && sy == 2.0f);
    /* taller (4:3, 16:10): fill now takes the window's height too */
    rsx_fit_axes(1440, 1080, 1280, 720, 1.0f, 1, &sx, &sy); EXPECT(sx == 1.125f && sy == 1.5f);
    rsx_fit_axes(1920, 1200, 1280, 720, 1.0f, 1, &sx, &sy); EXPECT(sx == 1.5f && NEAR(sy, 1200.0f / 720.0f));
    /* fit: the largest 16:9 frame */
    rsx_fit_axes(1440, 1080, 1280, 720, 1.0f, 0, &sx, &sy); EXPECT(sx == 1.125f && sy == 1.125f);
    /* the scale setting multiplies both */
    rsx_fit_axes(1440, 1080, 1280, 720, 0.5f, 1, &sx, &sy); EXPECT(NEAR(sx, 0.5625f) && NEAR(sy, 0.75f));

    /* parsing */
    EXPECT(NEAR(rsx_parse_aspect("4:3"), 4.0f / 3.0f));
    EXPECT(NEAR(rsx_parse_aspect("16:10"), 1.6f));
    EXPECT(NEAR(rsx_parse_aspect("32:9"), 32.0f / 9.0f));
    EXPECT(NEAR(rsx_parse_aspect("1.6"), 1.6f));
    EXPECT(rsx_parse_aspect(NULL) == 0.0f && rsx_parse_aspect("") == 0.0f && rsx_parse_aspect("auto") == 0.0f);
    EXPECT(rsx_parse_aspect("4:0") == 0.0f && rsx_parse_aspect("1:2") == 0.0f && rsx_parse_aspect("9:1") == 0.0f);

    /* the box: pillarbox, letterbox, none */
    int bw, bh;
    rsx_aspect_box(1920, 1080, 4.0f / 3.0f, &bw, &bh); EXPECT(bw == 1440 && bh == 1080);
    rsx_aspect_box(3440, 1440, 16.0f / 9.0f, &bw, &bh); EXPECT(bw == 2560 && bh == 1440);
    rsx_aspect_box(1920, 1080, 32.0f / 9.0f, &bw, &bh); EXPECT(bw == 1920 && bh == 540);
    rsx_aspect_box(1920, 1080, 0.0f, &bw, &bh); EXPECT(bw == 1920 && bh == 1080);
    /* a forced 4:3 in a 16:9 window renders 4:3, anamorphic in the 16:9 frame */
    rsx_aspect_box(1920, 1080, 4.0f / 3.0f, &bw, &bh);
    rsx_fit_axes(bw, bh, 1280, 720, 1.0f, 1, &sx, &sy); EXPECT(sx == 1.125f && sy == 1.5f);
    /* the picture on screen (patch 2069, rsx_present_size): a stretched frame fills the box; a 2D screen (not
     * stretched, 16:9) keeps its shape inside the box, not the window: in a 1920x1080 window with 4:3 forced, the
     * 4:3 box is 1440x1080 and a 16:9 menu is 1440x810 in it (before, 1920x1080: wider than the box) */
    int dw, dh;
    rsx_present_size(1920, 1080, 4.0f / 3.0f, 1, 1280, 720, &dw, &dh); EXPECT(dw == 1440 && dh == 1080);
    rsx_present_size(1920, 1080, 4.0f / 3.0f, 0, 1280, 720, &dw, &dh); EXPECT(dw == 1440 && dh == 810);
    rsx_present_size(3440, 1440, 1.6f, 0, 1280, 720, &dw, &dh); EXPECT(dw == 2304 && dh == 1296);
    /* the guest size is the frame's before scaling, whatever the anamorphic render */
    rsx_present_size(3440, 1440, 1.6f, 0, 1280, 720, &dw, &dh); EXPECT(dw * 9 == dh * 16);
    /* no forced aspect: as before (stretched fills the window, a 2D screen fits it) */
    rsx_present_size(3440, 1440, 0.0f, 1, 1280, 720, &dw, &dh); EXPECT(dw == 3440 && dh == 1440);
    rsx_present_size(3440, 1440, 0.0f, 0, 1280, 720, &dw, &dh); EXPECT(dw == 2560 && dh == 1440);
    rsx_present_size(1440, 1080, 0.0f, 0, 1280, 720, &dw, &dh); EXPECT(dw == 1440 && dh == 810);
    rsx_present_size(1920, 1080, 0.0f, 0, 1280, 720, &dw, &dh); EXPECT(dw == 1920 && dh == 1080);
    /* patch 2093: the same scale at start and while running (rsx_fit_scale), from the window's size: a window made
     * 3440x1440 from 1280x720 draws the frame at 3440x1440 (fill), 2560x1440 (fit), and at half or twice that */
    rsx_fit_scale(1280, 720, 0.0f, 1280, 720, 1.0f, 1, 16384, &sx, &sy); EXPECT(sx == 1.0f && sy == 1.0f);
    rsx_fit_scale(3440, 1440, 0.0f, 1280, 720, 1.0f, 1, 16384, &sx, &sy);
    EXPECT(rsx_scale_dim(1280, sx) == 3440 && rsx_scale_dim(720, sy) == 1440);
    rsx_fit_scale(3440, 1440, 0.0f, 1280, 720, 1.0f, 0, 16384, &sx, &sy);
    EXPECT(rsx_scale_dim(1280, sx) == 2560 && rsx_scale_dim(720, sy) == 1440);
    rsx_fit_scale(3440, 1440, 0.0f, 1280, 720, 0.5f, 1, 16384, &sx, &sy);
    EXPECT(rsx_scale_dim(1280, sx) == 1720 && rsx_scale_dim(720, sy) == 720);
    rsx_fit_scale(3440, 1440, 0.0f, 1280, 720, 2.0f, 1, 16384, &sx, &sy);
    EXPECT(rsx_scale_dim(1280, sx) == 6880 && rsx_scale_dim(720, sy) == 2880);
    /* a forced 16:9 in that window: its 2560x1440 box */
    rsx_fit_scale(3440, 1440, 16.0f / 9.0f, 1280, 720, 1.0f, 1, 16384, &sx, &sy);
    EXPECT(rsx_scale_dim(1280, sx) == 2560 && rsx_scale_dim(720, sy) == 1440);
    /* the device's largest image: 10 % smaller at a time until the frame fits (6880 > 4096) */
    rsx_fit_scale(3440, 1440, 0.0f, 1280, 720, 2.0f, 1, 4096, &sx, &sy);
    EXPECT(rsx_scale_dim(1280, sx) <= 4096 && rsx_scale_dim(1280, sx) > 4096 * 9 / 10 - 1);
    /* patch 2130: 400 % of a 1080p window on a 6 GiB card is drawn whole; of a 4K one it is made smaller, in its own
     * shape, until its targets fit half the memory; 100 % is never touched, nor is a card of unknown size */
    #define GIB (1ull << 30)
    rsx_fit_scale(1920, 1080, 0.0f, 1280, 720, 4.0f, 1, 32768, &sx, &sy);
    rsx_fit_memory(1280, 720, 4.0f, 6 * GIB, &sx, &sy);
    EXPECT(rsx_scale_dim(1280, sx) == 7680 && rsx_scale_dim(720, sy) == 4320);
    rsx_fit_scale(3840, 2160, 0.0f, 1280, 720, 4.0f, 1, 32768, &sx, &sy);
    rsx_fit_memory(1280, 720, 4.0f, 6 * GIB, &sx, &sy);
    { const double w = 1280.0 * sx, h = 720.0 * sy;
      EXPECT(w * h * RSX_FRAME_BYTES <= 3.001 * GIB && w * h * RSX_FRAME_BYTES > 2.99 * GIB && NEAR(sx, sy) && w > 3840); }
    rsx_fit_scale(3840, 2160, 0.0f, 1280, 720, 4.0f, 1, 32768, &sx, &sy);
    rsx_fit_memory(1280, 720, 4.0f, 0, &sx, &sy); EXPECT(sx == 12.0f && sy == 12.0f);
    rsx_fit_memory(1280, 720, 4.0f, GIB / 8, &sx, &sy); EXPECT(NEAR(sx, 3.0f) && NEAR(sy, 3.0f));   /* 100 % at least */
    rsx_fit_scale(3840, 2160, 0.0f, 1280, 720, 1.0f, 1, 32768, &sx, &sy);
    rsx_fit_memory(1280, 720, 1.0f, GIB / 8, &sx, &sy); EXPECT(sx == 3.0f && sy == 3.0f);
    /* halved before the window's blit only past twice the size; an odd size's rounding does not count */
    EXPECT(!rsx_present_halved(1920, 1080, 1920, 1080) && !rsx_present_halved(3840, 2160, 1920, 1080));
    EXPECT(!rsx_present_halved(2733, 1537, 1366, 768));
    EXPECT(rsx_present_halved(5760, 3240, 1920, 1080) && rsx_present_halved(7680, 4320, 1920, 1080));
    EXPECT(!rsx_present_halved(7680, 4320, 0, 0));
    /* never 0 */
    EXPECT(rsx_scale_dim(1, 0.25f) == 1 && rsx_scale_dim(0, 2.0f) == 1);
    if (fails) return 1;
    puts("test_fit_scale: ok");
    return 0;
}
