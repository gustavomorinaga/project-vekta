/* The wait between shots (port/kz1hd/fire_wait.h, native_ppu/fire_wait.cpp) against a stand-in for the lifted
 * func_002DF058 that keeps the game's timers in guest memory: every rate and burst the game ships gives the PS3's shots
 * at every frame rate, a 30 fps game is left alone, and an idle weapon's wait is not touched. */
#include "native_ppu.h"
#include <assert.h>
#include <math.h>
#include <stdio.h>
#include <vector>

uint8_t g_mem[0x10000];
extern "C" { void (*g_trampoline_fn)(void*); }
enum { F = 0x1000, RES = 0x2000, MSG = 0x3000 };
extern "C" int g_kz_fire_wait;
static bool s_single, s_fired;

static float rd(uint32_t a) { return (float)ldf(a); }

/* steps 2, 3 and 5 of the game's update, in its single precision */
void func_002DF058_lifted(ppu_context*)
{
    s_fired = false;
    if (!vm_read32(F + 0x0C)) return;
    const float dt = rd(MSG + 0x1C), rate = rd(RES + 0x68);
    if (rd(F + 0x138) > 0.0f) stf(F + 0x138, rd(F + 0x138) - dt);
    if (rd(F + 0x138) <= 0.0f) vm_write32(F + 0xF4, 1);
    if (vm_read32(F + 0x130)) {
        if (!s_single && vm_read32(F + 0xF4)) { vm_write32(F + 0x100, vm_read32(RES + 0x7C)); stf(F + 0x104, 0); }
        if (s_single) vm_write32(F + 0x130, 0);
    }
    if (rd(F + 0x104) > 0.0f) stf(F + 0x104, rd(F + 0x104) - dt);
    if ((int32_t)vm_read32(F + 0x100) > 0 && rd(F + 0x104) <= 0.0f) {
        stf(F + 0x104, rd(RES + 0x80));
        vm_write32(F + 0xF4, 0);
        s_fired = true;
        vm_write32(F + 0x100, vm_read32(F + 0x100) - 1);
        stf(F + 0x138, 1.0f / rate);
    }
}

/* The times of the shots of `secs` with the trigger held (or pressed again as soon as the weapon is ready). */
static std::vector<double> shots(float rate, int burst, bool single, double fps, double secs)
{
    memset(g_mem, 0, sizeof g_mem);
    s_single = single;
    vm_write32(F + 0x08, RES); vm_write32(F + 0x0C, 1); vm_write32(F + 0xF4, 1);
    stf(RES + 0x68, rate); vm_write32(RES + 0x7C, (uint32_t)burst); stf(RES + 0x80, burst > 1 ? 0.1f : 0.0f);
    stf(MSG + 0x1C, fps == 30 ? 1.0f / 30.0f : 1.0 / fps);
    std::vector<double> at;
    for (long i = 0; i < lround(secs * fps); i++) {
        if (!single) vm_write32(F + 0x130, 1);
        else if (vm_read32(F + 0xF4) && !(int32_t)vm_read32(F + 0x100)) {   /* func_002DC5C0 on a press */
            vm_write32(F + 0x130, 1); vm_write32(F + 0x100, (uint32_t)burst); stf(F + 0x104, 0); stf(F + 0x138, 1.0f / rate);
        }
        ppu_context c{};
        c.gpr[3] = F; c.gpr[4] = MSG;
        func_002DF058(&c);
        if (s_fired) at.push_back((double)i / fps);
    }
    return at;
}

int main()
{
    /* the two the game's update gives on the PS3 */
    assert(shots(6.5f, 1, false, 30, 10).size() == 60);
    assert(shots(9.0f, 1, false, 30, 10).size() == 75);
    const struct { float rate; int burst; bool single; } guns[] = {
        {6.5f, 1, false}, {9, 1, false}, {7.5f, 1, false}, {12, 1, false}, {16, 1, false}, {18, 1, false},
        {10, 1, false}, {2, 1, true}, {1, 1, true}, {1.66f, 1, true}, {1.66f, 2, true}, {1.5f, 3, true}, {0.5f, 1, true}};
    for (const auto& g : guns) {
        const auto ps3 = shots(g.rate, g.burst, g.single, 30, 20);
        for (double fps : {60.0, 72.0, 100.0, 120.0, 144.0, 165.0, 240.0, 480.0, 1000.0}) {
            const auto got = shots(g.rate, g.burst, g.single, fps, 20);
            double worst = 0;
            const size_t n = got.size() < ps3.size() ? got.size() : ps3.size();
            /* a held trigger never drifts. A press is taken on the frame after the weapon is ready, so between bursts one
             * frame, the PS3's or this one's, comes on top of the wait. */
            for (size_t i = 1; i < n; i++) {
                const double extra = i % g.burst ? 0 : 1 / 30.0 - 1 / fps;
                worst = fmax(worst, fabs(g.single ? (got[i] - got[i - 1]) - (ps3[i] - ps3[i - 1] - extra) : got[i] - ps3[i]));
            }
            if (got.size() + 1 < ps3.size() || (!g.single && got.size() > ps3.size() + 1) || worst > 1.01 / fps) {
                fprintf(stderr, "FAIL rate %g burst %d at %g fps: %zu shots, the PS3 %zu; off by %.4f s\n", g.rate, g.burst, fps,
                        got.size(), ps3.size(), worst);
                return 1;
            }
        }
    }
    /* KZ_FIRE_WAIT=0, or a route recorded without it: the game's own wait */
    g_kz_fire_wait = 0;
    assert(shots(9.0f, 1, false, 60, 7).size() == 60);
    g_kz_fire_wait = 1;
    assert(shots(9.0f, 1, false, 60, 8).size() == 60);
    /* no shot: the wait only runs down; no owner: nothing is written */
    memset(g_mem, 0, sizeof g_mem);
    vm_write32(F + 0x08, RES); vm_write32(F + 0x0C, 1); stf(RES + 0x68, 6.5); stf(F + 0x138, 0.1); stf(MSG + 0x1C, 1.0 / 60);
    ppu_context c{};
    c.gpr[3] = F; c.gpr[4] = MSG;
    func_002DF058(&c);
    assert(rd(F + 0x138) == 0.1f - (float)(1.0 / 60));
    vm_write32(F + 0x0C, 0); stf(F + 0x138, 0.1);
    func_002DF058(&c);
    assert(rd(F + 0x138) == 0.1f);
    puts("fire wait: ok");
    return 0;
}
