// ENHANCEMENT: the performance panel's numbers (overlay = fps | panel in kz1hd_pc.ini; trophy_notice.cpp draws it).
// Frame intervals go in as the game hands its frames over; the frame rate, the 1 % low and the bars come out.
// Header-only and free of the renderer, so a host test checks it (tools/tests/test_perf_panel.cpp).
#pragma once

#include <algorithm>
#include <cstddef>
#include <functional>
#include <vector>

namespace pp {

constexpr int kFrames = 1000;   // the intervals kept: the 1 % low is the slowest 10 of them
constexpr int kBars = 120;      // the newest intervals, drawn as bars
constexpr double kEveryMs = 500;   // the panel is drawn again this often

struct Stats { double fps = 0, ms = 0, low = 0; };

struct Ring {
    float ms[kFrames] = {};
    int n = 0, at = 0;
    double last = -1;

    // A frame at now_ms. A second or more without one is a load or a movie, not a frame: the ring starts over.
    void frame(double now_ms)
    {
        const double d = now_ms - last;
        const bool first = last < 0;
        last = now_ms;
        if (first) return;
        if (d >= 1000) { n = at = 0; return; }
        ms[at] = (float)d;
        at = (at + 1) % kFrames;
        n = std::min(n + 1, kFrames);
    }
    float back(int i) const { return ms[(at - 1 - i + 2 * kFrames) % kFrames]; }   // 0 the newest

    // fps and ms over the last second; low: the slowest 1 % of the kept frames, their count over their time
    Stats stats() const
    {
        Stats s;
        double sum = 0;
        int k = 0;
        while (k < n && sum < 1000) sum += back(k++);
        if (!k || sum <= 0) return s;
        s.ms = sum / k;
        s.fps = 1000 / s.ms;
        std::vector<float> v(ms, ms + n);
        const size_t worst = (size_t)std::max(1, n / 100);
        std::nth_element(v.begin(), v.begin() + (worst - 1), v.end(), std::greater<float>());
        double slow = 0;
        for (size_t i = 0; i < worst; i++) slow += v[i];
        s.low = slow > 0 ? 1000.0 * (double)worst / slow : 0;
        return s;
    }
};

// A bar's height, 0 to 1: full at top_ms, twice the time of a frame at the average
inline float bar(float ms, double top_ms) { return top_ms > 0 ? std::clamp((float)(ms / top_ms), 0.0f, 1.0f) : 0.0f; }

}  // namespace pp
