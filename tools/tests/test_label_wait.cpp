// The GCM user handler's wait before PSGL's label wait (port/kz1hd/native_ppu/label_wait.h, psgl_label_wait.cpp):
// the compare wraps as func_00355334's does; only a host thread of the runtime's own waits; it waits until the label
// is written (by another thread here, as the walker does) and then the lifted wait writes nothing; with the label
// never written it gives up after 20 ms and the lifted wait runs as before; the render thread never waits.
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <chrono>
#include <thread>
uint8_t* vm_base;
static void (*g_quit)(void);
void kz_native_at_quit(void (*fn)(void)) { g_quit = fn; }
#include "psgl_label_wait.cpp"

static const uint32_t TOC = 0x00108000u, Q = 0x00200000u, LABELS = 0x00300000u, FENCE = 0x00400000u;
static int g_wrote;   /* what the lifted wait wrote: once per call that found the label short */
void func_00355334_lifted(ppu_context* ctx)
{
    const uint32_t want = vm_read32((uint32_t)ctx->gpr[3] + 4u);
    if (!kz_label_reached(vm_read32(vm_read32(vm_read32((uint32_t)ctx->gpr[2] - 0x78F0u) + 0x10u) + 0xC00u), want)) g_wrote++;
}

static int fails;
static void check(bool ok, const char* what) { printf("%s %s\n", ok ? "ok  " : "FAIL", what); if (!ok) fails++; }
static double ms_since(std::chrono::steady_clock::time_point t0)
{
    return std::chrono::duration<double, std::milli>(std::chrono::steady_clock::now() - t0).count();
}

int main()
{
    vm_base = (uint8_t*)calloc(1, 0x00500000u);
    vm_write32(TOC - 0x78F0u, Q);
    vm_write32(Q + 0x10u, LABELS);
    vm_write32(FENCE + 4u, 0x00000105u);          /* the fence's value */
    vm_write32(LABELS + 0xC00u, 0x00000104u);     /* the label one short */
    ppu_context c{};
    c.gpr[2] = TOC; c.gpr[3] = FENCE;

    check(kz_label_reached(5, 5) && kz_label_reached(6, 5) && !kz_label_reached(4, 5), "compare: equal and past reached");
    check(!kz_label_reached(0xFFFFFFF0u, 1u) && kz_label_reached(1u, 0xFFFFFFF0u), "compare wraps");
    check(!kz_label_wait_applies(1) && !kz_label_wait_applies(0x40) && kz_label_wait_applies(0x7FFF0000u) &&
          kz_label_wait_applies(0x7FFF2FD4u), "only host threads of the runtime's own");
    check(kz_label_wait_pause_us(0) == 0 && kz_label_wait_pause_us(1999) == 0 && kz_label_wait_pause_us(2000) == 100,
          "yields for 2 ms, then 100 us sleeps");

    /* the render thread (guest thread 1): no wait, the lifted wait writes as before */
    c.thread_id = 1;
    auto t0 = std::chrono::steady_clock::now();
    func_00355334(&c);
    check(g_wrote == 1 && ms_since(t0) < 5.0 && s_waits.load() == 0, "render thread: not held, writes as before");

    /* the interrupt thread, the label written 3 ms later by another thread */
    c.thread_id = 0x7FFF2FD4u;
    g_wrote = 0;
    t0 = std::chrono::steady_clock::now();
    std::thread walker([] { std::this_thread::sleep_for(std::chrono::milliseconds(3)); vm_write32(LABELS + 0xC00u, 0x00000105u); });
    func_00355334(&c);
    const double waited = ms_since(t0);
    walker.join();
    check(g_wrote == 0 && waited >= 2.5 && waited < 18.0 && s_waits.load() == 1 && s_late.load() == 0,
          "handler: waits for the label, then the lifted wait writes nothing");

    /* the label already reached: no wait */
    t0 = std::chrono::steady_clock::now();
    func_00355334(&c);
    check(g_wrote == 0 && s_waits.load() == 1 && ms_since(t0) < 5.0, "handler: label reached, no wait, nothing written");

    /* a label past the fence by a wrap */
    vm_write32(FENCE + 4u, 0xFFFFFFF8u);
    vm_write32(LABELS + 0xC00u, 0x00000002u);
    func_00355334(&c);
    check(g_wrote == 0 && s_waits.load() == 1, "handler: a label past the fence across the wrap is reached");

    /* never written: 20 ms, then the lifted wait as before */
    vm_write32(FENCE + 4u, 0x00000200u);
    vm_write32(LABELS + 0xC00u, 0x00000105u);
    t0 = std::chrono::steady_clock::now();
    func_00355334(&c);
    const double late = ms_since(t0);
    check(g_wrote == 1 && late >= 19.5 && late < 200.0 && s_late.load() == 1 && s_waits.load() == 2,
          "handler: label never written, the lifted wait runs after 20 ms");
    if (g_quit) g_quit();
    if (fails) { fprintf(stderr, "test_label_wait: %d failed\n", fails); return 1; }
    puts("test_label_wait: ok");
    return 0;
}
