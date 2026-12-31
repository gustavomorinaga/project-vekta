/*
 * ENHANCEMENT: draws the letters of letters.h (kDrawn) into one of the game's fonts, to match it. Free of the game and
 * of its memory, so a host test checks it (tools/tests/test_letters.cpp); native_ppu/font_letters.cpp uses it.
 *
 * A font of the game is a picture of w x h bytes (255 = ink) and 256 records of 18 bytes, big-endian: u16 left, top,
 * right, bottom in the picture; s16 x and y offset from the pen and s16 advance, in 1/128 pixel; u8 first letter, u8
 * count and u16 index of its kerning pairs. Offset y counts from the top of the line.
 *
 * The letters come from the fonts of assets/Letters-*.ttf. What makes them match is measured on the game's own
 * letters: the height and the baseline on its H, the width on the mean advance of ten letters both have, the place
 * between the neighbours on the middle of their ink (the game's letters sit right of the middle of their advance), and
 * of the weights the one whose ink on those ten is nearest. The new letters go below the picture's last row, which grows to
 * the next power of two when they need it. No record or pixel the game has is changed, but for the records of the
 * bytes kDrawn takes.
 */
#pragma once
#include "letters.h"
#include <algorithm>
#include <cmath>
#include <vector>
#include "stb_truetype.h"

namespace lg {

struct Record { uint16_t u0, v0, u1, v1; int16_t x, y, adv; uint8_t kern_first, kern_count; uint16_t kern; };
inline constexpr unsigned kRecord = 18;

inline Record read(const uint8_t* p)
{
    auto u = [p](int i) { return (uint16_t)(p[i] << 8 | p[i + 1]); };
    return { u(0), u(2), u(4), u(6), (int16_t)u(8), (int16_t)u(10), (int16_t)u(12), p[14], p[15], u(16) };
}
inline void write(uint8_t* p, const Record& r)
{
    const uint16_t v[] = { r.u0, r.v0, r.u1, r.v1, (uint16_t)r.x, (uint16_t)r.y, (uint16_t)r.adv,
                           (uint16_t)(r.kern_first << 8 | r.kern_count), r.kern };
    for (int i = 0; i < 9; i++) { p[2 * i] = (uint8_t)(v[i] >> 8); p[2 * i + 1] = (uint8_t)v[i]; }
}

struct Font {
    int w = 0, h = 0;
    std::vector<uint8_t> px;        /* w x h */
    uint8_t rec[256 * kRecord] = {};
    Record at(unsigned c) const { return read(rec + c * kRecord); }
};

/* base: the baseline from the line's top; shift: how much further right than ours the game's letters sit; both 1/128 pixel */
struct Style { int weight = -1; float sx = 0, sy = 0; int base = 0; double ink = 0; int shift = 0; };

struct Glyph { int x = 0, y = 0, w = 0, h = 0; std::vector<uint8_t> px; };

/* The letter cp at the scales, with a clear pixel around it; x and y from the pen and the baseline. */
inline Glyph draw(const stbtt_fontinfo& f, int cp, float sx, float sy)
{
    Glyph g;
    int x1, y1;
    stbtt_GetCodepointBitmapBox(&f, cp, sx, sy, &g.x, &g.y, &x1, &y1);
    const int w = x1 - g.x, h = y1 - g.y;
    if (w <= 0 || h <= 0) return g;
    g.x--; g.y--; g.w = w + 2; g.h = h + 2;
    g.px.assign((size_t)g.w * g.h, 0);
    stbtt_MakeCodepointBitmap(&f, g.px.data() + g.w + 1, w, h, g.w, sx, sy, cp);
    return g;
}

inline double ink(const std::vector<uint8_t>& px)
{
    double s = 0;
    for (const uint8_t v : px) s += v;
    return s;
}

/* Where the middle of the ink is, from the left edge, in pixels. */
inline double middle(const uint8_t* px, int stride, int w, int h)
{
    double s = 0, at = 0;
    for (int y = 0; y < h; y++) for (int x = 0; x < w; x++) { const double v = px[(size_t)y * stride + x]; s += v; at += v * (x + 0.5); }
    return s > 0 ? at / s : 0;
}

/* How letters of `fonts` have to be drawn to look like the ones of f; weight -1 when f is not a font as above. */
inline Style match(const Font& f, const std::vector<stbtt_fontinfo>& fonts)
{
    Style best;
    static const char kBoth[] = "HOEnoaetpr";
    if (f.w <= 0 || f.h <= 0 || f.px.size() != (size_t)f.w * f.h) return best;
    double adv = 0, game_ink = 0, game_middle = 0;
    for (const char* c = kBoth; *c; c++) {
        const Record r = f.at((uint8_t)*c);
        if (r.u1 <= r.u0 || r.v1 <= r.v0 || r.u1 > f.w || r.v1 > f.h || r.adv <= 0) return best;
        adv += r.adv / 128.0;
        game_middle += r.x / 128.0 + middle(f.px.data() + (size_t)r.v0 * f.w + r.u0, f.w, r.u1 - r.u0, r.v1 - r.v0);
        for (int y = r.v0; y < r.v1; y++) for (int x = r.u0; x < r.u1; x++) game_ink += f.px[(size_t)y * f.w + x];
    }
    /* the rows of the H more than half inked */
    const Record H = f.at('H');
    int top = -1, bottom = -1;
    for (int y = H.v0; y < H.v1; y++)
        for (int x = H.u0; x < H.u1; x++)
            if (f.px[(size_t)y * f.w + x] >= 128) { if (top < 0) top = y; bottom = y + 1; }
    if (top < 0 || !(game_ink > 0)) return best;
    const int base = H.y + (bottom - H.v0) * 128;

    double nearest = 0;
    for (size_t i = 0; i < fonts.size(); i++) {
        const stbtt_fontinfo& t = fonts[i];
        int x0, y0, x1, y1;
        double units = 0, sum = 0, mid = 0;
        if (!stbtt_GetCodepointBox(&t, 'H', &x0, &y0, &x1, &y1) || y1 <= 0) continue;
        for (const char* c = kBoth; *c; c++) { int a, l; stbtt_GetCodepointHMetrics(&t, *c, &a, &l); units += a; }
        if (!(units > 0)) continue;
        const float sy = (float)(bottom - top) / (float)y1, sx = (float)(adv / units);
        for (const char* c = kBoth; *c; c++) {
            const Glyph g = draw(t, *c, sx, sy);
            sum += ink(g.px);
            mid += g.x + middle(g.px.data(), g.w, g.w, g.h);
        }
        const double off = std::fabs(sum / game_ink - 1);
        if (best.weight < 0 || off < nearest) {
            best = { (int)i, sx, sy, base, sum / game_ink, (int)std::lround((game_middle - mid) / (sizeof kBoth - 1) * 128) };
            nearest = off;
        }
    }
    return best;
}

/* Adds the letters to f. False, and f as it was, when it is not a font as above or has no room for them. */
inline bool add(Font& f, const std::vector<stbtt_fontinfo>& fonts, Style* used = nullptr)
{
    const Style s = match(f, fonts);
    if (used) *used = s;
    if (s.weight < 0) return false;
    const stbtt_fontinfo& t = fonts[(size_t)s.weight];
    struct Placed { uint8_t byte; Glyph g; int adv, u, v; };
    std::vector<Placed> all;
    for (const kz_letter& l : kDrawn) {
        int a, lsb;
        stbtt_GetCodepointHMetrics(&t, l.cp, &a, &lsb);
        all.push_back({ l.byte, draw(t, l.cp, s.sx, s.sy), (int)std::lround(a * s.sx * 128), 0, 0 });
        if (!all.back().g.w || all.back().g.w > f.w) return false;
    }
    std::stable_sort(all.begin(), all.end(), [](const Placed& a, const Placed& b) { return a.g.h > b.g.h; });
    /* in rows, the highest letters first, below the last row in use */
    int row = 0;
    for (int c = 0; c < 256; c++) { const Record r = f.at((unsigned)c); if (r.u1 > r.u0) row = std::max(row, (int)r.v1); }
    for (size_t i = f.px.size(); i-- > (size_t)row * f.w;) if (f.px[i]) { row = (int)(i / f.w) + 1; break; }
    row++;
    int u = 0, high = 0;
    for (Placed& p : all) {
        if (u + p.g.w > f.w) { row += high; u = high = 0; }
        p.u = u; p.v = row;
        u += p.g.w; high = std::max(high, p.g.h);
    }
    int h = f.h;
    while (h < row + high) h *= 2;
    if (h > 4096) return false;
    f.px.resize((size_t)f.w * h, 0);
    f.h = h;
    for (const Placed& p : all) {
        for (int y = 0; y < p.g.h; y++) std::copy_n(p.g.px.data() + (size_t)y * p.g.w, p.g.w, f.px.data() + (size_t)(p.v + y) * f.w + p.u);
        write(f.rec + p.byte * kRecord, { (uint16_t)p.u, (uint16_t)p.v, (uint16_t)(p.u + p.g.w), (uint16_t)(p.v + p.g.h),
              (int16_t)(p.g.x * 128 + s.shift), (int16_t)(s.base + p.g.y * 128), (int16_t)p.adv, 0, 0, 0 });
    }
    return true;
}

}   // namespace lg
