/*
 * ENHANCEMENT: bigger subtitles and a dark box behind them (subtitle_size.h; subtitle_size and subtitle_background in
 * kz1hd_pc.ini, both off by default). See native_ppu.h.
 *
 * The game has two subtitle drawers, told here by the return addresses of their calls:
 *  - a level's speech and radio, func_00219BF8(game system, view), once per view: the text block at +0x180. For a new
 *    line it sets the wrap width, 300 units (func_00107154, returning to 0x219F14); each frame it draws the text with
 *    func_0023A828, eight black copies one pixel around (0x219E3C), then the white one (0x219E70).
 *  - a movie's, func_002BCF48: the wrap width (0x2BCFA8), then one draw with func_00106F6C (0x2BD140), in a rectangle
 *    whose y0 puts the last line at the bottom.
 * Every other call, and every call with both settings at their defaults, goes to the lifted body untouched. The game's
 * other texts (menus, the HUD, the tutorials, the objectives) do not pass here.
 *
 * The text block: +0x08 the laid-out text, +0x30 the scale, +0x34 the line spacing, +0x50 the opacity as func_0023A828
 * draws it. A laid-out text: +0x00 the widest line, +0x04 the lines' heights together, +0x08 the number of lines, +0x10
 * their records (0x18 bytes each, the height at +0x10). When a line of speech replaces another, the old one fades out
 * for 0.2 s while the new one fades in: the block keeps it at +0x48 (0x20 bytes each, +0x40 of them: a laid-out text,
 * then its opacity at +0x18; func_0023AE30, func_0023AAE0), and func_0023A828 draws both.
 */
#include "native_ppu.h"
#include "../view.h"
#include "hud_layout.h"
#include "subtitle_size.h"
#include <algorithm>

extern "C" PPU_THREAD_LOCAL void (*g_trampoline_fn)(void*);

/* A guest frame below the caller's: the back chain, the area a callee may save into, then `bytes` (a multiple of 16),
 * whose address it returns. */
static uint32_t frame(ppu_context* ctx, uint32_t bytes)
{
    const uint32_t sp = (uint32_t)ctx->gpr[1], low = sp - bytes - 0x80u;
    ctx->gpr[1] = low;
    vm_write64(low, sp);
    return low + 0x80u;
}

/* The box behind `text`, one of `block`'s, as it is about to be drawn, by the game's own flat quad: func_002632A0
 * (MenuRectangle's draw) reads from its object only +0x38 the opacity, +0x60 x0 y0 x1 y1 and +0x8C the colour RGBA. */
static void draw_box(ppu_context* ctx, uint32_t block, uint32_t text, double centre, double top, double height,
                     double opacity)
{
    const double unit = ldf(block + 0x30) * ctx->fpr[2] * kz_view.subtitle_size;
    double r[4];
    subtitle_box(r, centre, top, ldf(text) * unit, height, unit);
    const ppu_context saved = *ctx;
    const uint32_t obj = frame(ctx, 0x90);
    stf(obj + 0x38, SUBTITLE_BOX_ALPHA * std::clamp(opacity, 0.0, 1.0));
    for (uint32_t i = 0; i < 4; i++) stf(obj + 0x60 + i * 4u, r[i]);
    vm_write32(obj + 0x8C, 0x000000FFu);
    ctx->gpr[3] = obj;
    func_002632A0(ctx);
    while (g_trampoline_fn) { void (*t)(void*) = g_trampoline_fn; g_trampoline_fn = 0; t(ctx); }
    *ctx = saved;
}

/* The drawn height of `text`, one of `block`'s, at `size`. */
static double text_height(const ppu_context* ctx, uint32_t block, uint32_t text, double size)
{
    const uint32_t lines = vm_read32(text + 0x08);
    const double last = lines ? ldf(vm_read32(text + 0x10) + (lines - 1u) * 0x18u + 0x10u) : 0.0;
    return subtitle_height(ctx->fpr[1] * size, ldf(text + 0x04), last, ldf(block + 0x30), ldf(block + 0x34));
}

static void scale_text(ppu_context* ctx)
{
    ctx->fpr[1] = S(ctx->fpr[1] * kz_view.subtitle_size);
    ctx->fpr[2] = S(ctx->fpr[2] * kz_view.subtitle_size);
}

/* func_00107154(r3 text block, f1 the width its lines break at) */
void func_00107154(ppu_context* ctx)
{
    const uint32_t ret = (uint32_t)ctx->lr;
    const double size = kz_view.subtitle_size;
    if (size != 1.0 && (ret == KZ_GA(0x00219F14) || ret == KZ_GA(0x002BCFA8))) {
        /* The block's scale is written after this call: here from the same heights, the view's / 512 in a level
         * (func_002CA938) and the frame's / 448 in a movie (func_00278888). */
        double scale = 720.0 / 448.0, centre = 624.0;   /* a movie's rectangle: x 32 to 1216 */
        if (ret == KZ_GA(0x00219F14)) {
            const uint32_t gs = (uint32_t)ctx->gpr[3] - 0x180u;
            scale = hud_band_h(kz_view.players) / 512.0;
            /* outside the campaign the rectangle is the left 62 % of the view (0x219EDC) */
            centre = vm_read32(vm_read32(gs + 0x78u) + 0x1BCu) ? 640.0 * 0.62 : 640.0;
        }
        ctx->fpr[1] = S(subtitle_wrap(ctx->fpr[1], size, scale, centre, hud_widen(kz_view.aspect)));
    }
    func_00107154_lifted(ctx);
}

/* func_0023A828(r3 text block, r4 rectangle, r6 colour, f1 height factor, f2 width factor) */
void func_0023A828(ppu_context* ctx)
{
    const uint32_t ret = (uint32_t)ctx->lr;
    if ((kz_view.subtitle_size != 1.0f || kz_view.subtitle_box) && (ret == KZ_GA(0x00219E3C) || ret == KZ_GA(0x00219E70))) {
        static bool s_copies;   /* between a view's first black copy and its white text, which always comes last */
        if (kz_view.subtitle_box && !s_copies) {
            /* the first copy is one pixel up and left of the text */
            const uint32_t block = (uint32_t)ctx->gpr[3], rect = (uint32_t)ctx->gpr[4], old = vm_read32(block + 0x40);
            for (uint32_t i = 0; i <= old; i++) {   /* the texts fading out, then the block's own */
                const uint32_t text = i < old ? vm_read32(block + 0x48) + i * 0x20u : block + 0x08;
                draw_box(ctx, block, text, (ldf(rect) + ldf(rect + 8)) * 0.5 + 1.0, ldf(rect + 4) + 1.0,
                         text_height(ctx, block, text, kz_view.subtitle_size), ldf(i < old ? text + 0x18 : block + 0x50));
            }
        }
        s_copies = ret == KZ_GA(0x00219E3C);
        scale_text(ctx);
    }
    func_0023A828_lifted(ctx);
}

/* func_00106F6C(r3 text block, r4 rectangle, r6 colour, f1 height factor, f2 width factor) */
void func_00106F6C(ppu_context* ctx)
{
    if ((kz_view.subtitle_size == 1.0f && !kz_view.subtitle_box) || (uint32_t)ctx->lr != KZ_GA(0x002BD140)) {
        func_00106F6C_lifted(ctx);
        return;
    }
    const uint32_t block = (uint32_t)ctx->gpr[3], rect = (uint32_t)ctx->gpr[4], text = block + 0x08;
    const double height = text_height(ctx, block, text, kz_view.subtitle_size);
    /* the last line ends where the game ends it */
    const double top = ldf(rect + 4) - (height - text_height(ctx, block, text, 1.0));
    if (kz_view.subtitle_box) draw_box(ctx, block, text, (ldf(rect) + ldf(rect + 8)) * 0.5, top, height, 1.0);
    const uint64_t sp = ctx->gpr[1];
    const uint32_t moved = frame(ctx, 0x10);
    for (uint32_t i = 0; i < 16; i += 4) vm_write32(moved + i, vm_read32(rect + i));
    stf(moved + 4, top);
    ctx->gpr[4] = moved;
    scale_text(ctx);
    func_00106F6C_lifted(ctx);
    ctx->gpr[1] = sp;
}
