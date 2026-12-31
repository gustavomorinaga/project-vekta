/*
 * The subtitles' size and the dark box behind them (ENHANCEMENT: the PS3 game has neither; issue 238).
 * Header-only, plain C, so a host test can check it (tools/tests/test_subtitle_size.cpp). The drawing: subtitle_size.cpp.
 *
 * The game draws a text block with two factors, height and width (func_00106598, read in the EBOOT 2026-12-31):
 *   glyph size = factor x scale          line step = height factor x line height x line spacing
 *   a centred line starts at the rectangle's middle - line width x scale x width factor / 2
 * The size multiplies both factors, so glyphs, line step, shadow and centring grow together, and no value the game keeps
 * is changed. The text's top stays at the rectangle's y0 and it grows downwards.
 */
#ifndef KZ_SUBTITLE_SIZE_H
#define KZ_SUBTITLE_SIZE_H
#include <math.h>

/* The sizes on offer. The PS2 game's level speech is 1.16 times the PS3's on screens of equal height and 1.5 times
 * against the screen's width (two lines measured in both, 2026-12-31). */
#define SUBTITLE_SIZES 5
static inline double subtitle_size_at(int row)
{
    static const double k[SUBTITLE_SIZES] = { 1.0, 1.25, 1.5, 2.0, 2.5 };
    return row > 0 && row < SUBTITLE_SIZES ? k[row] : 1.0;
}
/* The row of the size nearest to v; not a number: the game's. */
static inline int subtitle_size_row(double v)
{
    int best = 0;
    for (int i = 1; i < SUBTITLE_SIZES; i++)
        if (fabs(subtitle_size_at(i) - v) < fabs(subtitle_size_at(best) - v)) best = i;
    return best;
}
static inline double subtitle_size_clamp(double v) { return subtitle_size_at(subtitle_size_row(v)); }

/* The width a line breaks at, in the text's units: the game's own, or less where a bigger text would leave the screen.
 * scale: pixels per unit at size 1; centre: the text's middle; widen: the visible width over 1280 (hud_widen). */
static inline double subtitle_wrap(double game, double size, double scale, double centre, double widen)
{
    if (size == 1.0 || !(scale > 0.0)) return game;
    const double left = 640.0 - 640.0 * widen, right = 640.0 + 640.0 * widen;
    const double room = 0.96 * 2.0 * fmin(centre - left, right - centre) / (scale * size);
    return room > 0.0 && room < game ? room : game;
}

/* The height of the drawn text: every line but the last takes a whole line step. sum: the lines' heights together,
 * last: the last one's; factor: the height factor, the size included. */
static inline double subtitle_height(double factor, double sum, double last, double scale, double spacing)
{
    return factor * ((sum - last) * spacing + last * scale);
}

/* The box x0 y0 x1 y1 around a text w x h whose top middle is (centre, top): 8 x 4 of the text's units on each side, at
 * unit pixels per unit. */
static inline void subtitle_box(double r[4], double centre, double top, double w, double h, double unit)
{
    r[0] = centre - w * 0.5 - 8.0 * unit;
    r[1] = top - 4.0 * unit;
    r[2] = centre + w * 0.5 + 8.0 * unit;
    r[3] = top + h + 4.0 * unit;
}
/* The box's opacity, a choice of ours: white text on it over a white scene keeps 8.5:1 (WCAG 2.2 AA asks for 4.5:1). */
#define SUBTITLE_BOX_ALPHA 0.7
#endif
