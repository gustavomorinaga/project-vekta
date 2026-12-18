// The trophy notices' queue and layout (trophy_notice.cpp draws them). ENHANCEMENT: the PS3 game shows no notice of
// its own; this is the port's card (style "Project Vekta", docs/dev/trophies.md). Header-only and free of the
// renderer, so a host test checks it (tools/tests/test_trophy_notice.cpp).
//
// Sizes are at 1080 window lines and scale with the window's height. A card slides in from the right edge, holds,
// and slides out; up to kShown are on screen, stacked down from the top-right corner, and the rest wait in arrival
// order. A waiting card starts (and plays its sound) when a place frees; the cards below a finished one slide up
// (kMoveMs).
#pragma once

#include <algorithm>
#include <cmath>
#include <cstdint>

namespace tn {

constexpr int kShown = 3;                               // cards on screen at once
constexpr int kQueue = 16;                              // shortcut: more waiting than that drops the newest
constexpr double kInMs = 250, kHoldMs = 5000, kOutMs = 250, kMoveMs = 200;
constexpr double kTotalMs = kInMs + kHoldMs + kOutMs;
constexpr int kW = 470, kH = 96, kMargin = 56, kGap = 14, kCut = 14;   // at 1080 lines

inline double scale_for(uint32_t win_h) { return win_h ? win_h / 1080.0 : 1.0; }
inline int px(double v, double s) { return (int)std::lround(v * s); }

// How far in from the right a card is at age t (0 hidden at the edge, 1 fully in): eased in and out.
inline double slide(double t)
{
    if (t < 0 || t >= kTotalMs) return 0;
    const double u = t < kInMs ? t / kInMs : t < kInMs + kHoldMs ? 1.0 : (kTotalMs - t) / kOutMs;
    return 1.0 - (1.0 - u) * (1.0 - u) * (1.0 - u);   // ease-out cubic (in), its mirror (out)
}

// Where a card is in the stack (0 the top place; fractions between places) at now_ms, moving from `from` to `to`
// since t0: eased out over kMoveMs.
inline double stack_pos(double from, int to, double t0, double now_ms)
{
    const double u = kMoveMs > 0 ? std::clamp((now_ms - t0) / kMoveMs, 0.0, 1.0) : 1.0;
    return to + (from - to) * (1.0 - u) * (1.0 - u) * (1.0 - u);
}

struct Placed {
    int slot;      // the entry in the queue
    int x, y;      // the card's top-left in the window
    int w, h;
};

// A fixed queue of entries in arrival order; T is the caller's payload (the card's text and pixels).
template <class T>
struct Queue {
    // start < 0: waiting; place is the stack place it moves to, from where it was at moved (stack_pos)
    struct Entry { bool used; double start; int place; double from, moved; T item; };
    Entry e[kQueue] = {};
    int order[kQueue] = {};   // entry indices, oldest first
    int n = 0;

    // false when full (the store keeps the trophy; only the notice is lost)
    bool push(const T& item)
    {
        if (n == kQueue) return false;
        int i = 0;
        while (e[i].used) i++;
        e[i].used = true;
        e[i].start = -1;
        e[i].item = item;
        order[n++] = i;
        return true;
    }

    // At now_ms: drops finished cards, starts waiting ones while fewer than kShown run (each start is reported to
    // on_start(item), once), and lays the running ones out in a win_w x win_h window. Returns how many are placed.
    template <class F>
    int step(double now_ms, uint32_t win_w, uint32_t win_h, Placed* out, F&& on_start)
    {
        for (int k = 0; k < n;) {
            Entry& x = e[order[k]];
            if (x.start >= 0 && now_ms - x.start >= kTotalMs) {
                x.used = false;
                x.item = T{};
                for (int j = k; j + 1 < n; j++) order[j] = order[j + 1];
                n--;
            } else k++;
        }
        const double s = scale_for(win_h);
        const int w = px(kW, s), h = px(kH, s), m = px(kMargin, s), gap = px(kGap, s);
        int placed = 0;
        for (int k = 0; k < n && placed < kShown; k++) {
            Entry& x = e[order[k]];
            if (x.start < 0) {
                x.start = now_ms;
                x.place = placed; x.from = placed; x.moved = now_ms - kMoveMs;
                on_start(x.item);
            } else if (x.place != placed) {   // a card above left: slide up from where it is now
                x.from = stack_pos(x.from, x.place, x.moved, now_ms);
                x.place = placed; x.moved = now_ms;
            }
            const int in = (int)std::lround(slide(now_ms - x.start) * (w + m));
            const int y = m + (int)std::lround(stack_pos(x.from, x.place, x.moved, now_ms) * (h + gap));
            out[placed] = { order[k], (int)win_w - in, y, w, h };
            placed++;
        }
        return placed;
    }

    T& item(int slot) { return e[slot].item; }
    int waiting() const
    {
        int c = 0;
        for (int k = 0; k < n; k++) c += e[order[k]].start < 0;
        return c;
    }
};

// ---- the Trophies page's icons (trophy_notice.cpp draws them over the page's list, pcoptions.cpp says where) ----

// The menus lay out on 512 x 450 over the 16:9 frame: in the middle of a widescreen picture (aspect > 0, the
// cameras' aspect: hud.cpp widens their layout by it over 16:9), else the frame as shown, with bars around it.
// The window rectangle those 512 x 450 units cover (the mouse in menus reads it the other way, pcoptions.cpp).
struct MenuFrame { float x0, y0, w, h; };
inline MenuFrame menu_frame(float win_w, float win_h, float aspect)
{
    MenuFrame f{ 0, 0, win_w, win_h };
    if (aspect > 0) { f.w = win_w * (16.0f / 9.0f) / aspect; f.x0 = (win_w - f.w) * 0.5f; }
    else if (win_w * 9 > win_h * 16) { f.w = win_h * 16.0f / 9.0f; f.x0 = (win_w - f.w) * 0.5f; }
    else { f.h = win_w * 9.0f / 16.0f; f.y0 = (win_h - f.h) * 0.5f; }
    return f;
}

// A list box as the game keeps it (pcoptions.cpp: +0x50..+0x5C its rectangle in the 512 x 450 units, +0x128 the
// item height, +0xDC how far it has scrolled, +0x104 the item count).
struct PageList { float x0, y0, x1, y1, item_h, scroll; int count; };
constexpr float kIconPad = 3, kIconGap = 6;   // units: the icon inside its row, and left of the row's text

// One row's icon in the window: the square at (x, y) of side `size`, its first `skip` lines and all after `h`
// cut off by the list's top and bottom (rows scroll under them).
struct IconPlaced { int row, x, y, size, skip, h; };

// The icons of the rows in view, left of the list (the rows' text starts at its left edge), each a square of the
// row's height less kIconPad above and below. Returns how many are placed (at most max).
inline int page_icons(const PageList& L, uint32_t win_w, uint32_t win_h, float aspect, IconPlaced* out, int max)
{
    if (L.item_h <= 2 * kIconPad || L.count <= 0 || L.y1 <= L.y0 || !win_w || !win_h) return 0;
    const MenuFrame f = menu_frame((float)win_w, (float)win_h, aspect);
    const float sx = f.w / 512.0f, sy = f.h / 450.0f;
    const int size = (int)std::lround((L.item_h - 2 * kIconPad) * sy);
    const int x = (int)std::lround(f.x0 + (L.x0 - kIconGap) * sx) - size;
    const int top = (int)std::lround(f.y0 + L.y0 * sy), bottom = (int)std::lround(f.y0 + L.y1 * sy);
    if (size <= 0 || x < 0 || x + size > (int)win_w) return 0;
    int n = 0;
    for (int r = std::max(0, (int)((L.scroll) / L.item_h)); r < L.count && n < max; r++) {
        const int y = (int)std::lround(f.y0 + (L.y0 + r * L.item_h - L.scroll + kIconPad) * sy);
        if (y >= bottom) break;
        const int skip = std::max(0, std::max(top, 0) - y);
        const int h = std::min(size, std::min(bottom, (int)win_h) - y);
        if (h > skip) out[n++] = { r, x, y, size, skip, h };
    }
    return n;
}

}  // namespace tn
