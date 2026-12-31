// perf_panel.h: the frame rate over the last second, the 1 % low, and a load's gap left out.
#include <cmath>
#include <cstdio>
#include "perf_panel.h"
static int fails;
#define EXPECT(c) do { if (!(c)) { std::fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); fails++; } } while (0)
static bool near(double a, double b, double e) { return std::fabs(a - b) <= e; }
int main()
{
    pp::Ring r;
    EXPECT(r.stats().fps == 0);
    double t = 5000;
    r.frame(t);
    EXPECT(r.n == 0 && r.stats().fps == 0);               // one frame has no interval
    for (int i = 0; i < 2000; i++) r.frame(t += 1000.0 / 60);
    pp::Stats s = r.stats();
    EXPECT(r.n == pp::kFrames && near(s.fps, 60, 0.1) && near(s.ms, 16.67, 0.02) && near(s.low, 60, 0.1));
    for (int i = 0; i < 10; i++) r.frame(t += 50);        // ten long frames: the slowest 1 % of 1000
    for (int i = 0; i < 120; i++) r.frame(t += 1000.0 / 60);
    s = r.stats();
    EXPECT(near(s.fps, 60, 0.1) && near(s.low, 20, 0.1));
    for (int i = 0; i < 60; i++) r.frame(t += 1000.0 / 30);   // the rate follows within the last second
    EXPECT(near(r.stats().fps, 30, 0.1) && near(r.back(0), 33.33, 0.02));
    r.frame(t += 4000);                                   // a load
    EXPECT(r.n == 0 && r.stats().fps == 0);
    r.frame(t += 20);
    EXPECT(r.n == 1 && near(r.stats().fps, 50, 0.1) && near(r.stats().low, 50, 0.1));
    EXPECT(pp::bar(16, 32) == 0.5f && pp::bar(100, 32) == 1.0f && pp::bar(16, 0) == 0.0f);
    if (fails) return 1;
    std::puts("test_perf_panel: ok");
    return 0;
}
