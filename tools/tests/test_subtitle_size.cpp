/* Subtitle Size and Subtitle Background (port/kz1hd/native_ppu/subtitle_size.h, subtitle_size.cpp): with both at their
 * defaults, and for every other text at any setting, the lifted bodies get exactly what the game passed; the steps; a
 * bigger line stays on the screen at 16:9, 4:3 and outside the campaign; a movie's last line ends where it did; one box
 * for the nine draws of a level's line, around the measured text. The numbers are those of Level 1 at 1280x720
 * (2026-12-31). */
#include <math.h>
#include <stdio.h>
#include <initializer_list>
#include "native_ppu.h"
#include "../view.h"
#include "subtitle_size.h"

uint8_t g_mem[0x10000];
struct KzView kz_view = {};
extern "C" { void (*g_trampoline_fn)(void*) = nullptr; }

static int fails;
#define CHECK(c, ...) do { if (!(c)) { fprintf(stderr, "FAIL (line %d): ", __LINE__); fprintf(stderr, __VA_ARGS__); fputc('\n', stderr); fails++; } } while (0)
static bool near(double a, double b, double e = 0.01) { return fabs(a - b) < e; }

/* what the lifted bodies and the game's quad got */
static ppu_context s_got;
static double s_rect[4], s_box[4], s_box_alpha, s_box_before[4], s_alpha_before;
static uint32_t s_box_colour;
static int s_texts, s_boxes;
static void text(ppu_context* ctx)
{
    s_got = *ctx;
    s_texts++;
    for (int i = 0; i < 4; i++) s_rect[i] = ldf((uint32_t)ctx->gpr[4] + 4 * i);
}
void func_00107154_lifted(ppu_context* ctx) { s_got = *ctx; }
void func_0023A828_lifted(ppu_context* ctx) { text(ctx); }
void func_00106F6C_lifted(ppu_context* ctx) { text(ctx); }
void func_002632A0(ppu_context* ctx)
{
    const uint32_t o = (uint32_t)ctx->gpr[3];
    CHECK(vm_read32((uint32_t)ctx->gpr[1] + 4) == 0x8000, "the box's frame has no back chain");
    for (int i = 0; i < 4; i++) s_box_before[i] = s_box[i], s_box[i] = ldf(o + 0x60 + 4 * i);
    s_alpha_before = s_box_alpha;
    s_box_alpha = ldf(o + 0x38);
    s_box_colour = vm_read32(o + 0x8C);
    s_boxes++;
    for (int i = 3; i < 13; i++) ctx->gpr[i] = ctx->fpr[i] = 0xDEAD;   /* a call loses the volatile registers */
    ctx->fpr[1] = ctx->fpr[2] = -1.0;
    ctx->lr = 0;
}

static const uint32_t GS = 0x1000, BLOCK = GS + 0x180, RECT = 0x3000, LINES = 0x4000, PLAYER = 0x5000, FADING = 0x6000;

static ppu_context context(uint32_t us_lr)
{
    ppu_context c;
    memset(&c, 0, sizeof c);
    for (int i = 0; i < 32; i++) c.gpr[i] = 0x100 + i, c.fpr[i] = i;
    c.gpr[1] = 0x8000;
    c.gpr[3] = BLOCK;
    c.gpr[4] = RECT;
    c.fpr[1] = c.fpr[2] = 1.0;
    c.lr = us_lr;
    return c;
}
static void block(double widest, int lines, double scale)
{
    stf(BLOCK + 0x08, widest);
    stf(BLOCK + 0x0C, 15.0 * lines);
    vm_write32(BLOCK + 0x10, lines);
    vm_write32(BLOCK + 0x18, LINES);
    for (int i = 0; i < lines; i++) stf(LINES + 0x18 * i + 0x10, 15.0);
    stf(BLOCK + 0x30, scale);
    stf(BLOCK + 0x34, 1.35);
    stf(BLOCK + 0x50, 1.0);
}
static void rect(double x0, double y0, double x1, double y1)
{
    const double r[4] = { x0, y0, x1, y1 };
    for (int i = 0; i < 4; i++) stf(RECT + 4 * i, r[i]);
}
static void settings(double size, int box)
{
    kz_view.subtitle_size = (float)size;
    kz_view.subtitle_box = box;
}
/* the nine draws of a level's line at (0, y0, x1) */
static void level(double x1, double y0)
{
    for (int i = 0; i < 9; i++) {
        const int dx = i == 8 ? 0 : (i + (i > 3)) / 3 - 1, dy = i == 8 ? 0 : (i + (i > 3)) % 3 - 1;
        rect(dx, y0 + dy, x1 + dx, y0 + 15 + dy);
        ppu_context c = context(i == 8 ? KZ_GA(0x219E70) : KZ_GA(0x219E3C));
        func_0023A828(&c);
    }
}
static double wrap(uint32_t us_lr, double game)
{
    ppu_context c = context(us_lr);
    c.fpr[1] = game;
    func_00107154(&c);
    return s_got.fpr[1];
}

int main(void)
{
    static const double sizes[] = { 1.0, 1.25, 1.5, 2.0, 2.5 };
    for (int i = 0; i < SUBTITLE_SIZES; i++) {
        CHECK(subtitle_size_at(i) == sizes[i] && subtitle_size_row(sizes[i]) == i, "row %d is %g", i, subtitle_size_at(i));
        CHECK(subtitle_size_clamp((float)sizes[i]) == sizes[i], "%g is a size", sizes[i]);
    }
    CHECK(subtitle_size_clamp(0) == 1.0 && subtitle_size_clamp(-3) == 1.0 && subtitle_size_clamp(NAN) == 1.0, "too small, or no number");
    CHECK(subtitle_size_clamp(99) == 2.5 && subtitle_size_clamp(1.9) == 2.0, "the nearest size");
    CHECK(subtitle_size_at(-1) == 1.0 && subtitle_size_at(SUBTITLE_SIZES) == 1.0, "a row out of range");

    /* the defaults, and at any setting every other caller: the registers and the rectangle reach the lifted body as they are */
    kz_view.players = 1;
    block(159.81, 1, 1.40625);
    rect(0, 25, 1280, 40);
    void (*const fn[])(ppu_context*) = { func_00107154, func_0023A828, func_00106F6C };
    static const uint32_t sites[] = { KZ_GA(0x219F14), KZ_GA(0x2BCFA8), KZ_GA(0x219E3C), KZ_GA(0x219E70), KZ_GA(0x2BD140) };
    for (auto f : fn) {
        for (uint32_t lr : sites) {
            settings(1, 0);
            const ppu_context in = context(lr);
            ppu_context c = in;
            f(&c);
            CHECK(!memcmp(&s_got, &in, sizeof in) && !memcmp(&c, &in, sizeof in), "the defaults changed a call from %X", lr);
        }
        settings(2.5, 1);
        for (uint32_t lr : { KZ_GA(0x23AA84), KZ_GA(0x24F4C8), KZ_GA(0x219E38), KZ_GA(0x2BD144) }) {
            const ppu_context in = context(lr);
            ppu_context c = in;
            f(&c);
            CHECK(!memcmp(&s_got, &in, sizeof in) && !memcmp(&c, &in, sizeof in), "another text's call from %X changed", lr);
        }
    }
    CHECK(!s_boxes, "a box behind another text");

    /* the wrap width: the text it allows is on the screen, at every size and place */
    vm_write32(GS + 0x78, PLAYER);
    const struct { double aspect, widen; } screens[] = { { 0, 1 }, { 4.0 / 3, 0.75 }, { 21.0 / 9, 21.0 / 16 } };
    for (auto& s : screens)
        for (int outside = 0; outside < 2; outside++)
            for (double k : sizes) {
                settings(k, 0);
                kz_view.aspect = (float)s.aspect;
                vm_write32(PLAYER + 0x1BC, outside);
                const double w = wrap(KZ_GA(0x219F14), 300.0), half = w * 1.40625 * k / 2, centre = outside ? 396.8 : 640;
                if (k == 1.0) { CHECK(w == 300.0, "size 1 wraps at %g", w); continue; }
                CHECK(w <= 300.0 && w >= 94.0, "%gx wraps at %g", k, w);   /* 94: the longest word */
                CHECK(centre - half >= 640 - 640 * s.widen && centre + half <= 640 + 640 * s.widen,
                      "%gx at aspect %g, outside %d: x %g to %g", k, s.aspect, outside, centre - half, centre + half);
            }
    kz_view.aspect = 0;
    vm_write32(PLAYER + 0x1BC, 0);
    settings(2.5, 0);
    CHECK(wrap(KZ_GA(0x219F14), 300.0) == 300.0, "the campaign at 16:9 keeps the game's line breaks");
    CHECK(near(wrap(KZ_GA(0x2BCFA8), 1184.0), 298.2, 0.1), "a movie at 2.5x wraps at %g", s_got.fpr[1]);
    kz_view.players = 2;
    vm_write32(PLAYER + 0x1BC, 1);
    CHECK(wrap(KZ_GA(0x219F14), 300.0) == 300.0, "split screen: half the size, so the game's line breaks");
    kz_view.players = 1;

    /* a level's line: x 531 to 751 at size 1, centre 641 with the shadow; one box, before the first draw */
    for (double k : sizes) {
        settings(k, 1);
        s_boxes = s_texts = 0;
        level(1280, 25);
        CHECK(s_boxes == 1 && s_texts == 9, "%d boxes and %d texts", s_boxes, s_texts);
        CHECK(near(s_got.fpr[1], k) && near(s_got.fpr[2], k) && s_got.gpr[3] == BLOCK && s_got.lr == KZ_GA(0x219E70), "the white text's call");
        const double w = 159.81 * 1.40625 * k, u = 1.40625 * k;
        CHECK(near(s_box[0], 640 - w / 2 - 8 * u) && near(s_box[2], 640 + w / 2 + 8 * u), "box x %g to %g", s_box[0], s_box[2]);
        CHECK(near(s_box[1], 25 - 4 * u) && near(s_box[3], 25 + 15 * u + 4 * u), "box y %g to %g", s_box[1], s_box[3]);
        CHECK(near(s_box_alpha, 0.7) && s_box_colour == 0xFF, "the box is black at 70 %%");
    }
    level(1280, 25);
    CHECK(s_boxes == 2, "the next frame's line has its own box");
    /* three lines: each step 1.35 x the line height, the last one's glyphs below; the box fades with the text */
    block(300, 3, 1.40625);
    stf(BLOCK + 0x50, 0.5);
    level(1280, 25);
    CHECK(near(s_box[3] - s_box[1], 2.5 * (30 * 1.35 + 15 * 1.40625) + 8 * 1.40625 * 2.5), "three lines: %g", s_box[3] - s_box[1]);
    CHECK(near(s_box_alpha, 0.35), "a half-faded text's box: %g", s_box_alpha);
    /* a line that replaces another: the old one is still drawn, fading out, and keeps its own box */
    block(100, 1, 1.40625);
    stf(BLOCK + 0x50, 0.25);
    vm_write32(BLOCK + 0x40, 1);
    vm_write32(BLOCK + 0x48, FADING);
    stf(FADING, 200);
    stf(FADING + 0x04, 30);
    vm_write32(FADING + 0x08, 2);
    vm_write32(FADING + 0x10, LINES);
    stf(FADING + 0x18, 0.75);
    for (int i = 0; i < 2; i++) stf(LINES + 0x18 * i + 0x10, 15.0);
    s_boxes = 0;
    level(1280, 25);
    CHECK(s_boxes == 2, "%d boxes while one line replaces another", s_boxes);
    CHECK(near(s_box_before[2] - s_box_before[0], (200 + 16) * 1.40625 * 2.5) && near(s_alpha_before, 0.7 * 0.75) &&
          near(s_box_before[3] - s_box_before[1], 2.5 * (15 * 1.35 + 15 * 1.40625) + 8 * 1.40625 * 2.5), "the old line's box");
    CHECK(near(s_box[2] - s_box[0], (100 + 16) * 1.40625 * 2.5) && near(s_box_alpha, 0.7 * 0.25), "the new line's box");
    vm_write32(BLOCK + 0x40, 0);
    settings(2.5, 0);
    s_boxes = 0;
    level(1280, 25);
    CHECK(!s_boxes, "a box with the background off");

    /* a movie's text: the last line ends where the game ends it, the caller's rectangle and stack stay */
    for (int lines = 1; lines <= 3; lines++)
        for (double k : sizes) {
            settings(k, 1);
            block(293.0, lines, 720.0 / 448);
            const double y0 = 672 - 15.0 * lines, h1 = 15.0 * (lines - 1) * 1.35 + 15 * 720.0 / 448;
            rect(32, y0, 1216, 672);
            s_boxes = 0;
            ppu_context c = context(KZ_GA(0x2BD140));
            func_00106F6C(&c);
            CHECK(near(s_rect[1] + h1 * k, y0 + h1), "%d lines at %gx end at %g, the game's at %g", lines, k, s_rect[1] + h1 * k, y0 + h1);
            CHECK(s_rect[0] == 32 && s_rect[2] == 1216 && s_rect[3] == 672, "the rest of the rectangle");
            CHECK(ldf(RECT + 4) == (float)y0 && c.gpr[1] == 0x8000, "the caller's rectangle and stack");
            CHECK(s_boxes == 1 && s_box[1] < s_rect[1] && s_box[3] > y0 + h1 && s_box[3] < 720, "box y %g to %g", s_box[1], s_box[3]);
            CHECK(near((s_box[0] + s_box[2]) / 2, 624) && near(s_got.fpr[2], k), "the movie's middle");
        }

    if (fails) { fprintf(stderr, "%d failure(s)\n", fails); return 1; }
    puts("subtitle size: ok");
    return 0;
}
